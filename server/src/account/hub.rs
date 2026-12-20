//! The pages of AkulavBox around the apps: sign-in (/login), the app launcher (/), the Admin console
//! (/admin), settings, profile, AI connectors (/connect) and Trove's page at /box/. They are static
//! files; each page asks the API who is signed in and goes to /login when nobody is. Plus the session
//! routes the pages and Tick's account menu use.

use std::sync::OnceLock;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::auth::User;
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, json_with_cookies};
use crate::session;
use crate::state::AppState;

/// A page of the hub (or Trove's), versioned and with its CSP.
pub async fn page(state: &AppState, headers: &HeaderMap, rel: &str) -> Response {
    let file = state.cfg.web(rel);
    match state.assets.page_async(file.clone()).await {
        Ok(p) => crate::assets::page_response(headers, &p, Some(&p.csp)),
        Err(e) => {
            tracing::error!("page {} unreadable: {e}", file.display());
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

macro_rules! page_route {
    ($name:ident, $file:expr) => {
        pub async fn $name(State(state): State<AppState>, headers: HeaderMap) -> Response {
            page(&state, &headers, $file).await
        }
    };
}
page_route!(launcher, "hub/index.html");
page_route!(login_page, "hub/login.html");
page_route!(admin_page, "hub/admin.html");
page_route!(settings_page, "hub/settings.html");
page_route!(profile_page, "hub/profile.html");
page_route!(connect_page, "hub/connect.html");
// an AI app asks to connect (the rest of OAuth is in the connector)
page_route!(authorize_page, "hub/authorize.html");
page_route!(trove_page, "apps/trove/public/index.html");

pub async fn box_redirect() -> Redirect {
    Redirect::permanent("/box/")
}

/// Trove's own install manifest (its files stay at the root paths, so it is mapped here).
pub async fn trove_manifest(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut res = crate::statics::send(&state.cfg.web("apps/trove/public/trove.webmanifest"), &headers, "no-cache")
        .await
        .unwrap_or_else(|| StatusCode::NOT_FOUND.into_response());
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/manifest+json"));
    res
}

/// AkulavBox's own icons and install manifest, at the site's root where browsers and password managers
/// look for them. /apple-touch-icon-precomposed.png is the name iOS tries first.
pub const BRAND_FILES: &[(&str, &str)] = &[
    ("favicon.ico", "favicon.ico"),
    ("favicon.svg", "favicon.svg"),
    ("favicon-32x32.png", "favicon-32x32.png"),
    ("favicon-96x96.png", "favicon-96x96.png"),
    ("icon-192.png", "icon-192.png"),
    ("icon-512.png", "icon-512.png"),
    ("apple-touch-icon.png", "apple-touch-icon.png"),
    ("apple-touch-icon-precomposed.png", "apple-touch-icon.png"),
    ("manifest.webmanifest", "manifest.webmanifest"),
];

pub async fn brand_file(state: &AppState, headers: &HeaderMap, file: &str) -> Response {
    let manifest = file.ends_with(".webmanifest");
    let path = state.cfg.web("hub/brand").join(file);
    let mut res = crate::statics::send(&path, headers, if manifest { "no-cache" } else { "public, max-age=86400" })
        .await
        .unwrap_or_else(|| StatusCode::NOT_FOUND.into_response());
    if manifest {
        res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/manifest+json"));
    }
    res
}

/// /hub/vendor/vue.js without a revision (pages from before 5.2, scripts that name it): gzipped on first
/// use, with an ETag, revalidated daily.
pub async fn vendor(State(state): State<AppState>, Path(file): Path<String>, headers: HeaderMap) -> Response {
    static VUE: OnceLock<Option<(Vec<u8>, String)>> = OnceLock::new();
    if file != "vue.js" {
        return crate::http::json_status(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
    }
    let path = state.cfg.web("hub/vendor/vue.js");
    let Some((gz, etag)) = VUE.get_or_init(|| {
        let body = std::fs::read(&path).ok()?;
        let etag = format!("\"{}\"", &crate::util::b64url(&Sha1::digest(&body))[..20]);
        Some((crate::http::gzip(&body, 9), etag))
    }) else {
        return crate::http::json_status(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
    };
    let mut res = if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
        StatusCode::NOT_MODIFIED.into_response()
    } else if crate::assets::accepts_gzip(&headers) {
        ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CONTENT_ENCODING, "gzip")], gz.clone()).into_response()
    } else {
        ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], crate::http::gunzip(gz)).into_response()
    };
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
    if let Ok(v) = HeaderValue::from_str(etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    res
}

/// The apps of this server, for the signed-out sign-in page: names, colours and taglines only.
pub async fn catalog() -> Response {
    let apps: Vec<Value> = crate::apps::APPS
        .iter()
        .map(|a| json!({ "id": a.id, "name": a.name, "path": a.path, "tagline": a.tagline, "short": a.short, "color": a.color }))
        .collect();
    let body = json!({ "name": crate::NAME, "version": crate::VERSION, "apps": apps });
    ([(header::CONTENT_TYPE, "application/json; charset=utf-8"), (header::CACHE_CONTROL, "public, max-age=300")], body.to_string())
        .into_response()
}

/// Bearer token (the page's) → the same token in the cookie Tick reads. The launcher calls it on every
/// load, so sessions carry over.
pub async fn session_cookie(State(state): State<AppState>, ctx: Ctx, User(u): User) -> Response {
    let token = ctx.token.clone().unwrap_or_default();
    // a native app's device token is no JWT: its web views (Tick) get a session token of their own
    let token = if token.starts_with(super::devices::ACCESS_PREFIX) { state.sign(&u) } else { token };
    json_with_cookies(json!({ "success": true }), [session::cookie_for(&ctx, &state.cfg.jwt_secret, &token)])
}

fn with_cookie(mut res: Response, cookie: Option<String>) -> Response {
    if let Some(c) = cookie {
        crate::http::add_cookie(&mut res, &c);
    }
    res
}

/// Cookie → token, for a page that lost its stored token (another tab signed in, or storage was
/// cleared). Same-origin only; SameSite=Lax keeps other sites out too.
pub async fn resume(State(state): State<AppState>, ctx: Ctx, headers: HeaderMap) -> Response {
    if !session::same_origin(&headers) {
        return AppError::forbidden("Cross-site request refused.").into_response();
    }
    let s = session::user_of(&state, &ctx, &headers).await;
    let res = match s.user {
        Some((u, token)) => Json(json!({ "token": token, "id": u.id, "username": u.username, "role": u.role })).into_response(),
        None => AppError::unauthorized("Not signed in").into_response(),
    };
    with_cookie(res, s.set_cookie)
}

/// For Tick's account menu (hub/account.js), which only has the cookie: who is signed in, and their
/// profile picture. Read-only.
pub async fn me(State(state): State<AppState>, ctx: Ctx, headers: HeaderMap) -> Response {
    let s = session::user_of(&state, &ctx, &headers).await;
    let mut res = match s.user {
        None => AppError::unauthorized("Not signed in").into_response(),
        Some((u, _)) => {
            let id = u.id.clone();
            // the picture's version from its length and two samples, without reading (or hashing) the
            // whole picture on every page load
            let sig = state
                .db
                .call(move |c| {
                    Ok(c.query_row(
                        "SELECT length(profile_image), substr(profile_image, length(profile_image) / 2, 64), substr(profile_image, -64)
                         FROM users WHERE id = ?",
                        [&id],
                        |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)),
                    )?)
                })
                .await
                .ok();
            let avatar = sig.and_then(|(n, mid, tail)| {
                let n = n.filter(|n| *n > 0)?;
                let v = hex::encode(Sha1::digest(format!("{n}:{}:{}", mid.unwrap_or_default(), tail.unwrap_or_default())));
                Some(format!("/api/session/avatar?v={}", &v[..12]))
            });
            let apps: Vec<Value> =
                crate::apps::APPS.iter().map(|a| json!({ "id": a.id, "name": a.name, "path": a.path, "color": a.color })).collect();
            Json(json!({ "id": u.id, "username": u.username, "role": u.role, "avatar": avatar, "apps": apps })).into_response()
        }
    };
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    with_cookie(res, s.set_cookie)
}

pub async fn avatar(State(state): State<AppState>, ctx: Ctx, headers: HeaderMap) -> Response {
    let s = session::user_of(&state, &ctx, &headers).await;
    let Some((u, _)) = s.user else { return with_cookie(AppError::unauthorized("Not signed in").into_response(), s.set_cookie) };
    let img: Option<String> = state
        .db
        .call(move |c| Ok(crate::db::scalar::<Option<String>>(c, "SELECT profile_image FROM users WHERE id = ?", [&u.id])?.flatten()))
        .await
        .ok()
        .flatten();
    let parsed = img.as_deref().and_then(parse_data_url);
    let Some((mime, data)) = parsed else { return AppError::not_found("No profile picture").into_response() };
    // the URL carries the picture's version (?v=), so it may be kept until it changes
    let mut res = Response::new(Body::from(data));
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&mime) {
        h.insert(header::CONTENT_TYPE, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    with_cookie(res, s.set_cookie)
}

/// `data:image/png;base64,…` → (type, bytes); raster images only.
pub fn parse_data_url(s: &str) -> Option<(String, Vec<u8>)> {
    let rest = s.strip_prefix("data:")?;
    let (mime, b64) = rest.split_once(";base64,")?;
    if !matches!(mime, "image/png" | "image/jpeg" | "image/webp" | "image/gif") {
        return None;
    }
    let data = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    Some((mime.to_owned(), data))
}

pub async fn logout(ctx: Ctx, headers: HeaderMap) -> Response {
    // another site must not be able to sign people out
    if !session::same_origin(&headers) {
        return AppError::forbidden("Cross-site request refused.").into_response();
    }
    json_with_cookies(json!({ "success": true }), [session::clear_cookie(&ctx)])
}

/// The launcher: the apps this account can open, with what each one stores.
pub async fn apps(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let list = crate::apps::for_user(&state, &u.id).await?;
    let id = u.id.clone();
    let space = state.db.call(move |c| Ok(crate::apps::describe_space(c, &id)?)).await?;
    Ok(Json(json!({ "user": u.public(), "name": crate::NAME, "version": crate::VERSION, "apps": list, "space": space })))
}

/// Plain files of the pages: /hub/… (fonts cached for a month), else Trove's files at the site's root
/// (icons and fonts for a day). Anything else is the 404 page.
pub async fn static_or_404(
    State(state): State<AppState>,
    method: axum::http::Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    let path = uri.path();
    if (method == axum::http::Method::GET || method == axum::http::Method::HEAD)
        && !path.starts_with("/api/")
        && let Some((rel, dir)) = path
            .strip_prefix("/hub/")
            .map(|r| (r, state.cfg.web("hub")))
            .or_else(|| path.strip_prefix('/').map(|r| (r, state.cfg.web("apps/trove/public"))))
        && !rel.is_empty()
        && rel != "index.html"
        && let Some(file) = crate::statics::safe_join(&dir, rel)
    {
        let cache = if rel.ends_with(".woff2") && path.starts_with("/hub/") {
            "public, max-age=2592000"
        } else if [".png", ".ico", ".woff", ".woff2"].iter().any(|e| rel.ends_with(e)) {
            "public, max-age=86400"
        } else {
            "public, max-age=0"
        };
        if let Some(res) = crate::statics::send(&file, &headers, cache).await {
            return res;
        }
    }
    crate::http::not_found(State(state), method, uri).await
}
