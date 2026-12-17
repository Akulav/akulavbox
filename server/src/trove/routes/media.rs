//! Opening files: the viewer stream, thumbnails (made on the server, or uploaded by the browser for
//! formats the server can't decode), natural image sizes measured in the browser, and trash routes.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::auth::User;
use crate::db::{one, scalar};
use crate::error::{AppError, AppResult};
use crate::http::{JsonBody, Query};
use crate::state::AppState;
use crate::trove::library;
use crate::trove::serve::serve_file;
use crate::trove::storage::{FileRow, disk_path_of};
use crate::trove::{thumbs, trash};

fn file_of(c: &Connection, id: &str, user: &str) -> rusqlite::Result<Option<FileRow>> {
    Ok(one(c, "SELECT * FROM files WHERE id = ? AND owner_id = ?", [id, user])?.and_then(|v| FileRow::from_value(&v)))
}

/// The image a preview is made from: the file itself, or a video's or book's cover.
fn thumb_source(c: &Connection, id: &str, user: &str) -> rusqlite::Result<Option<FileRow>> {
    let Some(f) = file_of(c, id, user)? else { return Ok(None) };
    if library::category_of(&f.filename, &f.mime()) == "image" {
        return Ok(Some(f));
    }
    match scalar::<Option<String>>(c, "SELECT thumb_file_id FROM media_meta WHERE file_id = ?", [&f.id])?.flatten() {
        Some(cover) => file_of(c, &cover, user),
        None => Ok(None),
    }
}

fn wants_download(q: &Query) -> bool {
    matches!(q.get("download"), Some("1" | "true"))
}

pub async fn thumbs_status() -> Json<Value> {
    Json(json!({ "server": true }))
}

/// GET /api/files/:id/thumb?w=240|480|960, with &cached=1 to answer only from the cache (404 with the
/// source otherwise, so the browser knows which image to make it from).
pub async fn thumb(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    q: Query,
    headers: HeaderMap,
) -> AppResult<Response> {
    let f = state.db.call(move |c| Ok(thumb_source(c, &id, &u.id)?)).await?.ok_or_else(|| AppError::not_found("No preview"))?;
    let width = thumbs::pick_width(q.get("w"));
    if !disk_path_of(&state.cfg, &f).exists() {
        return Err(AppError::not_found("Missing on disk"));
    }
    let only_cached = q.get("cached") == Some("1");
    let hit = if only_cached { thumbs::cached(&state.cfg, &f, width).await } else { thumbs::get(&state, &f, width).await };
    let Some((buf, kind)) = hit else {
        if only_cached {
            let mut res = AppError::not_found("Not generated yet").with("source", json!(f.id)).with("width", json!(width)).into_response();
            res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            return Ok(res);
        }
        // a format the server can't decode (e.g. HEIC): the original, so plain <img> tags still work
        return serve_file(&state.cfg, &headers, &f, false).await;
    };
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "private, max-age=31536000, immutable"),
        ],
        buf,
    )
        .into_response())
}

/// PUT /api/files/:id/thumb?w=…&ow=…&oh=…: the browser uploads a thumbnail it made.
pub async fn put_thumb(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    q: Query,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let ctype = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !["image/webp", "image/jpeg", "image/png"].iter().any(|t| ctype.starts_with(t)) {
        return Err(AppError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, format!("Unsupported Media Type: {ctype}")));
    }
    let f = state
        .db
        .call(move |c| Ok(file_of(c, &id, &u.id)?))
        .await?
        .filter(|f| library::category_of(&f.filename, &f.mime()) == "image")
        .ok_or_else(|| AppError::not_found("Image not found"))?;
    if body.len() < 32 {
        return Err(AppError::bad("Empty thumbnail"));
    }
    let width = thumbs::pick_width(q.get("w"));
    let dim = |k: &str| q.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|n| *n > 0.0);
    let dims = dim("ow").zip(dim("oh"));
    thumbs::store(&state, &f, width, &body, dims).await?;
    Ok(Json(json!({ "success": true })))
}

/// Remember natural sizes measured in the browser: { items: [{ id, w, h }] }.
pub async fn dims(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let items: Vec<Value> = body.get("items").and_then(Value::as_array).map(|a| a.iter().take(500).cloned().collect()).unwrap_or_default();
    let n = state
        .db
        .tx(move |c| {
            let mut n = 0;
            for it in &items {
                let int = |k: &str| crate::js::int(it.get(k)).filter(|v| *v > 0);
                let id = crate::js::string(it.get("id"));
                if let (Some(w), Some(h)) = (int("w"), int("h"))
                    && scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ? AND owner_id = ?", [&id, &u.id])?.is_some()
                {
                    thumbs::save_dims(c, &id, &u.id, w as f64, h as f64)?;
                    n += 1;
                }
            }
            Ok(n)
        })
        .await?;
    Ok(Json(json!({ "success": true, "saved": n })))
}

pub async fn view(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    q: Query,
    headers: HeaderMap,
) -> AppResult<Response> {
    let f = state.db.call(move |c| Ok(file_of(c, &id, &u.id)?)).await?.ok_or_else(|| AppError::not_found("File not found"))?;
    if !disk_path_of(&state.cfg, &f).exists() {
        return Err(AppError::not_found("Missing on disk"));
    }
    serve_file(&state.cfg, &headers, &f, wants_download(&q)).await
}

/// A public share link: only plain (shared) files that aren't in the trash.
pub async fn shared(State(state): State<AppState>, Path(hash): Path<String>, q: Query, headers: HeaderMap) -> Response {
    let row = state.db.call(move |c| Ok(one(c, "SELECT * FROM files WHERE public_hash = ?", [&hash])?)).await.ok().flatten();
    let text = |s: &'static str| (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], s).into_response();
    let Some(row) = row.filter(|r| r["is_encrypted"].as_i64() == Some(0) && r["trashed_at"].is_null()) else {
        return text("File not found or is private.");
    };
    let Some(f) = FileRow::from_value(&row) else { return text("File not found or is private.") };
    if !disk_path_of(&state.cfg, &f).exists() {
        return text("Missing on disk");
    }
    serve_file(&state.cfg, &headers, &f, wants_download(&q)).await.into_response()
}

// --- the trash ---

/// Ids as strings (`[].concat(v).map(String)`).
fn list(v: Option<&Value>) -> Vec<String> {
    let items: Vec<&Value> = match v {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) if crate::js::truthy(Some(v)) => vec![v],
        _ => vec![],
    };
    items.into_iter().take(5000).map(|v| crate::js::string(Some(v))).collect()
}

pub async fn trash_list(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let days = state.cfg.trash_days;
    Ok(Json(state.db.call(move |c| Ok(trash::list(c, &u.id, days)?)).await?))
}

/// { files: [], folders: [] }
pub async fn trash_restore(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let (files, folders) = (list(body.get("files")), list(body.get("folders")));
    let n = state
        .db
        .tx(move |c| {
            let mut n = 0;
            for id in &folders {
                n += i32::from(trash::restore_folder(c, id, &u.id)?);
            }
            for id in &files {
                n += i32::from(trash::restore_file(c, id, &u.id)?);
            }
            Ok(n)
        })
        .await?;
    Ok(Json(json!({ "success": true, "restored": n })))
}

/// Delete for good: { files: [], folders: [] }.
pub async fn trash_delete(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let (files, folders) = (list(body.get("files")), list(body.get("folders")));
    let cfg = state.cfg.clone();
    let n = state
        .db
        .call(move |c| {
            let mut n = 0;
            for id in &folders {
                n += i32::from(trash::purge_trashed_folder(&cfg, c, id, &u.id)?);
            }
            for id in &files {
                n += i32::from(trash::purge_trashed_file(&cfg, c, id, &u.id)?);
            }
            Ok(n)
        })
        .await?;
    Ok(Json(json!({ "success": true, "deleted": n })))
}

pub async fn trash_empty(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let cfg = state.cfg.clone();
    let n = state.db.call(move |c| Ok(trash::empty(&cfg, c, &u.id)?)).await?;
    Ok(Json(json!({ "success": true, "deleted": n })))
}
