//! What a native app (the iPhone app) asks first when it is given a server's address: is this an
//! AkulavBox, which version, what it can do, and how to sign in. Public, so it works before signing in;
//! it tells nothing about the accounts.

use axum::Json;
use axum::extract::State;
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::http::Ctx;
use crate::state::AppState;

/// The version of the native-app API (`/api/server`, `/api/auth/*`, `/api/devices`, `/api/sync/*`,
/// raw uploads). Raised only when a change would break an app built for the previous one.
pub const API_VERSION: u32 = 1;

/// A stable id for this server, so an app can tell two servers (or a server moved to a new address)
/// apart. Derived from JWT_SECRET, which it doesn't reveal.
fn instance_id(secret: &str) -> String {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else { return String::new() };
    mac.update(b"akulavbox-instance");
    hex::encode(mac.finalize().into_bytes())[..24].to_owned()
}

/// GET /api/server (also /.well-known/akulavbox).
pub async fn info(State(state): State<AppState>, ctx: Ctx) -> Json<Value> {
    let apps: Vec<Value> =
        crate::apps::APPS.iter().map(|a| json!({ "id": a.id, "name": a.name, "path": a.path, "color": a.color })).collect();
    let downloads = state.jobs.downloader.status();
    Json(json!({
        "name": crate::NAME,
        "version": crate::VERSION,
        "author": crate::AUTHOR,
        "api": API_VERSION,
        "instance": instance_id(&state.cfg.jwt_secret),
        "url": ctx.base_url(&state.cfg.public_url),
        "https": ctx.https || state.cfg.public_url.starts_with("https://"),
        "apps": apps,
        "auth": {
            "password": true,
            "device_tokens": true,
            "token_endpoint": "/api/auth/token",
            "refresh_endpoint": "/api/auth/refresh",
            "revoke_endpoint": "/api/auth/revoke",
            "access_ttl": crate::account::devices::ACCESS_TTL_SECS,
            "refresh_ttl": crate::account::devices::REFRESH_TTL_DAYS * 86_400,
        },
        "capabilities": {
            "devices": true,
            "sync": true,
            "status_wait": crate::trove::sync::WAIT_MAX_SECS,
            "thumbnails": crate::trove::thumbs::WIDTHS,
            "range_download": true,
            "resumable_upload": true,
            "raw_upload": true,
            "upload_chunk_max": crate::trove::routes::UPLOAD_MAX,
            "downloads": downloads.get("available").cloned().unwrap_or(Value::Bool(false)),
            "tasks": true,
            "connector": true,
            "push": false,
        },
    }))
}
