//! Signing in: the health check the sign-in page reads, and POST /api/login.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde_json::{Value, json};

use crate::activity::{self, Entry, Who};
use crate::auth::{self, Account, PASSWORD_MIN};
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody, json_with_cookies};
use crate::state::AppState;

/// A real hash to compare against when the username doesn't exist, so a wrong username takes as long
/// as a wrong password (no account discovery by timing).
const DUMMY_HASH: &str = "$2a$10$Jnv5lT7RJLJJvQ0AAmxv6eime6Gfw01631tRjeKrt8YnrAByljOI.";
const WEAK: &[&str] = &["admin", "password", "1234", "12345", "123456", "qwerty", "letmein"];
/// Usernames are at most 32 characters; bcrypt only reads the first 72 bytes of a password.
const USERNAME_MAX: usize = 64;
const PASSWORD_MAX: usize = 1024;

pub async fn health() -> Json<Value> {
    Json(json!({ "ok": true, "name": crate::NAME, "version": crate::VERSION, "author": crate::AUTHOR }))
}

/// Exact match first; otherwise a case-insensitive match if it is unambiguous.
fn find_user(c: &rusqlite::Connection, username: &str) -> rusqlite::Result<Option<(Account, String)>> {
    let row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<(Account, String)> {
        Ok((
            Account { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, token_version: r.get(3)? },
            r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        ))
    };
    const COLS: &str = "id, username, COALESCE(role, 'user'), COALESCE(token_version, 0), password_hash";
    let exact: Vec<_> =
        c.prepare_cached(&format!("SELECT {COLS} FROM users WHERE username = ?"))?.query_map([username], row)?.collect::<Result<_, _>>()?;
    if let Some(u) = exact.into_iter().next() {
        return Ok(Some(u));
    }
    let mut loose: Vec<_> = c
        .prepare_cached(&format!("SELECT {COLS} FROM users WHERE username = ? COLLATE NOCASE LIMIT 2"))?
        .query_map([username], row)?
        .collect::<Result<_, _>>()?;
    Ok(if loose.len() == 1 { loose.pop() } else { None })
}

/// The username and password of a sign-in body, trimmed and capped.
pub fn credentials(body: &JsonBody) -> AppResult<(String, String)> {
    let username = crate::js::string(body.get("username").filter(|v| crate::js::truthy(Some(v)))).trim().to_owned();
    let password = crate::js::string(body.get("password").filter(|v| crate::js::truthy(Some(v))));
    if username.is_empty() || password.is_empty() {
        return Err(AppError::bad("Username and password are required"));
    }
    if username.encode_utf16().count() > USERNAME_MAX || password.encode_utf16().count() > PASSWORD_MAX {
        return Err(AppError::unauthorized("Invalid credentials"));
    }
    Ok((username, password))
}

fn too_many(what: &str, wait: u64) -> AppError {
    AppError::new(
        StatusCode::TOO_MANY_REQUESTS,
        format!("Too many {what}. Try again in {wait} minute{}.", if wait == 1 { "" } else { "s" }),
    )
}

/// The signed-in account's own password, asked again before a change: limited like a sign-in, so a
/// session left open can't be used to guess it.
pub async fn confirm_password(state: &AppState, user_id: &str, password: String, hash: String) -> AppResult<bool> {
    let key = format!("confirm:{user_id}");
    state.login_limits.attempt(&[&key]).map_err(|wait| too_many("wrong passwords", wait))?;
    let ok = auth::verify_password(password, hash).await;
    if ok {
        state.login_limits.clear(&key);
    }
    Ok(ok)
}

/// Check a username and password: rate limited per address and per name, the same time for a name
/// that doesn't exist, failures and successes in the activity log (`agent`: the browser or device).
pub async fn sign_in(state: &AppState, ctx: &Ctx, username: &str, password: &str, agent: Option<String>) -> AppResult<Account> {
    let (username, password) = (username.to_owned(), password.to_owned());
    let ip_key = format!("ip:{}", ctx.ip);
    let user_key = format!("user:{}", username.to_lowercase());
    let limits = &state.login_limits;
    limits.attempt(&[&ip_key, &user_key]).map_err(|wait| too_many("failed sign-ins", wait))?;

    let name = username.clone();
    let found = state.db.call(move |c| Ok(find_user(c, &name)?)).await?;
    let hash = found.as_ref().map_or_else(|| DUMMY_HASH.to_owned(), |(_, h)| h.clone());
    let ok = auth::verify_password(password.clone(), hash).await;
    let (user, ok) = match found {
        Some((u, _)) => (Some(u), ok),
        None => (None, false),
    };
    if !ok {
        // the name as typed, so guesses at accounts that don't exist show up too
        let who = Who {
            id: user.as_ref().map(|u| u.id.clone()),
            username: Some(user.as_ref().map_or_else(|| username.clone(), |u| u.username.clone())),
            ip: Some(ctx.ip.clone()),
        };
        let locked = limits.blocked(&ip_key) > 0 || limits.blocked(&user_key) > 0;
        let detail = if user.is_some() { "Wrong password" } else { "No such account" };
        state
            .db
            .call(move |c| {
                activity::log(c, &who, "auth.login_failed", Entry { detail: Some(detail), ..Default::default() });
                if locked {
                    activity::log(
                        c,
                        &who,
                        "auth.locked",
                        Entry { detail: Some("10 failed sign-ins: blocked for 15 minutes"), ..Default::default() },
                    );
                }
                Ok(())
            })
            .await?;
        return Err(AppError::unauthorized("Invalid credentials"));
    }
    let Some(user) = user else { return Err(AppError::unauthorized("Invalid credentials")) };
    limits.clear(&user_key);
    limits.forgive(&ip_key);
    let (who, id) = (ctx.who(&user), user.id.clone());
    state
        .db
        .call(move |c| {
            c.execute("UPDATE users SET last_login_at = datetime('now') WHERE id = ?", [&id])?;
            activity::log(c, &who, "auth.login", Entry { detail: agent.as_deref().filter(|s| !s.is_empty()), ..Default::default() });
            Ok(())
        })
        .await?;
    Ok(user)
}

pub async fn login(State(state): State<AppState>, ctx: Ctx, headers: HeaderMap, body: JsonBody) -> AppResult<Response> {
    let (username, password) = credentials(&body)?;
    let agent = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).map(|s| crate::util::take_chars(s, 200));
    let user = sign_in(&state, &ctx, &username, &password, agent).await?;

    // older accounts may still have a password shorter than today's minimum: nudge them to change it
    let lower = password.to_lowercase();
    let weak = WEAK.contains(&lower.as_str()) || lower == user.username.to_lowercase() || password.encode_utf16().count() < PASSWORD_MIN;
    let token = state.sign(&user);
    // the same sign-in for Tick, which reads a cookie
    let cookie = crate::session::cookie_for(&ctx, &state.cfg.jwt_secret, &token);
    Ok(json_with_cookies(
        json!({ "token": token, "role": user.role, "id": user.id, "username": user.username, "weak_password": weak }),
        [cookie],
    ))
}
