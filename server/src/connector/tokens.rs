//! AI connector tokens: what an AI app (Claude, …) may do in each app of an AkulavBox account.
//!
//! A token is `akb_` + 32 random bytes (base64url). Only its SHA-256 is stored (connector_tokens), with
//! its scopes: `{ box: 'read' | 'write', tasks: … }` (a missing app means no access; scopes of removed
//! apps are dropped as they are read). Tokens made by hand (/connect) live until they expire or are
//! revoked; tokens of an app that signed in through OAuth expire after a day and come back with their
//! refresh token (90 days, a new pair each time).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::auth::Account;
use crate::db::{one, scalar};
use crate::error::{AppError, AppResult};

pub const LEVELS: &[&str] = &["read", "write"];
const MAX_PER_USER: i64 = 50;
pub const ACCESS_TTL: i64 = 24 * 3600;
const REFRESH_TTL: i64 = 90 * 24 * 3600;

pub fn sha(s: &str) -> String {
    crate::util::sha256_hex(s)
}

pub fn new_secret(prefix: &str) -> String {
    format!("{prefix}{}", crate::util::b64url(&crate::util::random_bytes::<32>()))
}

/// A time `secs` from now in SQLite's format (what the table compares against).
fn sql_time(secs: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(secs)).format("%Y-%m-%d %H:%M:%S").to_string()
}

fn app_ids() -> impl Iterator<Item = &'static str> {
    crate::apps::APPS.iter().map(|a| a.id)
}

/// Scopes: `{ app: 'read' | 'write' }` for known apps only, in the apps' order.
pub type Scopes = Vec<(&'static str, &'static str)>;

pub fn clean_scopes(input: Option<&Value>) -> Scopes {
    let Some(obj) = input.and_then(Value::as_object) else { return Vec::new() };
    app_ids()
        .filter_map(|id| obj.get(id).and_then(Value::as_str).and_then(|l| LEVELS.iter().find(|x| **x == l)).map(|l| (id, *l)))
        .collect()
}

/// OAuth scope strings ("box:read tasks:write") to scopes. An empty string means nothing.
pub fn scopes_from_string(s: &str) -> Scopes {
    let mut out: Scopes = Vec::new();
    for part in s.split(|c: char| c.is_whitespace() || c == ',').filter(|p| !p.is_empty()) {
        let (app, level) = part.split_once(':').unwrap_or((part, ""));
        let (Some(app), Some(level)) = (app_ids().find(|a| *a == app), LEVELS.iter().find(|l| **l == level)) else { continue };
        match out.iter_mut().find(|(a, _)| *a == app) {
            Some(slot) if slot.1 != "write" => slot.1 = level,
            Some(_) => {}
            None => out.push((app, level)),
        }
    }
    out
}

pub fn scopes_to_string(s: &Scopes) -> String {
    s.iter().map(|(a, l)| format!("{a}:{l}")).collect::<Vec<_>>().join(" ")
}

pub fn scopes_json(s: &Scopes) -> Value {
    Value::Object(s.iter().map(|(a, l)| ((*a).to_owned(), json!(l))).collect::<Map<_, _>>())
}

pub fn level(s: &Scopes, app: &str) -> Option<&'static str> {
    s.iter().find(|(a, _)| *a == app).map(|(_, l)| *l)
}

fn parse_scopes(text: Option<&str>) -> Scopes {
    clean_scopes(text.and_then(|t| serde_json::from_str::<Value>(t).ok()).as_ref())
}

fn shape(r: &Value) -> Value {
    let oauth = r["kind"].as_str() == Some("oauth");
    json!({
        "id": r["id"], "name": r["name"], "kind": r["kind"], "client_id": r["client_id"], "prefix": r["prefix"],
        "scopes": scopes_json(&parse_scopes(r["scopes"].as_str())),
        "created_at": r["created_at"], "last_used_at": r["last_used_at"],
        "expires_at": if oauth { r["refresh_expires_at"].clone() } else { r["expires_at"].clone() },
    })
}

pub struct Created {
    pub token: String,
    pub refresh: Option<String>,
    pub expires_in: Option<i64>,
    pub row: Value,
}

/// A new token. `days`: None for one that never expires. OAuth tokens (client) also get a refresh token.
pub fn create(c: &Connection, user_id: &str, name: &str, scopes: &Scopes, days: Option<f64>, client: Option<&str>) -> AppResult<Created> {
    if scopes.is_empty() {
        return Err(AppError::bad("Give the connector access to at least one app."));
    }
    if scalar::<i64>(c, "SELECT COUNT(*) FROM connector_tokens WHERE user_id = ?", [user_id])?.unwrap_or(0) >= MAX_PER_USER {
        return Err(AppError::bad(format!("An account can have up to {MAX_PER_USER} connectors. Revoke one you no longer use.")));
    }
    let id = crate::util::uuid();
    let token = new_secret("akb_");
    let refresh = client.map(|_| new_secret("akbr_"));
    let expires =
        if client.is_some() { Some(sql_time(ACCESS_TTL)) } else { days.filter(|d| *d > 0.0).map(|d| sql_time((d * 86400.0) as i64)) };
    let name = crate::util::take_chars(name.trim(), 80);
    let name = if name.is_empty() { "Connector".to_owned() } else { name };
    c.execute(
        "INSERT INTO connector_tokens (id, user_id, name, kind, client_id, token_hash, prefix, refresh_hash, scopes, expires_at, refresh_expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            id,
            user_id,
            name,
            if client.is_some() { "oauth" } else { "token" },
            client,
            sha(&token),
            &token[..10],
            refresh.as_deref().map(sha),
            scopes_json(scopes).to_string(),
            expires,
            refresh.as_ref().map(|_| sql_time(REFRESH_TTL)),
        ],
    )?;
    let row = one(c, "SELECT * FROM connector_tokens WHERE id = ?", [&id])?.map(|r| shape(&r)).unwrap_or(Value::Null);
    Ok(Created { token, refresh, expires_in: client.map(|_| ACCESS_TTL), row })
}

fn expired(t: &Value) -> bool {
    t.as_str().is_some_and(|t| t < sql_time(0).as_str())
}

/// A verified token: its row and account.
#[derive(Clone, Debug)]
pub struct Verified {
    pub id: String,
    pub user: Account,
    pub scopes: Scopes,
    pub name: String,
}

/// last_used_at is written at most once a minute per token: a busy AI makes many calls.
#[derive(Default)]
pub struct Touches(Mutex<HashMap<String, Instant>>);

pub fn verify(c: &Connection, touches: &Touches, token: &str) -> AppResult<Option<Verified>> {
    if !token.starts_with("akb_") || token.len() > 200 {
        return Ok(None);
    }
    let Some(r) = one(c, "SELECT * FROM connector_tokens WHERE token_hash = ?", [sha(token)])? else { return Ok(None) };
    if expired(&r["expires_at"]) {
        return Ok(None);
    }
    let Some(user) = crate::auth::account_by_id(c, r["user_id"].as_str().unwrap_or(""))? else { return Ok(None) };
    let id = r["id"].as_str().unwrap_or("").to_owned();
    let due = {
        let mut m = touches.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = m.get(&id).is_none_or(|t| t.elapsed().as_secs() > 60);
        if due {
            if m.len() > 2000 {
                m.clear();
            }
            m.insert(id.clone(), Instant::now());
        }
        due
    };
    if due {
        c.execute("UPDATE connector_tokens SET last_used_at = datetime('now') WHERE id = ?", [&id])?;
    }
    Ok(Some(Verified { id, user, scopes: parse_scopes(r["scopes"].as_str()), name: r["name"].as_str().unwrap_or("").to_owned() }))
}

pub struct Refreshed {
    pub token: String,
    pub refresh: String,
    pub scopes: Scopes,
}

/// A refresh token → a new access + refresh pair for the same grant (the old ones stop working).
pub fn refresh(c: &Connection, refresh_token: &str, client_id: Option<&str>) -> AppResult<Option<Refreshed>> {
    if !refresh_token.starts_with("akbr_") {
        return Ok(None);
    }
    let Some(r) = one(c, "SELECT * FROM connector_tokens WHERE refresh_hash = ?", [sha(refresh_token)])? else { return Ok(None) };
    if expired(&r["refresh_expires_at"]) || client_id.is_some_and(|cid| r["client_id"].as_str() != Some(cid)) {
        return Ok(None);
    }
    let token = new_secret("akb_");
    let next = new_secret("akbr_");
    c.execute(
        "UPDATE connector_tokens SET token_hash = ?, prefix = ?, refresh_hash = ?, expires_at = ?, refresh_expires_at = ?, last_used_at = datetime('now') WHERE id = ?",
        params![sha(&token), &token[..10], sha(&next), sql_time(ACCESS_TTL), sql_time(REFRESH_TTL), r["id"].as_str()],
    )?;
    Ok(Some(Refreshed { token, refresh: next, scopes: parse_scopes(r["scopes"].as_str()) }))
}

pub fn list(c: &Connection, user_id: &str) -> AppResult<Vec<Value>> {
    Ok(crate::db::all(c, "SELECT * FROM connector_tokens WHERE user_id = ? ORDER BY created_at DESC", [user_id])?
        .iter()
        .map(shape)
        .collect())
}

/// Revoke one of the account's tokens; true when there was one.
pub fn revoke(c: &Connection, user_id: &str, id: &str) -> AppResult<bool> {
    Ok(c.execute("DELETE FROM connector_tokens WHERE id = ? AND user_id = ?", [id, user_id])? > 0)
}

/// Revoke by the token itself (OAuth revocation endpoint), access or refresh.
pub fn revoke_token(c: &Connection, token: &str) -> AppResult<bool> {
    let h = sha(token);
    let id: Option<String> =
        c.query_row("SELECT id FROM connector_tokens WHERE token_hash = ?1 OR refresh_hash = ?1", [&h], |r| r.get(0)).optional()?;
    if let Some(id) = &id {
        c.execute("DELETE FROM connector_tokens WHERE id = ?", [id])?;
    }
    Ok(id.is_some())
}

/// Change a token's name or scopes.
pub fn update(c: &Connection, user_id: &str, id: &str, name: Option<&Value>, scopes: Option<&Value>) -> AppResult<Option<Value>> {
    let Some(r) = one(c, "SELECT * FROM connector_tokens WHERE id = ?", [id])? else { return Ok(None) };
    if r["user_id"].as_str() != Some(user_id) {
        return Ok(None);
    }
    let clean = match scopes {
        Some(s) => clean_scopes(Some(s)),
        None => parse_scopes(r["scopes"].as_str()),
    };
    if clean.is_empty() {
        return Err(AppError::bad("Give the connector access to at least one app."));
    }
    let n = match name {
        Some(n) => {
            let t = crate::util::take_chars(crate::js::string(Some(n)).trim(), 80);
            if t.is_empty() { r["name"].as_str().unwrap_or("").to_owned() } else { t }
        }
        None => r["name"].as_str().unwrap_or("").to_owned(),
    };
    c.execute("UPDATE connector_tokens SET name = ?, scopes = ? WHERE id = ?", params![n, scopes_json(&clean).to_string(), id])?;
    Ok(one(c, "SELECT * FROM connector_tokens WHERE id = ?", [id])?.map(|r| shape(&r)))
}

/// Delete-user: the account's connectors and its pending OAuth codes.
pub fn forget_user(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM connector_tokens WHERE user_id = ?", [user_id])?;
    c.execute("DELETE FROM oauth_codes WHERE user_id = ?", [user_id])?;
    Ok(())
}

/// Expired tokens and codes go (hourly).
pub fn sweep(c: &Connection) -> rusqlite::Result<()> {
    let now = sql_time(0);
    c.execute(
        "DELETE FROM connector_tokens WHERE (kind = 'token' AND expires_at IS NOT NULL AND expires_at < ?1) OR (kind = 'oauth' AND refresh_expires_at < ?1)",
        [&now],
    )?;
    c.execute("DELETE FROM oauth_codes WHERE expires_at < ?", [crate::util::now_ms()])?;
    // apps that registered but were never used for a month
    c.execute("DELETE FROM oauth_clients WHERE last_used_at IS NULL AND created_at < datetime('now', '-30 days')", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes() {
        let s = scopes_from_string("box:read tasks:write box:write documents:read budget:write");
        assert_eq!(s, vec![("box", "write"), ("tasks", "write")]);
        assert_eq!(scopes_to_string(&s), "box:write tasks:write");
        // a removed app's scope (e-Management, Purse) is dropped
        let old = clean_scopes(Some(&json!({ "documents": "write", "tasks": "read" })));
        assert_eq!(old, vec![("tasks", "read")]);
    }

    #[test]
    fn hashes_like_node() {
        assert_eq!(sha("akb_x"), crate::util::sha256_hex("akb_x"));
        assert_eq!(sha("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
