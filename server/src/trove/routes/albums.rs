//! Photo collections and their albums (Photos → Collections), and zip downloads of folders,
//! selections, albums and collections.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use axum::response::Response;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::auth::{User, user_from_form};
use crate::db::{all, one, scalar};
use crate::error::{AppError, AppResult};
use crate::http::JsonBody;
use crate::state::AppState;
use crate::trove::storage::FileRow;
use crate::trove::{mime, zip};

const TITLE_MAX: usize = 200;
const NOTES_MAX: usize = 10_000;
const IMG_COLS: &str = "f.id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.public_hash, f.created_at, m.width, m.height";

fn clean_title(body: &JsonBody) -> String {
    crate::util::take_chars(crate::js::string(body.get("title")).trim(), TITLE_MAX)
}

fn owns(c: &Connection, table: &str, id: &str, user: &str) -> rusqlite::Result<bool> {
    Ok(scalar::<i64>(c, &format!("SELECT 1 FROM {table} WHERE id = ? AND owner_id = ?"), [id, user])?.is_some())
}

fn owns_image(c: &Connection, id: &str, user: &str) -> rusqlite::Result<bool> {
    Ok(scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, user])?.is_some())
}

fn rows(v: Vec<Value>) -> Vec<FileRow> {
    v.iter().filter_map(FileRow::from_value).collect()
}

fn named(files: Vec<FileRow>) -> Vec<(FileRow, String)> {
    files
        .into_iter()
        .map(|f| {
            let n = f.filename.clone();
            (f, n)
        })
        .collect()
}

// --- zip downloads ---

/// Every file under a folder, with its path inside the zip.
fn folder_entries(
    c: &Connection,
    user: &str,
    root: &str,
    prefix: &str,
    out: &mut Vec<(FileRow, String)>,
    seen: &mut HashSet<String>,
) -> rusqlite::Result<()> {
    if !seen.insert(root.to_owned()) {
        return Ok(());
    }
    for f in rows(all(c, "SELECT * FROM files WHERE folder_id = ? AND owner_id = ? AND trashed_at IS NULL", [root, user])?) {
        let n = format!("{prefix}{}", f.filename);
        out.push((f, n));
    }
    for sub in all(c, "SELECT id, name FROM folders WHERE parent_id = ? AND owner_id = ? AND trashed_at IS NULL", [root, user])? {
        let (id, name) = (crate::js::string(sub.get("id")), crate::js::string(sub.get("name")));
        folder_entries(c, user, &id, &format!("{prefix}{name}/"), out, seen)?;
    }
    Ok(())
}

fn live_folder(c: &Connection, id: &str, user: &str) -> rusqlite::Result<Option<String>> {
    scalar(c, "SELECT name FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, user])
}

/// Download a whole folder (recursively) as a zip.
pub async fn folder_zip(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Response> {
    let (name, entries) = state
        .db
        .call(move |c| {
            let Some(name) = live_folder(c, &id, &u.id)? else { return Err(AppError::not_found("Folder not found")) };
            let mut out = Vec::new();
            folder_entries(c, &u.id, &id, "", &mut out, &mut HashSet::new())?;
            Ok((name, out))
        })
        .await?;
    Ok(zip::send(&state.cfg, &name, entries))
}

/// A selection (files and folders) as one zip. A form POST, so the browser streams it straight to
/// disk: fields token, files, folders (comma separated), name.
pub async fn selection_zip(State(state): State<AppState>, auth: crate::auth::TokenAuth, body: JsonBody) -> AppResult<Response> {
    let token = body.get("token").and_then(Value::as_str);
    let user = user_from_form(&state, &auth, token).await?;
    let ids = |k: &str| -> Vec<String> {
        crate::js::string(body.get(k)).split(',').map(str::trim).filter(|s| !s.is_empty()).take(10_000).map(str::to_owned).collect()
    };
    let (files, folders) = (ids("files"), ids("folders"));
    let uid = user.id.clone();
    let entries = state
        .db
        .call(move |c| {
            let mut out = Vec::new();
            for id in &files {
                if let Some(f) = one(c, "SELECT * FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, &uid])?
                    .and_then(|v| FileRow::from_value(&v))
                {
                    let n = f.filename.clone();
                    out.push((f, n));
                }
            }
            for id in &folders {
                if let Some(name) = live_folder(c, id, &uid)? {
                    folder_entries(c, &uid, id, &format!("{name}/"), &mut out, &mut HashSet::new())?;
                }
            }
            Ok(out)
        })
        .await?;
    if entries.is_empty() {
        return Err(AppError::not_found("Nothing to download"));
    }
    let name = Some(mime::clean_name(&body.str("name"))).filter(|n| !n.is_empty()).unwrap_or_else(|| "AkulavBox download".into());
    Ok(zip::send(&state.cfg, &name, entries))
}

pub async fn collection_zip(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Response> {
    let (title, files) = state
        .db
        .call(move |c| {
            let Some(title) = scalar::<String>(c, "SELECT title FROM collections WHERE id = ? AND owner_id = ?", [&id, &u.id])? else {
                return Err(AppError::not_found("Collection not found"));
            };
            let files = rows(all(
                c,
                "SELECT DISTINCT f.* FROM files f JOIN album_images ai ON f.id = ai.file_id JOIN albums a ON ai.album_id = a.id
                 WHERE a.collection_id = ? AND a.owner_id = ? AND f.trashed_at IS NULL",
                [&id, &u.id],
            )?);
            Ok((title, files))
        })
        .await?;
    Ok(zip::send(&state.cfg, &title, named(files)))
}

pub async fn album_zip(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Response> {
    let (title, files) = state
        .db
        .call(move |c| {
            let Some(title) = scalar::<String>(c, "SELECT title FROM albums WHERE id = ? AND owner_id = ?", [&id, &u.id])? else {
                return Err(AppError::not_found("Album not found"));
            };
            let files = rows(all(
                c,
                "SELECT f.* FROM files f JOIN album_images ai ON f.id = ai.file_id
                 WHERE ai.album_id = ? AND f.owner_id = ? AND f.trashed_at IS NULL ORDER BY ai.rowid",
                [&id, &u.id],
            )?);
            Ok((title, files))
        })
        .await?;
    Ok(zip::send(&state.cfg, &title, named(files)))
}

// --- titles, notes, favourites (collections and albums alike) ---

#[derive(Clone, Copy)]
pub enum Table {
    Collections,
    Albums,
}

impl Table {
    fn name(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Albums => "albums",
        }
    }
}

pub async fn rename(state: AppState, user: String, table: Table, id: String, body: JsonBody) -> AppResult<Json<Value>> {
    let title = clean_title(&body);
    if title.is_empty() {
        return Err(AppError::bad("Title is required"));
    }
    let n = state
        .db
        .call(
            move |c| Ok(c.execute(&format!("UPDATE {} SET title = ? WHERE id = ? AND owner_id = ?", table.name()), [&title, &id, &user])?),
        )
        .await?;
    if n == 0 {
        return Err(AppError::not_found("Not found"));
    }
    Ok(Json(json!({ "success": true })))
}

pub async fn notes(state: AppState, user: String, table: Table, id: String, body: JsonBody) -> AppResult<Json<Value>> {
    let text = crate::util::take_chars(&crate::js::string(body.get("notes").filter(|v| !v.is_null())), NOTES_MAX);
    let n = state
        .db
        .call(move |c| Ok(c.execute(&format!("UPDATE {} SET notes = ? WHERE id = ? AND owner_id = ?", table.name()), [&text, &id, &user])?))
        .await?;
    if n == 0 {
        return Err(AppError::not_found("Not found"));
    }
    Ok(Json(json!({ "success": true })))
}

pub async fn favorite(state: AppState, user: String, table: Table, id: String) -> AppResult<Json<Value>> {
    state
        .db
        .call(move |c| {
            c.execute(
                &format!(
                    "UPDATE {} SET is_favorite = CASE WHEN is_favorite = 1 THEN 0 ELSE 1 END WHERE id = ? AND owner_id = ?",
                    table.name()
                ),
                [&id, &user],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

// --- collections ---

pub async fn collection_images(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            Ok(all(
                c,
                &format!(
                    "SELECT {IMG_COLS}, MIN(ai.rowid) AS ord FROM files f LEFT JOIN media_meta m ON m.file_id = f.id
                     JOIN album_images ai ON f.id = ai.file_id JOIN albums a ON ai.album_id = a.id
                     WHERE a.collection_id = ? AND a.owner_id = ? AND f.trashed_at IS NULL GROUP BY f.id ORDER BY ord"
                ),
                [&id, &u.id],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn collections(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            Ok(all(
                c,
                "SELECT c.*,
                   (SELECT COUNT(DISTINCT ai.file_id) FROM album_images ai JOIN albums a ON a.id = ai.album_id JOIN files f ON f.id = ai.file_id
                     WHERE a.collection_id = c.id AND f.trashed_at IS NULL) AS image_count,
                   (SELECT COUNT(*) FROM albums a WHERE a.collection_id = c.id) AS album_count,
                   COALESCE(c.cover_file_id, (SELECT ai.file_id FROM albums a JOIN album_images ai ON a.id = ai.album_id JOIN files f ON f.id = ai.file_id
                     WHERE a.collection_id = c.id AND f.trashed_at IS NULL LIMIT 1)) AS display_cover_id
                 FROM collections c WHERE c.owner_id = ?",
                [&u.id],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn create_collection(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let title = clean_title(&body);
    if title.is_empty() {
        return Err(AppError::bad("Title is required"));
    }
    let id = crate::util::uuid();
    let i = id.clone();
    state.db.call(move |c| Ok(c.execute("INSERT INTO collections (id, owner_id, title) VALUES (?, ?, ?)", [&i, &u.id, &title])?)).await?;
    Ok(Json(json!({ "success": true, "id": id })))
}

pub async fn delete_collection(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .db
        .tx(move |c| {
            if !owns(c, "collections", &id, &u.id)? {
                return Err(AppError::not_found("Collection not found"));
            }
            c.execute("DELETE FROM album_images WHERE album_id IN (SELECT id FROM albums WHERE collection_id = ?)", [&id])?;
            c.execute("DELETE FROM albums WHERE collection_id = ?", [&id])?;
            c.execute("DELETE FROM collections WHERE id = ?", [&id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn collection_cover(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let file = body.get("file_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    state
        .db
        .call(move |c| {
            if !owns(c, "collections", &id, &u.id)? {
                return Err(AppError::not_found("Collection not found"));
            }
            if let Some(f) = &file
                && !owns_image(c, f, &u.id)?
            {
                return Err(AppError::not_found("Image not found"));
            }
            c.execute("UPDATE collections SET cover_file_id = ? WHERE id = ? AND owner_id = ?", params![file, id, u.id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

// --- albums ---

pub async fn albums(State(state): State<AppState>, User(u): User, Path(col): Path<String>) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            Ok(all(
                c,
                "SELECT a.*,
                   (SELECT COUNT(*) FROM album_images ai JOIN files f ON f.id = ai.file_id WHERE ai.album_id = a.id AND f.trashed_at IS NULL) AS image_count,
                   COALESCE(a.cover_file_id, (SELECT ai.file_id FROM album_images ai JOIN files f ON f.id = ai.file_id
                     WHERE ai.album_id = a.id AND f.trashed_at IS NULL ORDER BY ai.rowid LIMIT 1)) AS display_cover_id
                 FROM albums a WHERE a.collection_id = ? AND a.owner_id = ?",
                [&col, &u.id],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn create_album(State(state): State<AppState>, User(u): User, Path(col): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let title = clean_title(&body);
    let id = crate::util::uuid();
    let i = id.clone();
    state
        .db
        .call(move |c| {
            if !owns(c, "collections", &col, &u.id)? {
                return Err(AppError::not_found("Collection not found"));
            }
            if title.is_empty() {
                return Err(AppError::bad("Title is required"));
            }
            c.execute("INSERT INTO albums (id, owner_id, collection_id, title) VALUES (?, ?, ?, ?)", [&i, &u.id, &col, &title])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true, "id": id })))
}

pub async fn delete_album(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .db
        .tx(move |c| {
            if !owns(c, "albums", &id, &u.id)? {
                return Err(AppError::not_found("Album not found"));
            }
            c.execute("DELETE FROM album_images WHERE album_id = ?", [&id])?;
            c.execute("DELETE FROM albums WHERE id = ?", [&id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn album_images(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            Ok(all(
                c,
                &format!(
                    "SELECT {IMG_COLS} FROM files f LEFT JOIN media_meta m ON m.file_id = f.id JOIN album_images ai ON f.id = ai.file_id
                     WHERE ai.album_id = ? AND f.owner_id = ? AND f.trashed_at IS NULL ORDER BY ai.rowid"
                ),
                [&id, &u.id],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

fn add_images(c: &Connection, album: &str, user: &str, ids: &[String]) -> rusqlite::Result<i64> {
    let mut ins = c.prepare_cached("INSERT OR IGNORE INTO album_images (album_id, file_id, added_at) VALUES (?, ?, datetime('now'))")?;
    let mut n = 0;
    for id in ids.iter().take(5000) {
        if owns_image(c, id, user)? && ins.execute([album, id])? > 0 {
            n += 1;
        }
    }
    Ok(n)
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

pub async fn add_image(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let file = crate::js::string(body.get("file_id").filter(|v| v.is_string()));
    state
        .db
        .tx(move |c| {
            if !owns(c, "albums", &id, &u.id)? {
                return Err(AppError::not_found("Album not found"));
            }
            if file.is_empty() || !owns_image(c, &file, &u.id)? {
                return Err(AppError::not_found("File not found"));
            }
            add_images(c, &id, &u.id, &[file])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

/// Many at once: { file_ids: [...] }.
pub async fn add_images_bulk(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let ids = strings(body.get("file_ids"));
    let n = state
        .db
        .tx(move |c| {
            if !owns(c, "albums", &id, &u.id)? {
                return Err(AppError::not_found("Album not found"));
            }
            Ok(add_images(c, &id, &u.id, &ids)?)
        })
        .await?;
    Ok(Json(json!({ "success": true, "added": n })))
}

pub async fn remove_images(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let ids = strings(body.get("file_ids"));
    state
        .db
        .tx(move |c| {
            if !owns(c, "albums", &id, &u.id)? {
                return Err(AppError::not_found("Album not found"));
            }
            let mut del = c.prepare_cached("DELETE FROM album_images WHERE album_id = ? AND file_id = ?")?;
            for f in ids.iter().take(5000) {
                del.execute([&id, f])?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn remove_image(
    State(state): State<AppState>,
    User(u): User,
    Path((id, file)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    state
        .db
        .call(move |c| {
            if !owns(c, "albums", &id, &u.id)? {
                return Err(AppError::not_found("Album not found"));
            }
            c.execute("DELETE FROM album_images WHERE album_id = ? AND file_id = ?", [&id, &file])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn album_cover(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let file = crate::js::string(body.get("file_id").filter(|v| v.is_string()));
    state
        .db
        .call(move |c| {
            if !owns(c, "albums", &id, &u.id)? {
                return Err(AppError::not_found("Album not found"));
            }
            if file.is_empty() || !owns_image(c, &file, &u.id)? {
                return Err(AppError::not_found("Image not found"));
            }
            c.execute("UPDATE albums SET cover_file_id = ? WHERE id = ? AND owner_id = ?", [&file, &id, &u.id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}
