//! Sign-in tokens and passwords.
//!
//! JWTs carry `{ id, username, role, tv }` and are HS256 only. `tv` must equal users.token_version:
//! bumping it (password change, admin reset, "sign out everywhere") revokes every older token.
//! Verifying a token also loads the account, so deleted accounts and changed roles take effect at once.
//! Tokens and bcrypt hashes are byte-compatible with the ones the Node server issued.

use std::sync::LazyLock;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Shortest password accepted when one is set or changed (existing ones keep working).
pub const PASSWORD_MIN: usize = 8;
/// API calls (not media URLs) get a fresh token once a day: sliding sessions.
pub const REFRESH_AFTER_SECS: i64 = 24 * 3600;
const BCRYPT_COST: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub id: String,
    pub username: String,
    pub role: String,
    #[serde(default)]
    pub tv: i64,
    #[serde(default)]
    pub iat: i64,
    pub exp: i64,
}

/// An account as the tokens see it.
#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub id: String,
    pub username: String,
    pub role: String,
    pub token_version: i64,
}

impl Account {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }

    /// What the pages see of an account (`request.user`): no token version.
    pub fn public(&self) -> serde_json::Value {
        serde_json::json!({ "id": self.id, "username": self.username, "role": self.role })
    }
}

/// Give an account a new username. Sessions stay signed in: tokens are tied to the id.
pub fn rename_user(c: &Connection, user_id: &str, name: &str) -> rusqlite::Result<bool> {
    Ok(c.prepare_cached("UPDATE users SET username = ? WHERE id = ?")?.execute([name, user_id])? > 0)
}

pub fn account_by_id(c: &Connection, id: &str) -> rusqlite::Result<Option<Account>> {
    c.prepare_cached("SELECT id, username, COALESCE(role, 'user'), COALESCE(token_version, 0) FROM users WHERE id = ?")?
        .query_row([id], |r| Ok(Account { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, token_version: r.get(3)? }))
        .optional()
}

/// Sign a login token that lives `ttl_secs`.
pub fn sign(secret: &str, user: &Account, ttl_secs: i64) -> String {
    let iat = crate::util::now_secs();
    let claims = Claims {
        id: user.id.clone(),
        username: user.username.clone(),
        role: user.role.clone(),
        tv: user.token_version,
        iat,
        exp: iat + ttl_secs,
    };
    jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &EncodingKey::from_secret(secret.as_bytes())).unwrap_or_default()
}

/// Check the signature and expiry only (HS256; no "none", no switching to another family).
pub fn decode(secret: &str, token: &str) -> Option<Claims> {
    let mut v = Validation::new(Algorithm::HS256);
    v.leeway = 0;
    v.validate_aud = false;
    jsonwebtoken::decode::<Claims>(token, &DecodingKey::from_secret(secret.as_bytes()), &v).ok().map(|d| d.claims)
}

/// Why a token was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Invalid,
    Gone,
    Revoked,
}

/// Verify a token AND that it still belongs to a live account whose sessions weren't revoked.
pub fn authenticate(c: &Connection, secret: &str, token: &str) -> Result<(Claims, Account), Refusal> {
    let claims = decode(secret, token).ok_or(Refusal::Invalid)?;
    let user = account_by_id(c, &claims.id).ok().flatten().ok_or(Refusal::Gone)?;
    if claims.tv != user.token_version {
        return Err(Refusal::Revoked);
    }
    Ok((claims, user))
}

pub fn hash_password(pw: &str) -> anyhow::Result<String> {
    Ok(bcrypt::hash(pw, BCRYPT_COST)?)
}

/// bcrypt is slow on purpose: run it off the async workers.
pub async fn hash_password_async(pw: String) -> AppResult<String> {
    Ok(tokio::task::spawn_blocking(move || hash_password(&pw)).await??)
}

pub async fn verify_password(pw: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || bcrypt::verify(pw, &hash).unwrap_or(false)).await.unwrap_or(false)
}

/// What a username may be: 1–32 letters, numbers, spaces, dots, dashes or underscores.
pub static USERNAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}._ -]{1,32}$").expect("valid regex"));

/// Why `name` can't be a username (for the account `self_id`, which may keep its own), or None.
pub fn username_problem(c: &Connection, name: &str, self_id: Option<&str>) -> rusqlite::Result<Option<&'static str>> {
    if !USERNAME_RE.is_match(name) {
        return Ok(Some("Usernames are 1–32 letters, numbers, spaces, dots, dashes or underscores."));
    }
    let other: Option<String> =
        c.prepare_cached("SELECT id FROM users WHERE username = ? COLLATE NOCASE")?.query_row([name], |r| r.get(0)).optional()?;
    Ok(match other {
        Some(id) if Some(id.as_str()) != self_id => Some("That username is already taken."),
        _ => None,
    })
}

/// Sign an account out on every device. False when there's no such account.
pub fn revoke_sessions(c: &Connection, user_id: &str) -> rusqlite::Result<bool> {
    Ok(c.prepare_cached("UPDATE users SET token_version = COALESCE(token_version, 0) + 1 WHERE id = ?")?.execute([user_id])? > 0)
}

/// Store a new password hash; every existing session of that account stops working.
pub fn set_password(c: &Connection, user_id: &str, hash: &str) -> rusqlite::Result<bool> {
    let changed = c.prepare_cached("UPDATE users SET password_hash = ? WHERE id = ?")?.execute([hash, user_id])? > 0;
    Ok(changed && revoke_sessions(c, user_id)?)
}

/// What the auth middleware found for a request: filled in by `http::context`.
#[derive(Clone, Debug)]
pub enum TokenAuth {
    None,
    Refused,
    Ok(Account),
}

/// A signed-in account (Authorization header, `?token=`, or a form's `token`): verifyUser.
pub struct User(pub Account);

/// A signed-in admin: verifyAdmin.
pub struct Admin(pub Account);

impl FromRequestParts<AppState> for User {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        match parts.extensions.get::<TokenAuth>() {
            Some(TokenAuth::Ok(a)) => Ok(User(a.clone())),
            _ => Err(AppError::unauthorized("Unauthorized")),
        }
    }
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        match parts.extensions.get::<TokenAuth>() {
            Some(TokenAuth::Ok(a)) if a.is_admin() => Ok(Admin(a.clone())),
            Some(TokenAuth::Ok(_)) => Err(AppError::forbidden("Admins only")),
            _ => Err(AppError::unauthorized("Unauthorized access")),
        }
    }
}

/// For real form posts (zip and backup downloads are navigations, so they can't set headers): the
/// token comes in the `token` field instead.
pub async fn user_from_form(state: &AppState, auth: &TokenAuth, form_token: Option<&str>) -> AppResult<Account> {
    if let TokenAuth::Ok(a) = auth {
        return Ok(a.clone());
    }
    let token = form_token.ok_or_else(|| AppError::unauthorized("Unauthorized"))?.to_owned();
    let secret = state.cfg.jwt_secret.clone();
    state.db.call(move |c| authenticate(c, &secret, &token).map(|(_, a)| a).map_err(|_| AppError::unauthorized("Unauthorized"))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip_and_refuse_other_secrets() {
        let a = Account { id: "u1".into(), username: "ann".into(), role: "user".into(), token_version: 2 };
        let t = sign("secret-secret-secret", &a, 60);
        let c = decode("secret-secret-secret", &t).unwrap();
        assert_eq!((c.id.as_str(), c.tv), ("u1", 2));
        assert!(decode("another-secret-123", &t).is_none());
        assert!(decode("secret-secret-secret", &sign("secret-secret-secret", &a, -10)).is_none());
    }

    #[test]
    fn reads_a_token_signed_by_the_node_server() {
        // signed by Node's jsonwebtoken: { id, username, role, tv: 3 }, HS256, expiresIn '100y'
        let t = include_str!("../tests/fixtures/node-token.txt").trim();
        let c = decode("test-secret-0123456789", t).expect("a Node token verifies");
        assert_eq!((c.id.as_str(), c.role.as_str(), c.tv), ("admin-uuid-0000", "admin", 3));
        assert!(decode("another-secret-123", t).is_none());
    }

    #[test]
    fn usernames() {
        assert!(USERNAME_RE.is_match("Ana-Maria_2"));
        assert!(USERNAME_RE.is_match("Ștefan"));
        assert!(!USERNAME_RE.is_match("a/b"));
        assert!(!USERNAME_RE.is_match(""));
    }

    #[test]
    fn bcrypt_reads_node_hashes() {
        // the fixed dummy hash the Node server used ($2a$, cost 10)
        let h = "$2a$10$Jnv5lT7RJLJJvQ0AAmxv6eime6Gfw01631tRjeKrt8YnrAByljOI.";
        assert!(!bcrypt::verify("admin", h).unwrap());
        let mine = hash_password("admin").unwrap();
        assert!(bcrypt::verify("admin", &mine).unwrap());
    }
}
