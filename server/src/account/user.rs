//! The signed-in account: profile, settings, password, username, other sessions, recent sign-ins.

use std::sync::LazyLock;

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use regex::Regex;
use serde_json::{Value, json};

use super::devices::CurrentDevice;
use super::login::confirm_password;
use crate::activity;
use crate::auth::{self, PASSWORD_MIN, User};
use crate::db::{one, scalar};
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody, json_with_cookies};
use crate::js;
use crate::state::AppState;

/// Raster images only: an SVG avatar could carry script if it were ever opened directly.
static AVATAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^data:image/(png|jpeg|webp|gif);base64,[A-Za-z0-9+/]+={0,2}$").expect("valid regex"));

async fn log(state: &AppState, ctx: &Ctx, u: &auth::Account, action: &'static str, detail: Option<String>) {
    activity::log_async(state, ctx.who(u), action, None, detail).await;
}

/// A fresh token (and cookie) for this session after a change that signed the others out.
async fn fresh_token(state: &AppState, ctx: &Ctx, user_id: &str) -> AppResult<(String, String)> {
    let id = user_id.to_owned();
    let acct = state.db.call(move |c| Ok(auth::account_by_id(c, &id)?)).await?.ok_or_else(|| AppError::unauthorized("Unauthorized"))?;
    let token = state.sign(&acct);
    let cookie = crate::session::cookie_for(ctx, &state.cfg.jwt_secret, &token);
    Ok((token, cookie))
}

pub async fn profile(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let id = u.id.clone();
    let v = state
        .db
        .call(move |c| {
            let mut p = one(
                c,
                "SELECT u.id, u.username, u.role, u.quota_bytes, COALESCE(g.bytes, 0) AS used_bytes, u.profile_image, u.created_at, u.show_xxx
                 FROM users u LEFT JOIN trove.usage g ON g.user_id = u.id WHERE u.id = ?",
                [&id],
            )?
            .ok_or_else(|| AppError::unauthorized("Unauthorized"))?;
            let trash: i64 = scalar(c, "SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE owner_id = ? AND trashed_at IS NOT NULL", [&id])?
                .unwrap_or(0);
            // used_bytes is the whole account's storage (every app); trove_bytes Trove's part of it
            let space = crate::apps::space(c, &id)?;
            let trove = p["used_bytes"].clone();
            let o = p.as_object_mut().ok_or_else(AppError::internal)?;
            o.insert("show_xxx".into(), json!(js::truthy(o.get("show_xxx"))));
            o.insert("trash_bytes".into(), json!(trash));
            o.insert("trove_bytes".into(), trove.clone());
            o.insert("used_bytes".into(), space.as_ref().map_or(trove, |s| json!(s.used_bytes)));
            o.insert("space".into(), space.map_or(Value::Null, |s| s.describe()));
            Ok(p)
        })
        .await?;
    Ok(Json(v))
}

/// Account settings that follow the account to every device: { show_xxx }.
pub async fn settings(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let Some(v) = body.get("show_xxx") else { return Err(AppError::bad("Nothing to change")) };
    let on = js::truthy(Some(v));
    state.db.call(move |c| Ok(c.execute("UPDATE users SET show_xxx = ? WHERE id = ?", rusqlite::params![i64::from(on), u.id])?)).await?;
    Ok(Json(json!({ "success": true, "show_xxx": on })))
}

pub async fn set_profile(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let img = body.get("profile_image").filter(|v| js::truthy(Some(v)));
    let img = match img {
        None => None,
        Some(Value::String(s)) if AVATAR.is_match(s) && s.len() <= 2_000_000 => Some(s.clone()),
        Some(_) => return Err(AppError::bad("Invalid image")),
    };
    state.db.call(move |c| Ok(c.execute("UPDATE users SET profile_image = ? WHERE id = ?", rusqlite::params![img, u.id])?)).await?;
    Ok(Json(json!({ "success": true })))
}

async fn password_hash_of(state: &AppState, id: &str) -> AppResult<Option<(String, String)>> {
    let id = id.to_owned();
    state
        .db
        .call(move |c| {
            Ok(one(c, "SELECT username, password_hash FROM users WHERE id = ?", [&id])?
                .map(|r| (js::string(r.get("username")), js::string(r.get("password_hash")))))
        })
        .await
}

/// Changing the password signs out every other session; this one gets a fresh token.
pub async fn password(
    State(state): State<AppState>,
    ctx: Ctx,
    User(u): User,
    device: CurrentDevice,
    body: JsonBody,
) -> AppResult<Response> {
    let new = body.get("newPassword").filter(|v| js::truthy(Some(v))).map(|v| js::string(Some(v))).unwrap_or_default();
    if new.encode_utf16().count() < PASSWORD_MIN {
        return Err(AppError::bad(format!("New password must be at least {PASSWORD_MIN} characters.")));
    }
    let current = body.get("currentPassword").filter(|v| js::truthy(Some(v))).map(|v| js::string(Some(v))).unwrap_or_default();
    let ok = match password_hash_of(&state, &u.id).await? {
        Some((_, hash)) => confirm_password(&state, &u.id, current, hash).await?,
        None => false,
    };
    if !ok {
        log(&state, &ctx, &u, "account.password_change_failed", Some("Wrong current password".into())).await;
        return Err(AppError::bad("Current password is incorrect"));
    }
    let hash = auth::hash_password_async(new).await?;
    let id = u.id.clone();
    let dev = device.0;
    state
        .db
        .tx(move |c| {
            auth::set_password(c, &id, &hash)?;
            // a device that changed the password stays signed in, like the browser that did
            Ok(super::devices::keep(c, dev.as_deref(), &id)?)
        })
        .await?;
    log(&state, &ctx, &u, "account.password_changed", None).await;
    let (token, cookie) = fresh_token(&state, &ctx, &u.id).await?;
    Ok(json_with_cookies(json!({ "success": true, "token": token }), [cookie]))
}

/// A new username, confirmed with the password. Sessions stay signed in (tokens are tied to the id);
/// this one gets a fresh token, so the name it carries is the new one.
pub async fn username(State(state): State<AppState>, ctx: Ctx, User(u): User, body: JsonBody) -> AppResult<Response> {
    let name = js::string(body.get("username").filter(|v| js::truthy(Some(v)))).trim().to_owned();
    let (n, id) = (name.clone(), u.id.clone());
    if let Some(problem) = state.db.call(move |c| Ok(auth::username_problem(c, &n, Some(&id))?)).await? {
        return Err(AppError::bad(problem));
    }
    let pw = body.get("password").filter(|v| js::truthy(Some(v))).map(|v| js::string(Some(v))).unwrap_or_default();
    let Some((before, hash)) = password_hash_of(&state, &u.id).await? else { return Err(AppError::bad("The password is incorrect.")) };
    if !confirm_password(&state, &u.id, pw, hash).await? {
        return Err(AppError::bad("The password is incorrect."));
    }
    if before != name {
        let (n, id) = (name.clone(), u.id.clone());
        state.db.call(move |c| Ok(auth::rename_user(c, &id, &n)?)).await?;
        log(&state, &ctx, &u, "account.username_changed", Some(format!("Was {before}"))).await;
    }
    let (token, cookie) = fresh_token(&state, &ctx, &u.id).await?;
    Ok(json_with_cookies(json!({ "success": true, "username": name, "token": token }), [cookie]))
}

/// Sign out every other browser and device (a lost phone, a shared computer); this one gets a fresh token.
pub async fn signout_others(State(state): State<AppState>, ctx: Ctx, User(u): User, device: CurrentDevice) -> AppResult<Response> {
    let (id, dev) = (u.id.clone(), device.0);
    state
        .db
        .tx(move |c| {
            auth::revoke_sessions(c, &id)?;
            Ok(super::devices::keep(c, dev.as_deref(), &id)?)
        })
        .await?;
    log(&state, &ctx, &u, "account.signed_out_others", None).await;
    let (token, cookie) = fresh_token(&state, &ctx, &u.id).await?;
    Ok(json_with_cookies(json!({ "success": true, "token": token }), [cookie]))
}

/// My recent sign-ins, failed ones included, so a stranger's attempt stands out.
pub async fn recent(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let items = state
        .db
        .call(move |c| {
            let q = activity::Query { user_id: Some(u.id), kind: Some("signin".into()), limit: 25, ..Default::default() };
            Ok(activity::list(c, &q)?.0)
        })
        .await?;
    let out: Vec<Value> =
        items.iter().map(|a| json!({ "at": a["at"], "action": a["action"], "detail": a["detail"], "ip": a["ip"] })).collect();
    Ok(Json(json!(out)))
}
