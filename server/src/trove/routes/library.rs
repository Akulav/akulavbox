//! The library sections (Videos, Books, Music, Photos, XXX) with each item's details (title,
//! participants, tags…), and video/book collections.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::auth::User;
use crate::db::{all, one, scalar};
use crate::error::{AppError, AppResult};
use crate::http::{JsonBody, Query};
use crate::state::AppState;
use crate::trove::collections::{self as col, KINDS};
use crate::trove::library::{self, META_COLS, category_of, ensure_system_folder, meta_of, shows_xxx, with_meta};

const XXX_OFF: &str = "The XXX section is turned off. Turn it on in Trove settings.";
const TEXT_FIELDS: &[(&str, usize)] = &[("title", 300), ("details", 10_000), ("date", 40), ("series", 300)];

fn section_key(section: &str) -> Option<&'static str> {
    Some(match section {
        "videos" => "videos",
        "books" => "books",
        "music" => "music",
        "photos" => "gallery",
        "xxx" => "xxx",
        _ => return None,
    })
}

/// Trimmed, single-spaced, de-duplicated (case aside), at most 60 of 80 characters; None if not a list.
fn clean_list(v: Option<&Value>) -> Option<Vec<String>> {
    let items = v?.as_array()?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in items {
        let s = if raw.is_null() { String::new() } else { crate::js::string(Some(raw)) };
        let s = crate::util::take_chars(&s.split_whitespace().collect::<Vec<_>>().join(" "), 80);
        if !s.is_empty() && seen.insert(s.to_lowercase()) {
            out.push(s);
        }
        if out.len() >= 60 {
            break;
        }
    }
    Some(out)
}

fn strings_of(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn current_meta(c: &Connection, file_id: &str, owner: &str) -> rusqlite::Result<Map<String, Value>> {
    if let Some(Value::Object(m)) = meta_of(c, file_id)? {
        return Ok(m);
    }
    let blank = json!({
        "file_id": file_id, "owner_id": owner, "title": null, "participants": [], "tags": [], "details": null, "date": null,
        "series": null, "rating": null, "duration": null, "thumb_file_id": null, "progress": null, "width": null, "height": null,
    });
    Ok(blank.as_object().cloned().unwrap_or_default())
}

fn save_meta(c: &Connection, m: &Map<String, Value>) -> rusqlite::Result<()> {
    let v = |k: &str| library::sql_value(m.get(k).unwrap_or(&Value::Null));
    let list = |k: &str| Value::Array(m.get(k).map(strings_of).unwrap_or_default()).to_string();
    c.execute(
        "INSERT INTO media_meta (file_id, owner_id, title, participants, tags, details, date, series, rating, duration, thumb_file_id, progress, width, height, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(file_id) DO UPDATE SET
           title = excluded.title, participants = excluded.participants, tags = excluded.tags, details = excluded.details,
           date = excluded.date, series = excluded.series, rating = excluded.rating, duration = excluded.duration,
           thumb_file_id = excluded.thumb_file_id, progress = excluded.progress, width = excluded.width, height = excluded.height, updated_at = excluded.updated_at",
        params![
            v("file_id"), v("owner_id"), v("title"), list("participants"), list("tags"), v("details"), v("date"), v("series"),
            v("rating"), v("duration"), v("thumb_file_id"), v("progress"), v("width"), v("height")
        ],
    )?;
    Ok(())
}

/// Apply a patch to a meta record: an error sentence, or None.
fn apply_patch(
    c: &Connection,
    m: &mut Map<String, Value>,
    body: &Map<String, Value>,
    user: &str,
) -> rusqlite::Result<Option<&'static str>> {
    for (f, max) in TEXT_FIELDS {
        if let Some(v) = body.get(*f) {
            let s = if v.is_null() { String::new() } else { crate::util::take_chars(crate::js::string(Some(v)).trim(), *max) };
            m.insert((*f).into(), if s.is_empty() { Value::Null } else { json!(s) });
        }
    }
    if let Some(p) = clean_list(body.get("participants")) {
        m.insert("participants".into(), json!(p));
    }
    if let Some(t) = clean_list(body.get("tags")) {
        m.insert("tags".into(), json!(t));
    }
    if let Some(r) = body.get("rating") {
        if r.is_null() {
            m.insert("rating".into(), Value::Null);
        } else {
            let r = crate::js::num(Some(r)).round();
            if !(0.0..=5.0).contains(&r) {
                return Ok(Some("Rating must be between 0 and 5"));
            }
            m.insert("rating".into(), if r == 0.0 { Value::Null } else { json!(r as i64) });
        }
    }
    if let Some(d) = body.get("duration") {
        let d = crate::js::num(Some(d));
        m.insert("duration".into(), if d.is_finite() && d > 0.0 { json!(d) } else { Value::Null });
    }
    // the natural size of a video (the browser reads it while playing or making a cover)
    for k in ["width", "height"] {
        if let Some(v) = body.get(k) {
            let n = crate::js::num(Some(v)).round();
            m.insert(k.into(), if (1.0..=20_000.0).contains(&n) { json!(n as i64) } else { Value::Null });
        }
    }
    if let Some(p) = body.get("progress") {
        m.insert(
            "progress".into(),
            if p.is_null() { Value::Null } else { json!(crate::util::take_chars(&crate::js::string(Some(p)), 4000)) },
        );
    }
    if let Some(t) = body.get("thumb_file_id") {
        if t.is_null() {
            m.insert("thumb_file_id".into(), Value::Null);
        } else {
            let Some(id) = t.as_str() else { return Ok(Some("Cover must be one of your images")) };
            let img = one(c, "SELECT filename, mime_type FROM files WHERE id = ? AND owner_id = ?", [id, user])?;
            let is_image =
                img.is_some_and(|i| category_of(i["filename"].as_str().unwrap_or(""), i["mime_type"].as_str().unwrap_or("")) == "image");
            if !is_image {
                return Ok(Some("Cover must be one of your images"));
            }
            m.insert("thumb_file_id".into(), json!(id));
        }
    }
    Ok(None)
}

/// The folder id of a locked folder (created on first use).
pub async fn folder(State(state): State<AppState>, User(u): User, Path(key): Path<String>) -> AppResult<Json<Value>> {
    let def = library::system(&key).ok_or_else(|| AppError::not_found("Unknown folder"))?;
    let id = state
        .db
        .call(move |c| {
            if def.opt_in && !shows_xxx(c, &u.id) {
                return Err(AppError::forbidden(XXX_OFF));
            }
            ensure_system_folder(c, &u.id, def.key)
        })
        .await?;
    Ok(Json(json!({ "id": id })))
}

/// Every item of a section, with its details.
pub async fn section(State(state): State<AppState>, User(u): User, Path(section): Path<String>) -> AppResult<Json<Value>> {
    let key = section_key(&section).ok_or_else(|| AppError::not_found("Unknown section"))?;
    let out = state
        .db
        .call(move |c| {
            if library::system(key).is_some_and(|d| d.opt_in) && !shows_xxx(c, &u.id) {
                return Err(AppError::forbidden(XXX_OFF));
            }
            let folder = ensure_system_folder(c, &u.id, key)?;
            let items: Vec<Value> = all(
                c,
                &format!(
                    "SELECT f.id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.public_hash, f.created_at, {META_COLS}
                     FROM files f LEFT JOIN media_meta m ON m.file_id = f.id
                     WHERE f.folder_id = ? AND f.owner_id = ? AND f.trashed_at IS NULL"
                ),
                [&folder, &u.id],
            )?
            .into_iter()
            .map(with_meta)
            .collect();
            Ok(json!({ "folderId": folder, "items": items }))
        })
        .await?;
    Ok(Json(out))
}

pub async fn patch_meta(State(state): State<AppState>, User(u): User, Path(file): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let patch = body.obj().clone();
    let out = state
        .db
        .call(move |c| {
            if scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ? AND owner_id = ?", [&file, &u.id])?.is_none() {
                return Err(AppError::not_found("File not found"));
            }
            let mut m = current_meta(c, &file, &u.id)?;
            if let Some(e) = apply_patch(c, &mut m, &patch, &u.id)? {
                return Err(AppError::bad(e));
            }
            save_meta(c, &m)?;
            Ok(meta_of(c, &file)?.unwrap_or(Value::Null))
        })
        .await?;
    Ok(Json(out))
}

/// The page of an item's creator on the site it came from, looked up when it isn't known yet.
pub async fn creator(State(state): State<AppState>, User(u): User, Path(file): Path<String>) -> AppResult<Json<Value>> {
    let url = crate::trove::downloader::creator_link(&state, &u.id, &file).await?;
    Ok(Json(json!({ "creator_url": url })))
}

/// Bulk edit: add or remove participants and tags, or set shared fields, on many files at once.
pub async fn bulk_meta(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let ids: Vec<String> = body
        .get("file_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).take(2000).map(str::to_owned).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(AppError::bad("No files selected"));
    }
    let add_p = clean_list(body.get("add_participants")).unwrap_or_default();
    let rem_p: Vec<String> = clean_list(body.get("remove_participants")).unwrap_or_default().iter().map(|s| s.to_lowercase()).collect();
    let add_t = clean_list(body.get("add_tags")).unwrap_or_default();
    let rem_t: Vec<String> = clean_list(body.get("remove_tags")).unwrap_or_default().iter().map(|s| s.to_lowercase()).collect();
    let set = body.get("set").and_then(Value::as_object).cloned().unwrap_or_default();
    let merged = |list: &Value, remove: &[String], add: &[String]| -> Value {
        let mut all: Vec<Value> =
            strings_of(list).into_iter().filter(|x| !remove.contains(&crate::js::string(Some(x)).to_lowercase())).collect();
        all.extend(add.iter().map(|s| json!(s)));
        json!(clean_list(Some(&Value::Array(all))).unwrap_or_default())
    };
    let updated = state
        .db
        .tx(move |c| {
            // the shared fields are checked once, before anything changes
            if let Some(e) = apply_patch(c, &mut current_meta(c, "", &u.id)?, &set, &u.id)? {
                return Err(AppError::bad(e));
            }
            let mut n = 0;
            for id in &ids {
                if scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ? AND owner_id = ?", [id, &u.id])?.is_none() {
                    continue;
                }
                let mut m = current_meta(c, id, &u.id)?;
                apply_patch(c, &mut m, &set, &u.id)?;
                let p = merged(m.get("participants").unwrap_or(&Value::Null), &rem_p, &add_p);
                let t = merged(m.get("tags").unwrap_or(&Value::Null), &rem_t, &add_t);
                m.insert("participants".into(), p);
                m.insert("tags".into(), t);
                save_meta(c, &m)?;
                n += 1;
            }
            Ok(n)
        })
        .await?;
    Ok(Json(json!({ "success": true, "updated": updated })))
}

// --- video and book collections ---

fn owned_collection(c: &Connection, id: &str, user: &str) -> AppResult<()> {
    if scalar::<i64>(c, "SELECT 1 FROM media_collections WHERE id = ? AND owner_id = ?", [id, user])?.is_some() {
        Ok(())
    } else {
        Err(AppError::not_found("Collection not found"))
    }
}

fn ids(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).take(5000).map(str::to_owned).collect()).unwrap_or_default()
}

fn col_title(v: Option<&Value>) -> String {
    let s = if v.is_none_or(Value::is_null) { String::new() } else { crate::js::string(v) };
    crate::util::take_chars(s.trim(), col::TITLE_MAX)
}

/// Collections of one kind, with counts, total length and a cover to show.
pub async fn collections(State(state): State<AppState>, User(u): User, q: Query) -> AppResult<Json<Value>> {
    let kind = q.get("kind").unwrap_or("videos").to_owned();
    if !KINDS.contains(&kind.as_str()) {
        return Err(AppError::bad("Unknown kind"));
    }
    let rows = state
        .db
        .call(move |c| {
            Ok(all(
                c,
                "SELECT c.*,
                   (SELECT COUNT(*) FROM media_collection_items i JOIN files f ON f.id = i.file_id WHERE i.collection_id = c.id AND f.trashed_at IS NULL) AS item_count,
                   (SELECT COALESCE(SUM(m.duration), 0) FROM media_collection_items i JOIN files f ON f.id = i.file_id LEFT JOIN media_meta m ON m.file_id = f.id
                     WHERE i.collection_id = c.id AND f.trashed_at IS NULL) AS total_duration,
                   COALESCE(c.cover_file_id, (SELECT i.file_id FROM media_collection_items i JOIN files f ON f.id = i.file_id
                     WHERE i.collection_id = c.id AND f.trashed_at IS NULL ORDER BY i.position LIMIT 1)) AS display_cover_id
                 FROM media_collections c WHERE c.owner_id = ? AND c.kind = ? ORDER BY c.is_favorite DESC, c.title COLLATE NOCASE",
                [&u.id, &kind],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn create_collection(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let kind = body.get("kind").filter(|v| crate::js::truthy(Some(v))).map_or_else(|| "videos".to_owned(), |v| crate::js::string(Some(v)));
    let title = col_title(body.get("title"));
    if !KINDS.contains(&kind.as_str()) {
        return Err(AppError::bad("Unknown kind"));
    }
    if title.is_empty() {
        return Err(AppError::bad("Title is required"));
    }
    let files = ids(body.get("file_ids"));
    let (id, added) = state
        .db
        .tx(move |c| {
            let id = col::create_collection(c, &u.id, &kind, &title)?;
            let added = col::add_to_collection(c, &id, &u.id, &files)?;
            Ok((id, added))
        })
        .await?;
    Ok(Json(json!({ "success": true, "id": id, "added": added })))
}

/// { title?, notes?, cover_file_id? }
pub async fn update_collection(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let b = body.obj().clone();
    state
        .db
        .tx(move |c| {
            owned_collection(c, &id, &u.id)?;
            if b.contains_key("title") {
                let title = col_title(b.get("title"));
                if title.is_empty() {
                    return Err(AppError::bad("Title is required"));
                }
                c.execute("UPDATE media_collections SET title = ? WHERE id = ?", [&title, &id])?;
            }
            if let Some(n) = b.get("notes") {
                let notes = if n.is_null() { String::new() } else { crate::util::take_chars(&crate::js::string(Some(n)), 10_000) };
                c.execute("UPDATE media_collections SET notes = ? WHERE id = ?", [&notes, &id])?;
            }
            if let Some(cv) = b.get("cover_file_id") {
                let fid = cv.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
                if let Some(f) = &fid
                    && scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [f, &u.id])?.is_none()
                {
                    return Err(AppError::not_found("File not found"));
                }
                c.execute("UPDATE media_collections SET cover_file_id = ? WHERE id = ?", params![fid, id])?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn favorite_collection(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let n = state
        .db
        .call(move |c| {
            Ok(c.execute(
                "UPDATE media_collections SET is_favorite = CASE WHEN is_favorite = 1 THEN 0 ELSE 1 END WHERE id = ? AND owner_id = ?",
                [&id, &u.id],
            )?)
        })
        .await?;
    if n == 0 {
        return Err(AppError::not_found("Collection not found"));
    }
    Ok(Json(json!({ "success": true })))
}

/// Deleting a collection keeps the videos themselves.
pub async fn delete_collection(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .db
        .tx(move |c| {
            owned_collection(c, &id, &u.id)?;
            c.execute("DELETE FROM media_collection_items WHERE collection_id = ?", [&id])?;
            c.execute("DELETE FROM media_collections WHERE id = ?", [&id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn collection_items(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            owned_collection(c, &id, &u.id)?;
            Ok(all(
                c,
                &format!(
                    "SELECT f.id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.public_hash, f.created_at, {META_COLS}
                     FROM media_collection_items i JOIN files f ON f.id = i.file_id LEFT JOIN media_meta m ON m.file_id = f.id
                     WHERE i.collection_id = ? AND f.owner_id = ? AND f.trashed_at IS NULL
                     ORDER BY i.position IS NULL, i.position, i.added_at"
                ),
                [&id, &u.id],
            )?
            .into_iter()
            .map(with_meta)
            .collect::<Vec<_>>())
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn add_items(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let files = ids(body.get("file_ids"));
    let added = state
        .db
        .tx(move |c| {
            owned_collection(c, &id, &u.id)?;
            Ok(col::add_to_collection(c, &id, &u.id, &files)?)
        })
        .await?;
    Ok(Json(json!({ "success": true, "added": added })))
}

pub async fn remove_items(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let files = ids(body.get("file_ids"));
    state
        .db
        .tx(move |c| {
            owned_collection(c, &id, &u.id)?;
            let mut del = c.prepare_cached("DELETE FROM media_collection_items WHERE collection_id = ? AND file_id = ?")?;
            for f in &files {
                del.execute([&id, f])?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

/// A new order: { file_ids: [...] }.
pub async fn order_items(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let files = ids(body.get("file_ids"));
    state
        .db
        .tx(move |c| {
            owned_collection(c, &id, &u.id)?;
            let mut set = c.prepare_cached("UPDATE media_collection_items SET position = ? WHERE collection_id = ? AND file_id = ?")?;
            for (i, f) in files.iter().enumerate() {
                set.execute(params![i64::try_from(i).unwrap_or(0), id, f])?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}
