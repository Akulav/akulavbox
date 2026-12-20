//! Device sign-ins for native apps (the iPhone app): one row per signed-in device in `device_sessions`.
//!
//! A device signs in with the username and password once (`POST /api/auth/token`) and gets an access
//! token (`akbm_…`, an hour) and a refresh token (`akbd_…`, 90 days). Both are random and only their
//! SHA-256 is stored. A refresh (`POST /api/auth/refresh`) replaces both; presenting a refresh token that
//! was already replaced means it was copied, so the device is signed out. Access tokens are accepted
//! wherever a JWT is (`http::context`), so every private route works with them, and revoking a device
//! takes effect on its next request. A device stays signed in only while the account's `token_version`
//! is the one it signed in with: "sign out everywhere", a password change and an admin's sign-out end it.
//!
//! Browser sessions stay JWTs (stateless, so they can't be listed): this list is the devices.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use axum::Json;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::activity;
use crate::auth::{self, Account, User};
use crate::connector::tokens::{new_secret, sha};
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody};
use crate::state::AppState;

pub const ACCESS_PREFIX: &str = "akbm_";
const REFRESH_PREFIX: &str = "akbd_";
/// An access token lives an hour; the app refreshes it (or on a 401).
pub const ACCESS_TTL_SECS: i64 = 3600;
/// A refresh token lives 90 days and is replaced on every use, so a device used now and then stays in.
pub const REFRESH_TTL_DAYS: i64 = 90;
/// Devices one account may have signed in at once.
const MAX_DEVICES: i64 = 50;
const NAME_MAX: usize = 80;

/// The device behind the request's access token (put there by `http::context`).
#[derive(Clone, Debug)]
pub struct DeviceId(pub String);

/// The device that sent the request, if it was a device token (`None` for a browser's JWT).
pub struct CurrentDevice(pub Option<String>);

impl FromRequestParts<AppState> for CurrentDevice {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        Ok(CurrentDevice(parts.extensions.get::<DeviceId>().map(|d| d.0.clone())))
    }
}

/// When each device was last marked as used: written at most once a minute.
#[derive(Default)]
pub struct Seen(Mutex<HashMap<String, Instant>>);

impl Seen {
    fn due(&self, id: &str) -> bool {
        let mut m = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = m.get(id).is_none_or(|t| t.elapsed().as_secs() > 60);
        if due {
            if m.len() > 5000 {
                m.clear();
            }
            m.insert(id.to_owned(), Instant::now());
        }
        due
    }
}

fn now_ms() -> i64 {
    crate::util::now_ms()
}

/// An access token → its account and device, when it is current. Expired, revoked or signed-out ones
/// answer None (the route then says 401 and the app refreshes).
pub fn verify(c: &Connection, seen: &Seen, token: &str, ip: &str) -> rusqlite::Result<Option<(Account, String)>> {
    if !token.starts_with(ACCESS_PREFIX) || token.len() > 200 {
        return Ok(None);
    }
    let row: Option<(String, String, i64, i64)> = c
        .prepare_cached("SELECT id, user_id, COALESCE(access_expires_at, 0), token_version FROM device_sessions WHERE access_hash = ?")?
        .query_row([sha(token)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?;
    let Some((id, user_id, expires, tv)) = row else { return Ok(None) };
    if expires < now_ms() {
        return Ok(None);
    }
    let Some(user) = auth::account_by_id(c, &user_id)? else { return Ok(None) };
    if user.token_version != tv {
        // signed out everywhere since: this device is done
        c.prepare_cached("DELETE FROM device_sessions WHERE id = ?")?.execute([&id])?;
        return Ok(None);
    }
    if seen.due(&id) {
        c.prepare_cached("UPDATE device_sessions SET last_used_at = datetime('now'), last_ip = ? WHERE id = ?")?.execute([ip, &id])?;
    }
    Ok(Some((user, id)))
}

/// A fresh pair of tokens for a device row; `prev` is the refresh token being replaced.
fn issue(c: &Connection, id: &str, prev: Option<&str>) -> rusqlite::Result<(String, String)> {
    let (access, refresh) = (new_secret(ACCESS_PREFIX), new_secret(REFRESH_PREFIX));
    c.execute(
        "UPDATE device_sessions SET access_hash = ?, access_expires_at = ?, refresh_hash = ?, refresh_expires_at = ?,
           prev_refresh_hash = COALESCE(?, prev_refresh_hash) WHERE id = ?",
        params![
            sha(&access),
            now_ms() + ACCESS_TTL_SECS * 1000,
            sha(&refresh),
            now_ms() + REFRESH_TTL_DAYS * 86_400_000,
            prev.map(sha),
            id
        ],
    )?;
    Ok((access, refresh))
}

fn device_json(r: &rusqlite::Row<'_>, current: Option<&str>) -> rusqlite::Result<Value> {
    let id: String = r.get(0)?;
    Ok(json!({
        "id": id, "name": r.get::<_, String>(1)?, "platform": r.get::<_, Option<String>>(2)?,
        "app_version": r.get::<_, Option<String>>(3)?, "created_at": r.get::<_, Option<String>>(4)?,
        "last_used_at": r.get::<_, Option<String>>(5)?, "last_ip": r.get::<_, Option<String>>(6)?,
        "current": current == Some(id.as_str()),
    }))
}

const DEVICE_COLS: &str = "id, name, platform, app_version, created_at, last_used_at, last_ip";

fn device(c: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    c.prepare_cached(&format!("SELECT {DEVICE_COLS} FROM device_sessions WHERE id = ?"))?
        .query_row([id], |r| device_json(r, Some(id)))
        .optional()
}

/// The answer to a sign-in or a refresh: never cached.
fn token_answer(access: &str, refresh: &str, device: Value, user: &Account) -> Response {
    let mut res = Json(json!({
        "access_token": access, "token_type": "Bearer", "expires_in": ACCESS_TTL_SECS,
        "refresh_token": refresh, "refresh_expires_in": REFRESH_TTL_DAYS * 86_400,
        "device": device, "user": user.public(),
    }))
    .into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    res
}

fn short(body: &JsonBody, key: &str, max: usize) -> Option<String> {
    let s = crate::util::take_chars(body.str(key).trim(), max);
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    Some(s).filter(|s| !s.is_empty())
}

/// POST /api/auth/token { username, password, device_name, platform?, app_version? }: sign a device in.
pub async fn sign_in(State(state): State<AppState>, ctx: Ctx, body: JsonBody) -> AppResult<Response> {
    let (username, password) = super::login::credentials(&body)?;
    let name = short(&body, "device_name", NAME_MAX).unwrap_or_else(|| "Device".into());
    let platform = short(&body, "platform", 40);
    let app_version = short(&body, "app_version", 40);
    let detail = format!("Device “{name}”{}", platform.as_deref().map(|p| format!(" ({p})")).unwrap_or_default());
    let user = super::login::sign_in(&state, &ctx, &username, &password, Some(detail)).await?;
    let (u, ip) = (user.clone(), ctx.ip.clone());
    let (access, refresh, device) = state
        .db
        .tx(move |c| {
            let n: i64 = c.query_row("SELECT COUNT(*) FROM device_sessions WHERE user_id = ?", [&u.id], |r| r.get(0))?;
            if n >= MAX_DEVICES {
                // the longest unused one makes room
                c.execute(
                    "DELETE FROM device_sessions WHERE id = (SELECT id FROM device_sessions WHERE user_id = ?
                     ORDER BY COALESCE(last_used_at, created_at) LIMIT 1)",
                    [&u.id],
                )?;
            }
            let id = crate::util::uuid();
            c.execute(
                "INSERT INTO device_sessions (id, user_id, name, platform, app_version, refresh_hash, refresh_expires_at, token_version, last_used_at, last_ip)
                 VALUES (?, ?, ?, ?, ?, ?, 0, ?, datetime('now'), ?)",
                params![id, u.id, name, platform, app_version, sha(&crate::util::uuid()), u.token_version, ip],
            )?;
            let (a, r) = issue(c, &id, None)?;
            Ok((a, r, device(c, &id)?.unwrap_or(Value::Null)))
        })
        .await?;
    Ok(token_answer(&access, &refresh, device, &user))
}

fn invalid_grant() -> Response {
    let mut res =
        (StatusCode::UNAUTHORIZED, Json(json!({ "error": "This device was signed out. Sign in again.", "code": "invalid_grant" })))
            .into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// POST /api/auth/refresh { refresh_token }: a new access and refresh token; the old ones stop working.
pub async fn refresh(State(state): State<AppState>, ctx: Ctx, body: JsonBody) -> AppResult<Response> {
    let token = body.str("refresh_token");
    if !token.starts_with(REFRESH_PREFIX) || token.len() > 200 {
        return Ok(invalid_grant());
    }
    let ip = ctx.ip.clone();
    let out = state
        .db
        .tx(move |c| {
            let h = sha(&token);
            let row: Option<(String, String, i64, i64)> = c
                .query_row("SELECT id, user_id, refresh_expires_at, token_version FROM device_sessions WHERE refresh_hash = ?", [&h], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .optional()?;
            let Some((id, user_id, expires, tv)) = row else {
                // a refresh token that was already replaced: someone copied it, so the device is signed out
                let reused: Option<(String, String)> = c
                    .query_row("SELECT user_id, name FROM device_sessions WHERE prev_refresh_hash = ?", [&h], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .optional()?;
                if let Some((uid, name)) = reused {
                    c.execute("DELETE FROM device_sessions WHERE prev_refresh_hash = ?", [&h])?;
                    let who = activity::Who { id: Some(uid), username: None, ip: Some(ip.clone()) };
                    let detail = format!("Device “{name}”: an old refresh token was used again, so the device was signed out");
                    activity::log(c, &who, "auth.device_token_reused", activity::Entry { detail: Some(&detail), ..Default::default() });
                }
                return Ok(None);
            };
            let user = auth::account_by_id(c, &user_id)?;
            let Some(user) = user.filter(|u| u.token_version == tv && expires >= now_ms()) else {
                c.execute("DELETE FROM device_sessions WHERE id = ?", [&id])?;
                return Ok(None);
            };
            let (a, r) = issue(c, &id, Some(&token))?;
            c.execute("UPDATE device_sessions SET last_used_at = datetime('now'), last_ip = ? WHERE id = ?", [&ip, &id])?;
            Ok(Some((a, r, device(c, &id)?.unwrap_or(Value::Null), user)))
        })
        .await?;
    Ok(match out {
        Some((access, refresh, device, user)) => token_answer(&access, &refresh, device, &user),
        None => invalid_grant(),
    })
}

/// POST /api/auth/revoke { refresh_token }: sign this device out (works with an expired access token).
/// The same answer whether or not the token existed.
pub async fn revoke(State(state): State<AppState>, device: CurrentDevice, body: JsonBody) -> AppResult<Json<Value>> {
    let token = body.str("refresh_token");
    let current = device.0;
    state
        .db
        .call(move |c| {
            if token.starts_with(REFRESH_PREFIX) {
                c.execute("DELETE FROM device_sessions WHERE refresh_hash = ?", [sha(&token)])?;
            }
            if let Some(id) = current {
                c.execute("DELETE FROM device_sessions WHERE id = ?", [&id])?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

/// GET /api/devices: my signed-in devices, the one asking marked `current`.
pub async fn list(State(state): State<AppState>, User(u): User, device: CurrentDevice) -> AppResult<Json<Value>> {
    let current = device.0;
    let devices = state
        .db
        .call(move |c| {
            let mut st = c.prepare_cached(&format!(
                "SELECT {DEVICE_COLS} FROM device_sessions WHERE user_id = ? AND token_version = ?
                 ORDER BY COALESCE(last_used_at, created_at) DESC"
            ))?;
            let rows = st.query_map(params![u.id, u.token_version], |r| device_json(r, current.as_deref()))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({ "devices": devices })))
}

/// PATCH /api/devices/:id { name }: rename one of my devices.
pub async fn rename(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let Some(name) = short(&body, "name", NAME_MAX) else { return Err(AppError::bad("Give the device a name.")) };
    let n = state
        .db
        .call(move |c| Ok(c.execute("UPDATE device_sessions SET name = ? WHERE id = ? AND user_id = ?", params![name, id, u.id])?))
        .await?;
    if n == 0 {
        return Err(AppError::not_found("Device not found"));
    }
    Ok(Json(json!({ "success": true })))
}

/// DELETE /api/devices/:id: sign one of my devices out (a lost phone).
pub async fn remove(State(state): State<AppState>, ctx: Ctx, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let uid = u.id.clone();
    let name = state
        .db
        .call(move |c| {
            let name: Option<String> =
                c.query_row("SELECT name FROM device_sessions WHERE id = ? AND user_id = ?", [&id, &uid], |r| r.get(0)).optional()?;
            c.execute("DELETE FROM device_sessions WHERE id = ? AND user_id = ?", [&id, &uid])?;
            Ok(name)
        })
        .await?;
    let Some(name) = name else { return Err(AppError::not_found("Device not found")) };
    activity::log_async(&state, ctx.who(&u), "account.device_signed_out", None, Some(name)).await;
    Ok(Json(json!({ "success": true })))
}

/// After "sign out everywhere" (or a password change) from a device: that device stays signed in.
pub fn keep(c: &Connection, device: Option<&str>, user_id: &str) -> rusqlite::Result<()> {
    if let Some(id) = device {
        c.execute(
            "UPDATE device_sessions SET token_version = (SELECT COALESCE(token_version, 0) FROM users WHERE id = ?1) WHERE id = ?2 AND user_id = ?1",
            [user_id, id],
        )?;
    }
    Ok(())
}

/// Delete-user: the account's devices (also covered by the foreign key, said here for clarity).
pub fn forget(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM device_sessions WHERE user_id = ?", [user_id])?;
    Ok(())
}

/// The hourly sweep: devices whose refresh token ran out, or that were signed out everywhere.
pub fn sweep(c: &Connection) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM device_sessions WHERE refresh_expires_at < ?1
           OR token_version != (SELECT COALESCE(token_version, 0) FROM users WHERE users.id = device_sessions.user_id)",
        [now_ms()],
    )?;
    Ok(())
}

/// For the connector tool and the account page: my devices, newest use first.
pub fn of_user(c: &Connection, user_id: &str) -> rusqlite::Result<Vec<Value>> {
    let mut st = c.prepare_cached(&format!(
        "SELECT {DEVICE_COLS} FROM device_sessions d WHERE user_id = ?
           AND token_version = (SELECT COALESCE(token_version, 0) FROM users WHERE users.id = d.user_id)
         ORDER BY COALESCE(last_used_at, created_at) DESC"
    ))?;
    let rows = st.query_map([user_id], |r| device_json(r, None))?;
    rows.collect()
}
