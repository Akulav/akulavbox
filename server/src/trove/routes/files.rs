//! Folders, uploads, moving, renaming, trashing and sharing files, and editing text files in place.
//! Opening files and thumbnails are in media.rs, zips and public links in zip.rs.

use std::collections::{HashMap, HashSet};
use std::io::SeekFrom;

use std::sync::LazyLock;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use axum::extract::multipart::Field;
use axum::extract::{Multipart, Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use ctr::cipher::StreamCipher;
use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::activity;
use crate::auth::User;
use crate::changes::Quiet;
use crate::db::trove::usage;
use crate::db::{all, one, scalar};
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody, Query};
use crate::state::AppState;
use crate::trove::library::{self, hidden_sql, system_key_of};
use crate::trove::storage::{FileRow, disk_path_of, own_file, purge_file, user_dir_of};
use crate::trove::{crypto, downloader, mime, thumbs, trash};

static UPLOAD_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9-]{8,64}$").expect("valid regex"));
/// Largest text file the editor saves.
const EDITABLE_MAX: usize = 5 * 1024 * 1024;

pub fn owns_folder(c: &Connection, folder_id: &str, user_id: &str) -> rusqlite::Result<bool> {
    Ok(scalar::<i64>(c, "SELECT 1 FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [folder_id, user_id])?.is_some())
}

/// True if `candidate` is `folder` itself or one of its descendants (guarded against cycles).
fn is_self_or_descendant(c: &Connection, folder: &str, candidate: &str) -> rusqlite::Result<bool> {
    let mut stmt = c.prepare_cached("SELECT parent_id FROM folders WHERE id = ?")?;
    let mut scan = Some(candidate.to_owned());
    let mut seen = HashSet::new();
    while let Some(id) = scan {
        if id == folder {
            return Ok(true);
        }
        if !seen.insert(id.clone()) {
            break;
        }
        scan = stmt.query_row([&id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten();
    }
    Ok(false)
}

fn create_folder(c: &Connection, user_id: &str, name: &str, parent: Option<&str>) -> rusqlite::Result<String> {
    let id = crate::util::uuid();
    c.execute("INSERT INTO folders (id, owner_id, parent_id, name) VALUES (?, ?, ?, ?)", params![id, user_id, parent, name])?;
    Ok(id)
}

/// A folder id from a body: a non-empty string, or none (the top level).
fn folder_param(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

const LOCKED_PARENT: &str = "Locked library folders can’t contain sub-folders.";

pub async fn create(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let name = mime::clean_name(&body.str("name"));
    let parent = folder_param(body.get("parent_id"));
    if name.is_empty() {
        return Err(AppError::bad("Folder name is required"));
    }
    let id = state
        .db
        .call(move |c| {
            if let Some(p) = &parent {
                if !owns_folder(c, p, &u.id)? {
                    return Err(AppError::not_found("Parent folder not found"));
                }
                if system_key_of(c, Some(p))?.is_some() {
                    return Err(AppError::bad(LOCKED_PARENT));
                }
            }
            Ok(create_folder(c, &u.id, &name, parent.as_deref())?)
        })
        .await?;
    Ok(Json(json!({ "success": true, "id": id })))
}

/// Find or create a nested path ("Trip/Day 1") under a parent: used by folder uploads.
pub async fn make_path(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let parent = folder_param(body.get("parent_id"));
    let parts: Vec<String> = body.str("path").split('/').map(mime::clean_name).filter(|s| !s.is_empty()).take(32).collect();
    let id = state
        .db
        .tx(move |c| {
            if let Some(p) = &parent {
                if !owns_folder(c, p, &u.id)? {
                    return Err(AppError::not_found("Parent folder not found"));
                }
                if system_key_of(c, Some(p))?.is_some() && !parts.is_empty() {
                    return Err(AppError::bad(LOCKED_PARENT));
                }
            }
            let mut find = c.prepare_cached(
                "SELECT id FROM folders WHERE owner_id = ? AND parent_id IS ? AND name = ? AND trashed_at IS NULL AND system_key IS NULL LIMIT 1",
            )?;
            let mut cur = parent;
            for name in &parts {
                let hit: Option<String> = find.query_row(params![u.id, cur, name], |r| r.get(0)).optional()?;
                cur = Some(match hit {
                    Some(h) => h,
                    None => create_folder(c, &u.id, name, cur.as_deref())?,
                });
            }
            Ok(cur)
        })
        .await?;
    Ok(Json(json!({ "id": id })))
}

pub async fn all_folders(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            let sql = format!(
                "SELECT id, name, parent_id, system_key FROM folders WHERE owner_id = ? AND trashed_at IS NULL
                 AND (system_key IS NULL OR system_key NOT IN {}) ORDER BY name COLLATE NOCASE",
                hidden_sql(c, &u.id)
            );
            Ok(all(c, &sql, [&u.id])?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn rename_folder(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let name = mime::clean_name(&body.str("name"));
    if name.is_empty() {
        return Err(AppError::bad("Folder name is required"));
    }
    state
        .db
        .call(move |c| {
            let row = one(c, "SELECT name, system_key FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [&id, &u.id])?;
            let Some(row) = row else { return Err(AppError::not_found("Folder not found")) };
            if !row["system_key"].is_null() {
                return Err(AppError::bad("Locked library folders can’t be renamed."));
            }
            c.execute("UPDATE folders SET name = ? WHERE id = ? AND owner_id = ?", [&name, &id, &u.id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

/// Shared by single and bulk moves: an error sentence, or None.
fn move_folder(c: &Connection, user_id: &str, id: &str, target: Option<&str>) -> rusqlite::Result<Option<String>> {
    if !owns_folder(c, id, user_id)? {
        return Ok(Some("Folder not found".into()));
    }
    if system_key_of(c, Some(id))?.is_some() {
        return Ok(Some("Locked library folders can’t be moved.".into()));
    }
    if let Some(t) = target {
        if !owns_folder(c, t, user_id)? {
            return Ok(Some("Destination not found".into()));
        }
        if system_key_of(c, Some(t))?.is_some() {
            return Ok(Some(LOCKED_PARENT.into()));
        }
        // moving a folder into itself or one of its own sub-folders would make a cycle
        if is_self_or_descendant(c, id, t)? {
            return Ok(Some("Cannot move a folder into itself or one of its sub-folders".into()));
        }
    }
    c.execute("UPDATE folders SET parent_id = ? WHERE id = ? AND owner_id = ?", params![target, id, user_id])?;
    Ok(None)
}

/// Returns (error, moved into Videos or XXX).
fn move_file(c: &Connection, user_id: &str, id: &str, folder: Option<&str>) -> rusqlite::Result<(Option<String>, bool)> {
    if let Some(f) = folder
        && !owns_folder(c, f, user_id)?
    {
        return Ok((Some("Destination not found".into()), false));
    }
    let file = one(c, "SELECT filename, mime_type FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, user_id])?;
    let Some(file) = file else { return Ok((Some("File not found".into()), false)) };
    // files can be moved into a library folder (that adds them to Photos/Music/Videos/Books) if the type fits
    let key = system_key_of(c, folder)?;
    if let Some(k) = &key
        && !library::accepts(k, file["filename"].as_str().unwrap_or(""), file["mime_type"].as_str().unwrap_or(""))
    {
        return Ok((Some(library::reject_message(k)), false));
    }
    c.execute("UPDATE files SET folder_id = ? WHERE id = ? AND owner_id = ?", params![folder, id, user_id])?;
    Ok((None, matches!(key.as_deref(), Some("videos" | "xxx"))))
}

fn status_for(message: String) -> AppError {
    if message.to_lowercase().contains("not found") { AppError::not_found(message) } else { AppError::bad(message) }
}

pub async fn move_folder_route(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let target = folder_param(body.get("folder_id"));
    let err = state.db.call(move |c| Ok(move_folder(c, &u.id, &id, target.as_deref())?)).await?;
    match err {
        Some(e) => Err(status_for(e)),
        None => Ok(Json(json!({ "success": true }))),
    }
}

/// Deleting a folder moves it (and everything in it) to the trash.
pub async fn delete_folder(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .db
        .tx(move |c| {
            let row = one(c, "SELECT system_key FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [&id, &u.id])?;
            let Some(row) = row else { return Err(AppError::not_found("Folder not found")) };
            if !row["system_key"].is_null() {
                return Err(AppError::bad("Locked library folders can’t be deleted."));
            }
            trash::trash_folder(c, &id, &u.id)?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true, "trashed": true })))
}

/// Folder sizes and item counts for the whole tree in one pass.
struct FolderStats {
    own: HashMap<Option<String>, (i64, i64)>,
    children: HashMap<Option<String>, Vec<String>>,
    hidden: HashSet<String>,
    memo: HashMap<String, i64>,
}

impl FolderStats {
    fn load(c: &Connection, user_id: &str) -> rusqlite::Result<Self> {
        let hidden_keys = library::hidden_keys(c, user_id);
        let mut children: HashMap<Option<String>, Vec<String>> = HashMap::new();
        let mut hidden = HashSet::new();
        for f in all(c, "SELECT id, parent_id, system_key FROM folders WHERE owner_id = ? AND trashed_at IS NULL", [user_id])? {
            let id = crate::js::string(f.get("id"));
            if f["system_key"].as_str().is_some_and(|k| hidden_keys.contains(&k)) {
                hidden.insert(id.clone());
            }
            children.entry(f["parent_id"].as_str().map(str::to_owned)).or_default().push(id);
        }
        let mut own = HashMap::new();
        for s in all(
            c,
            "SELECT folder_id, SUM(size_bytes) AS bytes, COUNT(*) AS n FROM files WHERE owner_id = ? AND trashed_at IS NULL GROUP BY folder_id",
            [user_id],
        )? {
            own.insert(s["folder_id"].as_str().map(str::to_owned), (s["bytes"].as_i64().unwrap_or(0), s["n"].as_i64().unwrap_or(0)));
        }
        Ok(Self { own, children, hidden, memo: HashMap::new() })
    }

    /// Sizes include covers (they use space).
    fn size_of(&mut self, id: &str, seen: &mut HashSet<String>) -> i64 {
        if let Some(n) = self.memo.get(id) {
            return *n;
        }
        if !seen.insert(id.to_owned()) {
            return 0; // a cycle in damaged data
        }
        let key = Some(id.to_owned());
        let mut total = self.own.get(&key).map_or(0, |o| o.0);
        for ch in self.children.get(&key).cloned().unwrap_or_default() {
            total += self.size_of(&ch, seen);
        }
        self.memo.insert(id.to_owned(), total);
        total
    }

    /// Counts only what Files shows.
    fn count_of(&self, id: &str) -> i64 {
        let key = Some(id.to_owned());
        let shown = self.children.get(&key).map_or(0, |v| v.iter().filter(|c| !self.hidden.contains(*c)).count());
        self.own.get(&key).map_or(0, |o| o.1) + i64::try_from(shown).unwrap_or(0)
    }
}

fn sys_info(key: &str) -> Value {
    library::system(key).map_or_else(|| json!({}), |s| json!({ "section": s.section, "accepts": s.accepts, "role": s.role }))
}

fn merge(target: &mut Value, extra: Value) {
    if let (Some(t), Value::Object(e)) = (target.as_object_mut(), extra) {
        t.extend(e);
    }
}

pub async fn directory(State(state): State<AppState>, User(u): User, folder: Option<Path<String>>) -> AppResult<Json<Value>> {
    let folder_id = folder.map(|Path(f)| f).filter(|f| !f.is_empty());
    let out = state
        .db
        .call(move |c| {
            let uid = &u.id;
            if let Some(f) = &folder_id {
                if !owns_folder(c, f, uid)? {
                    return Err(AppError::not_found("Folder not found"));
                }
                // a turned-off XXX folder doesn't exist as far as Files is concerned
                let key = system_key_of(c, Some(f))?;
                if key.and_then(|k| library::system(&k)).is_some_and(|s| s.opt_in) && !library::shows_xxx(c, uid) {
                    return Err(AppError::not_found("Folder not found"));
                }
            }
            let mut folders = all(
                c,
                &format!(
                    "SELECT id, name, parent_id, system_key FROM folders WHERE owner_id = ? AND parent_id IS ? AND trashed_at IS NULL
                     AND (system_key IS NULL OR system_key NOT IN {})",
                    hidden_sql(c, uid)
                ),
                params![uid, folder_id],
            )?;
            let files = all(
                c,
                "SELECT id, filename, size_bytes, mime_type, is_encrypted, public_hash, created_at FROM files
                 WHERE owner_id = ? AND folder_id IS ? AND trashed_at IS NULL",
                params![uid, folder_id],
            )?;
            let mut stats = FolderStats::load(c, uid)?;
            for f in &mut folders {
                let id = crate::js::string(f.get("id"));
                let key = f["system_key"].as_str().map(str::to_owned);
                let size = stats.size_of(&id, &mut HashSet::new());
                let count = stats.count_of(&id);
                merge(f, json!({ "size_bytes": size, "item_count": count, "is_system": i32::from(key.is_some()) }));
                if let Some(k) = key {
                    merge(f, sys_info(&k));
                }
            }
            // locked folders always come first, in a fixed order
            let order =
                |f: &Value| f["system_key"].as_str().map_or(99, |k| library::SYSTEM.iter().position(|s| s.key == k).unwrap_or(usize::MAX));
            folders.sort_by_key(order);
            // the breadcrumb path (guarded against cycles from older data)
            let mut path = Vec::new();
            let mut scan = folder_id.clone();
            let mut seen = HashSet::new();
            while let Some(id) = scan {
                if !seen.insert(id.clone()) {
                    break;
                }
                let Some(doc) = one(c, "SELECT id, name, parent_id, system_key FROM folders WHERE id = ? AND owner_id = ?", [&id, uid])?
                else {
                    break;
                };
                let mut crumb = json!({ "id": doc["id"], "name": doc["name"], "system_key": doc["system_key"] });
                if let Some(k) = doc["system_key"].as_str() {
                    merge(&mut crumb, sys_info(k));
                }
                path.insert(0, crumb);
                scan = doc["parent_id"].as_str().map(str::to_owned);
            }
            Ok(json!({ "folders": folders, "files": files, "currentPath": path }))
        })
        .await?;
    Ok(Json(out))
}

/// Search across every folder the user owns.
pub async fn search(State(state): State<AppState>, User(u): User, q: Query) -> AppResult<Json<Value>> {
    let q = q.get("q").unwrap_or("").trim().to_owned();
    if q.chars().count() < 2 {
        return Ok(Json(json!({ "files": [], "folders": [] })));
    }
    let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let out = state
        .db
        .call(move |c| {
            let hidden = hidden_sql(c, &u.id);
            let files = all(
                c,
                &format!(
                    "SELECT f.id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.public_hash, f.created_at, f.folder_id, d.name AS folder_name
                     FROM files f LEFT JOIN folders d ON d.id = f.folder_id
                     WHERE f.owner_id = ? AND f.trashed_at IS NULL AND (d.system_key IS NULL OR d.system_key NOT IN {hidden})
                     AND f.filename LIKE ? ESCAPE '\\' ORDER BY f.filename COLLATE NOCASE LIMIT 200"
                ),
                [&u.id, &like],
            )?;
            let folders = all(
                c,
                &format!(
                    "SELECT id, name, parent_id, system_key, (system_key IS NOT NULL) AS is_system FROM folders
                     WHERE owner_id = ? AND trashed_at IS NULL AND (system_key IS NULL OR system_key NOT IN {hidden})
                     AND name LIKE ? ESCAPE '\\' ORDER BY name COLLATE NOCASE LIMIT 50"
                ),
                [&u.id, &like],
            )?;
            Ok(json!({ "files": files, "folders": folders }))
        })
        .await?;
    Ok(Json(out))
}

// --- uploads ---

/// The fields an upload chunk carries before its file.
#[derive(Default)]
struct ChunkFields {
    upload_id: String,
    chunk_index: i64,
    total_chunks: i64,
    total_size: Option<u64>,
    folder_id: Option<String>,
    offset: Option<u64>,
}

impl ChunkFields {
    fn set(&mut self, name: &str, value: String) {
        let int = |v: &str| v.trim().parse::<i64>().ok();
        match name {
            "upload_id" => self.upload_id = value,
            "chunk_index" => self.chunk_index = int(&value).unwrap_or(0),
            "total_chunks" => self.total_chunks = int(&value).unwrap_or(1),
            "total_size" => self.total_size = int(&value).and_then(|n| u64::try_from(n).ok()),
            "folder_id" => self.folder_id = Some(value).filter(|v| !v.is_empty() && v != "null"),
            "offset" => self.offset = int(&value).and_then(|n| u64::try_from(n).ok()),
            _ => {}
        }
    }
}

/// Chunks are encrypted as they arrive and written at their byte offset into one .part file (AES-CTR
/// can start at any offset), so the last chunk only has to rename it into place.
pub async fn upload(
    State(state): State<AppState>,
    user: Result<User, AppError>,
    headers: HeaderMap,
    mut form: Multipart,
) -> AppResult<Response> {
    // a session that ended during a long upload: say so, after the chunk has arrived
    let User(u) = match user {
        Ok(u) => u,
        Err(e) => {
            drain_rest(&mut form, DRAIN_MAX).await;
            return Err(e);
        }
    };
    let mut fields = ChunkFields { total_chunks: 1, ..Default::default() };
    while let Some(mut field) = form.next_field().await.map_err(|e| AppError::bad(e.body_text()))? {
        if field.file_name().is_some() {
            let filename = field.file_name().map(str::to_owned);
            let given_mime = field.content_type().map(str::to_owned);
            let result = receive_chunk(&state, &u, &headers, fields, filename, given_mime, Source::Field(&mut field)).await;
            if result.is_err() {
                let left = drain(&mut field, DRAIN_MAX).await;
                drop(field);
                if let Some(left) = left {
                    drain_rest(&mut form, left).await;
                }
            }
            return result;
        }
        let name = field.name().unwrap_or("").to_owned();
        let value = field.text().await.map_err(|e| AppError::bad(e.body_text()))?;
        fields.set(&name, value);
    }
    Err(AppError::bad("No file uploaded"))
}

/// GET /api/files/upload/:upload_id: how much of an interrupted upload the server has, so an app goes on
/// from there (`received`; 0 when it must start over).
pub async fn upload_status(State(state): State<AppState>, User(u): User, Path(upload): Path<String>) -> AppResult<Json<Value>> {
    if !UPLOAD_ID.is_match(&upload) {
        return Err(AppError::bad("Missing or invalid upload id"));
    }
    let (part, meta) = part_paths(&state, &u.id, &upload);
    let size = std::fs::metadata(&part).map_or(0, |m| m.len());
    // without the sidecar only a fresh start works (the IV of the first bytes is gone)
    let received = if size > 0 && meta.exists() { size } else { 0 };
    Ok(Json(json!({ "upload_id": upload, "received": received })))
}

/// PUT /api/files/upload/:upload_id?offset=&total_size=&name=&folder_id=&last=1: a chunk of a file as the
/// raw request body, for native apps (a background upload sends a file as it is, no multipart). The
/// same rules as the page's chunks: chunks in order from `offset` (what `GET` says arrived), the one
/// with `last=1` moves the file into place.
pub async fn upload_raw(
    State(state): State<AppState>,
    User(u): User,
    Path(upload): Path<String>,
    q: Query,
    headers: HeaderMap,
    body: axum::body::Body,
) -> AppResult<Response> {
    let offset = q.get("offset").map_or(Some(0), |v| v.parse::<u64>().ok()).ok_or_else(|| AppError::bad("Bad offset"))?;
    // without an offset the body is the whole file; with one, `last=1` marks the final chunk
    let last = q.get("last").map_or(q.get("offset").is_none(), |v| matches!(v, "1" | "true"));
    // one piece when the whole file comes at once; else the IV is kept for the chunks after the first
    let (total_chunks, chunk_index) = if last && offset == 0 { (1, 0) } else { (2, i64::from(last)) };
    let fields = ChunkFields {
        upload_id: upload,
        chunk_index,
        total_chunks,
        total_size: q.get("total_size").and_then(|v| v.parse().ok()),
        folder_id: q.get("folder_id").map(str::to_owned).filter(|v| v != "null"),
        offset: Some(offset),
    };
    let name = q.get("name").map(str::to_owned).ok_or_else(|| AppError::bad("Give the file a name (?name=)."))?;
    let ctype = headers.get(axum::http::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let given = q.get("type").map(str::to_owned).or(ctype).filter(|t| !t.starts_with("application/octet-stream"));
    receive_chunk(&state, &u, &headers, fields, Some(name), given, Source::Body(body.into_data_stream())).await
}

/// GET /api/files/:id: one of my files with its details (a deep link, or one the app was told changed).
pub async fn file_info(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let file = state
        .db
        .call(move |c| {
            let f = one(
                c,
                "SELECT f.id, f.folder_id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.public_hash, f.created_at, f.trashed_at,
                        m.title, m.width, m.height, m.duration, d.system_key AS folder_key
                 FROM files f LEFT JOIN media_meta m ON m.file_id = f.id LEFT JOIN folders d ON d.id = f.folder_id
                 WHERE f.id = ? AND f.owner_id = ?",
                [&id, &u.id],
            )?;
            let hidden = library::hidden_keys(c, &u.id);
            // a file of the turned-off XXX section doesn't exist here either
            Ok(f.filter(|f| !f["folder_key"].as_str().is_some_and(|k| library::system(k).is_some_and(|s| s.opt_in) && hidden.contains(&k))))
        })
        .await?
        .ok_or_else(|| AppError::not_found("File not found"))?;
    Ok(Json(json!({ "file": file })))
}

/// Upload bytes gathered before they are encrypted and written.
const WRITE_BUF: usize = 256 * 1024;

/// The most of a refused upload that is read and thrown away: a few of Trove's 16 MB chunks.
const DRAIN_MAX: usize = 64 * 1024 * 1024;

/// Read what is left of a refused upload before answering: a browser that is cut off while it is
/// still sending reports a network error instead of the reason ("Storage quota exceeded"). Reads at
/// most `budget` bytes of the field and returns what is left of the budget, or `None` when it ran
/// out (then the connection is simply closed).
async fn drain(field: &mut Field<'_>, budget: usize) -> Option<usize> {
    let mut left = budget;
    while let Ok(Some(bytes)) = field.chunk().await {
        left = left.checked_sub(bytes.len())?;
    }
    Some(left)
}

/// `drain` for every field still to come, sharing one budget.
async fn drain_rest(form: &mut Multipart, mut budget: usize) {
    while let Ok(Some(mut field)) = form.next_field().await {
        match drain(&mut field, budget).await {
            Some(left) => budget = left,
            None => return,
        }
    }
}

/// Where a chunk's bytes come from: a multipart field (the page) or a raw request body (native apps).
enum Source<'a, 'b> {
    Field(&'b mut Field<'a>),
    Body(axum::body::BodyDataStream),
}

impl Source<'_, '_> {
    async fn chunk(&mut self) -> Result<Option<bytes::Bytes>, String> {
        match self {
            Source::Field(f) => f.chunk().await.map_err(|e| e.body_text()),
            Source::Body(b) => futures_util::StreamExt::next(b).await.transpose().map_err(|e| e.to_string()),
        }
    }
}

/// The temporary file of an upload and its sidecar (the IV, for the chunks after the first).
fn part_paths(state: &AppState, user_id: &str, upload_id: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let part = state.cfg.temp_dir.join(format!("{user_id}-{upload_id}.part"));
    let meta = part.with_extension("part.json");
    (part, meta)
}

/// One chunk of an upload: written at its offset; the last one moves the file into place.
async fn receive_chunk(
    state: &AppState,
    u: &crate::auth::Account,
    headers: &HeaderMap,
    fields: ChunkFields,
    filename: Option<String>,
    given_mime: Option<String>,
    mut src: Source<'_, '_>,
) -> AppResult<Response> {
    // upload_id is used to build a path on disk, so it must be strictly validated
    if !UPLOAD_ID.is_match(&fields.upload_id) {
        return Err(AppError::bad("Missing or invalid upload id"));
    }
    let filename = Some(mime::clean_name(filename.as_deref().unwrap_or(""))).filter(|n| !n.is_empty()).unwrap_or_else(|| "untitled".into());
    let (uid, folder) = (u.id.clone(), fields.folder_id.clone());
    let (fname, gm) = (filename.clone(), given_mime.clone());
    let (key, left) = state
        .db
        .call(move |c| {
            if let Some(f) = &folder
                && !owns_folder(c, f, &uid)?
            {
                return Err(AppError::not_found("Destination folder not found"));
            }
            let key = system_key_of(c, folder.as_deref())?;
            if let Some(k) = &key
                && !library::accepts(k, &fname, gm.as_deref().unwrap_or(""))
            {
                return Err(AppError::bad(library::reject_message(k)));
            }
            Ok((key, crate::apps::room(c, &uid)?))
        })
        .await?;

    let (part_path, meta_path) = part_paths(state, &u.id, &fields.upload_id);
    let current = std::fs::metadata(&part_path).map_or(0, |m| m.len());
    let Some(offset) = fields.offset.filter(|o| *o <= current) else {
        return Err(AppError::conflict("Upload chunk out of order, restart the upload"));
    };
    // refuse early instead of filling the disk with a file that can't be kept
    let left = u64::try_from(left).unwrap_or(0);
    if offset == 0 && fields.total_size.is_some_and(|t| t > left) {
        return Err(AppError::bad("Storage quota exceeded"));
    }
    let incoming = headers.get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
    if !crate::disk::has_room_for(&state.cfg, incoming) {
        return Err(AppError::new(
            axum::http::StatusCode::INSUFFICIENT_STORAGE,
            "The server’s disk is full. Ask the admin to free up space.",
        ));
    }
    let iv_hex = if offset == 0 {
        let iv = crate::util::random_hex(16);
        // only a later chunk needs the IV from disk: a file sent in one piece (most are) skips the
        // sidecar, which is two file operations fewer, and those are slow on some systems
        if fields.total_chunks > 1 {
            std::fs::write(&meta_path, json!({ "iv": iv }).to_string())?;
        }
        iv
    } else {
        let meta: Option<Value> = std::fs::read(&meta_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
        match meta.and_then(|m| m["iv"].as_str().map(str::to_owned)) {
            Some(iv) => iv,
            None => return Err(AppError::conflict("Upload expired, restart the upload")),
        }
    };
    let cleanup = || {
        let _ = std::fs::remove_file(&part_path);
        let _ = std::fs::remove_file(&meta_path);
    };

    // write this chunk (a retried chunk overwrites its own bytes instead of being appended twice)
    let mut cut_off = false;
    let written: AppResult<()> = async {
        // tokio's file: a slow disk must not hold up one of the (few) workers that answer requests
        let mut out = tokio::fs::OpenOptions::new().create(true).write(true).truncate(offset == 0).open(&part_path).await?;
        if offset > 0 && offset < current {
            out.set_len(offset).await?;
        }
        out.seek(SeekFrom::Start(offset)).await?;
        // the network brings a few KB at a time: gathered here, so the disk sees few, larger writes
        let mut buf = Vec::with_capacity(WRITE_BUF);
        let mut cipher = crypto::ctr_at(&state.cfg.key(), &crypto::iv_from_hex(&iv_hex), offset);
        let limit = left.saturating_sub(offset);
        let mut got = 0u64;
        loop {
            let chunk = match src.chunk().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => {
                    // the connection dropped: what arrived is kept, so the upload can go on from there
                    cipher.apply_keystream(&mut buf);
                    out.write_all(&buf).await?;
                    out.flush().await?;
                    cut_off = true;
                    return Err(AppError::bad(e));
                }
            };
            got += chunk.len() as u64;
            if got > limit {
                return Err(AppError::bad("Storage quota exceeded").with("code", "QUOTA".into()));
            }
            buf.extend_from_slice(&chunk);
            if buf.len() >= WRITE_BUF {
                cipher.apply_keystream(&mut buf);
                out.write_all(&buf).await?;
                buf.clear();
            }
        }
        cipher.apply_keystream(&mut buf);
        out.write_all(&buf).await?;
        out.flush().await?;
        Ok(())
    }
    .await;
    if let Err(e) = written {
        if cut_off {
            // a file meant to go in one piece kept no IV: write it, or the rest could never follow
            if !meta_path.exists() {
                let _ = std::fs::write(&meta_path, json!({ "iv": iv_hex }).to_string());
            }
        } else {
            cleanup();
        }
        return Err(e);
    }
    if fields.chunk_index < fields.total_chunks.saturating_sub(1) {
        // one row in the change log per file (its last chunk), not one per chunk
        return Ok((Extension(Quiet), Json(json!({ "success": true, "chunk": fields.chunk_index }))).into_response());
    }

    // the last chunk: move into place
    let final_size = std::fs::metadata(&part_path)?.len();
    if let Some(t) = fields.total_size.filter(|t| *t != final_size) {
        cleanup();
        return Err(AppError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("Upload incomplete ({final_size} of {t} bytes arrived), try again"),
        ));
    }
    let uid = u.id.clone();
    let room = state.db.call(move |c| Ok(crate::apps::room(c, &uid)?)).await?;
    if final_size > u64::try_from(room).unwrap_or(0) {
        cleanup();
        return Err(AppError::bad("Storage quota exceeded"));
    }
    let final_mime = mime::guess(&filename, given_mime.as_deref());
    let file_id = crate::util::uuid();
    let dir = user_dir_of(&state.cfg, &u.id);
    std::fs::create_dir_all(&dir)?;
    let enc_path = dir.join(format!("{file_id}.enc"));
    if tokio::fs::rename(&part_path, &enc_path).await.is_err() {
        // another disk: copy, then remove (a large file takes a while: off the workers)
        tokio::fs::copy(&part_path, &enc_path).await?;
        let _ = tokio::fs::remove_file(&part_path).await;
    }
    let _ = std::fs::remove_file(&meta_path);
    let (uid, fid, folder, name, m) = (u.id.clone(), file_id.clone(), fields.folder_id.clone(), filename.clone(), final_mime.clone());
    let size = i64::try_from(final_size).unwrap_or(i64::MAX);
    let row = state
        .db
        .tx(move |c| {
            c.execute(
                "INSERT INTO files (id, owner_id, folder_id, filename, size_bytes, mime_type, is_encrypted, iv_hex, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, 1, ?, datetime('now'))",
                params![fid, uid, folder, name, size, m, iv_hex],
            )?;
            usage::add(c, &uid, size)?;
            Ok(crate::trove::storage::file_by_id(c, &fid)?)
        })
        .await?;
    if library::category_of(&filename, &final_mime) == "image"
        && let Some(r) = row
    {
        thumbs::warm(state, r);
    }
    // a video in Videos or XXX: read its codec in the background (the format badge, "Convert to AV1")
    if matches!(key.as_deref(), Some("videos" | "xxx")) {
        downloader::probe_soon(state);
    }
    Ok(Json(json!({ "success": true, "fileId": file_id })).into_response())
}

// --- moving, renaming, trashing, sharing ---

pub async fn move_file_route(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let target = folder_param(body.get("folder_id"));
    let (err, video) = state.db.call(move |c| Ok(move_file(c, &u.id, &id, target.as_deref())?)).await?;
    if video {
        downloader::probe_soon(&state);
    }
    match err {
        Some(e) => Err(status_for(e)),
        None => Ok(Json(json!({ "success": true }))),
    }
}

/// Ids from a request body: anything but a string (an object, a number) is skipped.
pub fn id_list(v: Option<&Value>) -> Vec<String> {
    let items: Vec<&Value> = match v {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v) if crate::js::truthy(Some(v)) => vec![v],
        _ => vec![],
    };
    items.into_iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).take(5000).map(str::to_owned).collect()
}

/// Move many files and folders in one request: { files: [], folders: [], folder_id }.
pub async fn move_items(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let target = folder_param(body.get("folder_id"));
    let (files, folders) = (id_list(body.get("files")), id_list(body.get("folders")));
    let (moved, errors, video) = state
        .db
        .tx(move |c| {
            let (mut moved, mut errors, mut video) = (0, Vec::<String>::new(), false);
            for id in &files {
                match move_file(c, &u.id, id, target.as_deref())? {
                    (Some(e), _) => errors.push(e),
                    (None, v) => {
                        moved += 1;
                        video |= v;
                    }
                }
            }
            for id in &folders {
                match move_folder(c, &u.id, id, target.as_deref())? {
                    Some(e) => errors.push(e),
                    None => moved += 1,
                }
            }
            let mut seen = HashSet::new();
            errors.retain(|e| seen.insert(e.clone()));
            Ok((moved, errors, video))
        })
        .await?;
    if video {
        downloader::probe_soon(&state);
    }
    Ok(Json(json!({ "success": errors.is_empty(), "moved": moved, "errors": errors })))
}

/// Move many files and folders to the trash in one request: { files: [], folders: [] }.
pub async fn trash_items(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let (files, folders) = (id_list(body.get("files")), id_list(body.get("folders")));
    let n = state
        .db
        .tx(move |c| {
            let mut n = 0;
            for id in &files {
                n += i32::from(trash::trash_file(c, id, &u.id)?);
            }
            for id in &folders {
                n += i32::from(trash::trash_folder(c, id, &u.id)?);
            }
            Ok(n)
        })
        .await?;
    Ok(Json(json!({ "success": true, "trashed": n })))
}

pub async fn rename_file(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let name = mime::clean_name(&body.str("name"));
    if name.is_empty() {
        return Err(AppError::bad("File name is required"));
    }
    state
        .db
        .call(move |c| {
            let file = one(c, "SELECT mime_type, folder_id FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [&id, &u.id])?;
            let Some(file) = file else { return Err(AppError::not_found("File not found")) };
            let key = system_key_of(c, file["folder_id"].as_str())?;
            if let Some(k) = key
                && !library::accepts(&k, &name, &mime::guess(&name, None))
            {
                return Err(AppError::bad(format!("That name would change the file type. {}", library::reject_message(&k))));
            }
            let m = mime::guess(&name, file["mime_type"].as_str());
            c.execute("UPDATE files SET filename = ?, mime_type = ? WHERE id = ?", [&name, &m, &id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "success": true })))
}

/// Deleting a file moves it to the trash; ?permanent=1 removes it right away.
pub async fn delete_file(State(state): State<AppState>, User(u): User, Path(id): Path<String>, q: Query) -> AppResult<Json<Value>> {
    let permanent = q.get("permanent") == Some("1");
    let cfg = state.cfg.clone();
    let uid = u.id.clone();
    let trashed = state
        .db
        .call(move |c| {
            let row = one(c, "SELECT * FROM files WHERE id = ? AND owner_id = ?", [&id, &uid])?;
            let Some(row) = row else { return Err(AppError::not_found("File not found")) };
            let f = FileRow::from_value(&row).ok_or_else(AppError::internal)?;
            if permanent || !row["trashed_at"].is_null() {
                purge_file(&cfg, c, &f)?;
                return Ok(false);
            }
            trash::trash_file(c, &f.id, &uid)?;
            Ok(true)
        })
        .await?;
    Ok(Json(json!({ "success": true, "trashed": trashed })))
}

/// Share or unshare. The new copy is written first, then the database switched, then the old copy
/// removed, so a viewer streaming the file at that moment never hits a missing file.
pub async fn share(
    State(state): State<AppState>,
    ctx: Ctx,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let want = crate::js::truthy(body.get("is_shared"));
    let _turn = state.jobs.locks.lock(&id).await;
    let (i, uid) = (id.clone(), u.id.clone());
    let row =
        state.db.call(move |c| Ok(one(c, "SELECT * FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [&i, &uid])?)).await?;
    let Some(row) = row else { return Err(AppError::not_found("File not found")) };
    let f = FileRow::from_value(&row).ok_or_else(AppError::internal)?;
    let dir = user_dir_of(&state.cfg, &u.id);
    let enc = dir.join(format!("{}.enc", f.id));
    let plain = dir.join(format!("{}.plain", f.id));
    let tmp = dir.join(format!("{}.{}.swap", f.id, crate::util::random_hex(4)));
    let key = state.cfg.key();
    let log = |action: &'static str| {
        let (st, who, name) = (state.clone(), ctx.who(&u), f.filename.clone());
        async move { activity::log_async(&st, who, action, Some(name), None).await }
    };
    let fail = |e: std::io::Error| {
        let _ = std::fs::remove_file(&tmp);
        tracing::error!("sharing {}: {e}", f.id);
        AppError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            if e.kind() == std::io::ErrorKind::NotFound { "The file is missing on the server." } else { "Could not change sharing" },
        )
    };
    if want && f.is_encrypted {
        let hash = crate::util::random_hex(12);
        crate::trove::storage::copy_through(&enc, &tmp, Some(crypto::ctr_at(&key, &f.iv(), 0))).await.map_err(fail)?;
        std::fs::rename(&tmp, &plain).map_err(fail)?;
        let (fid, h) = (f.id.clone(), hash.clone());
        state.db.call(move |c| Ok(c.execute("UPDATE files SET is_encrypted = 0, public_hash = ? WHERE id = ?", [&h, &fid])?)).await?;
        let _ = std::fs::remove_file(&enc);
        log("share.created").await;
        return Ok(Json(json!({ "success": true, "public_hash": hash })));
    }
    if !want && !f.is_encrypted {
        let iv = crate::util::random_hex(16);
        crate::trove::storage::copy_through(&plain, &tmp, Some(crypto::ctr_at(&key, &crypto::iv_from_hex(&iv), 0))).await.map_err(fail)?;
        std::fs::rename(&tmp, &enc).map_err(fail)?;
        let fid = f.id.clone();
        state
            .db
            .call(move |c| Ok(c.execute("UPDATE files SET is_encrypted = 1, public_hash = NULL, iv_hex = ? WHERE id = ?", [&iv, &fid])?))
            .await?;
        let _ = std::fs::remove_file(&plain);
        log("share.removed").await;
        return Ok(Json(json!({ "success": true })));
    }
    if want && f.public_hash.is_none() {
        // already stored plain (e.g. recovered by the storage check): only the link is missing
        let hash = crate::util::random_hex(12);
        let (fid, h) = (f.id.clone(), hash.clone());
        state.db.call(move |c| Ok(c.execute("UPDATE files SET public_hash = ? WHERE id = ?", [&h, &fid])?)).await?;
        log("share.created").await;
        return Ok(Json(json!({ "success": true, "public_hash": hash })));
    }
    Ok(Json(json!({ "success": true, "public_hash": f.public_hash })))
}

/// Replace the contents of a text file in place. It keeps its id, name, folder, album and playlist
/// links and, if it is shared, its public link.
pub async fn save_content(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody<{ EDITABLE_MAX + 64 * 1024 }>,
) -> AppResult<Json<Value>> {
    let Some(content) = body.get("content").and_then(Value::as_str) else { return Err(AppError::bad("Missing file content")) };
    let buf = content.as_bytes().to_vec();
    if buf.len() > EDITABLE_MAX {
        return Err(AppError::too_large("Files larger than 5 MB can’t be edited here."));
    }
    let _turn = state.jobs.locks.lock(&id).await;
    let (i, uid) = (id.clone(), u.id.clone());
    let f = state.db.call(move |c| Ok(own_file(c, &i, &uid)?)).await?.ok_or_else(|| AppError::not_found("File not found"))?;
    // optional conflict check: the client sends the size it loaded; refuse if it changed meanwhile
    if let Some(base) = body.get("base_size").and_then(Value::as_i64)
        && base != f.size_bytes
    {
        return Err(AppError::conflict("This file was changed somewhere else since you opened it. Reopen it and try again."));
    }
    let new_size = i64::try_from(buf.len()).unwrap_or(i64::MAX);
    let delta = new_size - f.size_bytes;
    let uid = u.id.clone();
    if delta > 0 && delta > state.db.call(move |c| Ok(crate::apps::room(c, &uid)?)).await? {
        return Err(AppError::bad("Storage quota exceeded"));
    }
    let final_path = disk_path_of(&state.cfg, &f);
    let tmp = final_path.with_extension(format!("{}.tmp", crate::util::random_hex(6)));
    let mut iv_hex = f.iv_hex.clone();
    let mut data = buf;
    if f.is_encrypted {
        iv_hex = crate::util::random_hex(16); // never reuse a CTR IV with new content
        crypto::apply(&state.cfg.key(), &crypto::iv_from_hex(&iv_hex), 0, &mut data);
    } // a shared file stays plain so /shared/<hash> keeps working
    if let Err(e) = std::fs::write(&tmp, &data).and_then(|()| std::fs::rename(&tmp, &final_path)) {
        let _ = std::fs::remove_file(&tmp);
        tracing::error!("saving {}: {e}", f.id);
        return Err(AppError::new(axum::http::StatusCode::INTERNAL_SERVER_ERROR, "Could not save the file"));
    }
    let fid = f.id.clone();
    let saved = state.db.tx(move |c| crate::trove::storage::set_contents(c, &fid, new_size, &iv_hex, None, None)).await?;
    thumbs::purge(&state.cfg, &f.owner_id, &f.id);
    if saved.is_none() {
        // deleted for good while it was being saved
        let _ = std::fs::remove_file(&final_path);
        return Err(AppError::not_found("File not found"));
    }
    Ok(Json(json!({ "success": true, "size_bytes": new_size, "public_hash": f.public_hash })))
}

/// Abandoned chunked uploads (older than a day) are removed.
pub fn clean_temp(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(24 * 3600);
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff);
        if old && e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
