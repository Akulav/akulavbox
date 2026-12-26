//! Music: the songs, playlists (order, artwork, favourites) and song artwork.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::auth::User;
use crate::db::{all, scalar};
use crate::error::{AppError, AppResult};
use crate::http::JsonBody;
use crate::state::AppState;
use crate::trove::library::{META_COLS, ensure_system_folder, with_meta};

const TITLE_MAX: usize = 200;

fn song_cols() -> String {
    format!("f.id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.public_hash, f.created_at, sc.cover_file_id, {META_COLS}")
}

fn clean_title(body: &JsonBody) -> String {
    crate::util::take_chars(crate::js::string(body.get("title")).trim(), TITLE_MAX)
}

fn owns_playlist(c: &Connection, id: &str, user: &str) -> rusqlite::Result<bool> {
    Ok(scalar::<i64>(c, "SELECT 1 FROM playlists WHERE id = ? AND owner_id = ?", [id, user])?.is_some())
}

/// Trashed files can't be added to playlists or used as artwork (they'd vanish again).
fn owns_file(c: &Connection, id: &str, user: &str) -> rusqlite::Result<bool> {
    Ok(!id.is_empty()
        && scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, user])?.is_some())
}

fn need_playlist(c: &Connection, id: &str, user: &str) -> AppResult<()> {
    if owns_playlist(c, id, user)? { Ok(()) } else { Err(AppError::not_found("Playlist not found")) }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(|x| crate::js::string(Some(x))).collect()).unwrap_or_default()
}

fn ok() -> Json<Value> {
    Json(json!({ "success": true }))
}

pub async fn songs(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let out = state
        .db
        .call(move |c| {
            let folder = ensure_system_folder(c, &u.id, "music")?;
            let songs: Vec<Value> = all(
                c,
                &format!(
                    "SELECT {} FROM files f LEFT JOIN song_covers sc ON f.id = sc.file_id LEFT JOIN media_meta m ON m.file_id = f.id
                     WHERE f.folder_id = ? AND f.owner_id = ? AND f.trashed_at IS NULL ORDER BY f.filename COLLATE NOCASE",
                    song_cols()
                ),
                [&folder, &u.id],
            )?
            .into_iter()
            .map(with_meta)
            .collect();
            Ok(json!({ "songs": songs, "folderId": folder }))
        })
        .await?;
    Ok(Json(out))
}

pub async fn create_playlist(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let title = clean_title(&body);
    if title.is_empty() {
        return Err(AppError::bad("Title is required"));
    }
    let id = crate::util::uuid();
    let i = id.clone();
    state.db.call(move |c| Ok(c.execute("INSERT INTO playlists (id, owner_id, title) VALUES (?, ?, ?)", [&i, &u.id, &title])?)).await?;
    Ok(Json(json!({ "success": true, "id": id })))
}

pub async fn playlists(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            Ok(all(
                c,
                "SELECT p.*,
                   (SELECT COUNT(*) FROM playlist_songs ps JOIN files f ON f.id = ps.file_id WHERE ps.playlist_id = p.id AND f.trashed_at IS NULL) AS song_count,
                   (SELECT COALESCE(SUM(m.duration), 0) FROM playlist_songs ps JOIN files f ON f.id = ps.file_id LEFT JOIN media_meta m ON m.file_id = f.id
                     WHERE ps.playlist_id = p.id AND f.trashed_at IS NULL) AS total_duration,
                   (SELECT COALESCE(SUM(f.size_bytes), 0) FROM playlist_songs ps JOIN files f ON f.id = ps.file_id
                     WHERE ps.playlist_id = p.id AND f.trashed_at IS NULL) AS total_bytes,
                   -- like video collections: the playlist's own artwork, else that of its first song that has some
                   COALESCE(p.cover_file_id, (SELECT sc.cover_file_id FROM playlist_songs ps JOIN files f ON f.id = ps.file_id
                     JOIN song_covers sc ON sc.file_id = ps.file_id JOIN files c ON c.id = sc.cover_file_id AND c.trashed_at IS NULL
                     WHERE ps.playlist_id = p.id AND f.trashed_at IS NULL
                     ORDER BY ps.position IS NULL, ps.position, ps.added_at, ps.rowid LIMIT 1)) AS display_cover_id
                 FROM playlists p WHERE p.owner_id = ? ORDER BY p.is_favorite DESC, p.title COLLATE NOCASE",
                [&u.id],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

pub async fn delete_playlist(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .db
        .tx(move |c| {
            need_playlist(c, &id, &u.id)?;
            c.execute("DELETE FROM playlist_songs WHERE playlist_id = ?", [&id])?;
            c.execute("DELETE FROM playlists WHERE id = ? AND owner_id = ?", [&id, &u.id])?;
            Ok(())
        })
        .await?;
    Ok(ok())
}

pub async fn rename_playlist(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let title = clean_title(&body);
    if title.is_empty() {
        return Err(AppError::bad("Title is required"));
    }
    state
        .db
        .call(move |c| {
            need_playlist(c, &id, &u.id)?;
            c.execute("UPDATE playlists SET title = ? WHERE id = ? AND owner_id = ?", [&title, &id, &u.id])?;
            Ok(())
        })
        .await?;
    Ok(ok())
}

pub async fn favorite_playlist(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .db
        .call(move |c| {
            need_playlist(c, &id, &u.id)?;
            c.execute("UPDATE playlists SET is_favorite = NOT is_favorite WHERE id = ? AND owner_id = ?", [&id, &u.id])?;
            Ok(())
        })
        .await?;
    Ok(ok())
}

pub async fn playlist_cover(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let cover = crate::js::string(body.get("cover_file_id").filter(|v| v.is_string()));
    state
        .db
        .tx(move |c| {
            need_playlist(c, &id, &u.id)?;
            if !owns_file(c, &cover, &u.id)? {
                return Err(AppError::not_found("Image not found"));
            }
            c.execute("UPDATE playlists SET cover_file_id = ? WHERE id = ? AND owner_id = ?", [&cover, &id, &u.id])?;
            // songs without their own artwork borrow the playlist's
            c.execute(
                "INSERT OR IGNORE INTO song_covers (file_id, cover_file_id) SELECT file_id, ? FROM playlist_songs WHERE playlist_id = ?",
                [&cover, &id],
            )?;
            Ok(())
        })
        .await?;
    Ok(ok())
}

pub async fn playlist_songs(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(move |c| {
            need_playlist(c, &id, &u.id)?;
            Ok(all(
                c,
                &format!(
                    "SELECT {} FROM playlist_songs ps JOIN files f ON ps.file_id = f.id LEFT JOIN song_covers sc ON f.id = sc.file_id
                     LEFT JOIN media_meta m ON m.file_id = f.id
                     WHERE ps.playlist_id = ? AND f.owner_id = ? AND f.trashed_at IS NULL
                     ORDER BY ps.position IS NULL, ps.position, ps.added_at, ps.rowid",
                    song_cols()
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

fn add_songs(c: &Connection, playlist: &str, user: &str, ids: &[String]) -> rusqlite::Result<i64> {
    let cover: Option<String> = c
        .query_row("SELECT cover_file_id FROM playlists WHERE id = ? AND owner_id = ?", [playlist, user], |r| r.get(0))
        .optional()?
        .flatten();
    let mut pos: i64 =
        c.query_row("SELECT COALESCE(MAX(position), -1) FROM playlist_songs WHERE playlist_id = ?", [playlist], |r| r.get(0))?;
    let mut added = 0;
    for id in ids.iter().take(5000) {
        if !owns_file(c, id, user)? {
            continue;
        }
        if c.execute(
            "INSERT OR IGNORE INTO playlist_songs (playlist_id, file_id, position) VALUES (?, ?, ?)",
            params![playlist, id, pos + 1],
        )? > 0
        {
            pos += 1;
            added += 1;
        }
        if let Some(cv) = &cover {
            c.execute("INSERT OR IGNORE INTO song_covers (file_id, cover_file_id) VALUES (?, ?)", [id, cv])?;
        }
    }
    Ok(added)
}

pub async fn add_song(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let file = crate::js::string(body.get("file_id").filter(|v| v.is_string()));
    let added = state
        .db
        .tx(move |c| {
            need_playlist(c, &id, &u.id)?;
            Ok(add_songs(c, &id, &u.id, &[file])?)
        })
        .await?;
    Ok(Json(json!({ "success": true, "added": added })))
}

pub async fn add_songs_bulk(
    State(state): State<AppState>,
    User(u): User,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let ids: Vec<String> = body
        .get("file_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let added = state
        .db
        .tx(move |c| {
            need_playlist(c, &id, &u.id)?;
            Ok(add_songs(c, &id, &u.id, &ids)?)
        })
        .await?;
    Ok(Json(json!({ "success": true, "added": added })))
}

/// A new order: { file_ids: [...] } in the order they should play.
pub async fn order(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let ids = strings(body.get("file_ids"));
    state
        .db
        .tx(move |c| {
            need_playlist(c, &id, &u.id)?;
            let mut set = c.prepare_cached("UPDATE playlist_songs SET position = ? WHERE playlist_id = ? AND file_id = ?")?;
            for (i, f) in ids.iter().enumerate() {
                set.execute(params![i64::try_from(i).unwrap_or(0), id, f])?;
            }
            Ok(())
        })
        .await?;
    Ok(ok())
}

pub async fn remove_song(State(state): State<AppState>, User(u): User, Path((id, file)): Path<(String, String)>) -> AppResult<Json<Value>> {
    state
        .db
        .call(move |c| {
            need_playlist(c, &id, &u.id)?;
            c.execute("DELETE FROM playlist_songs WHERE playlist_id = ? AND file_id = ?", [&id, &file])?;
            Ok(())
        })
        .await?;
    Ok(ok())
}

/// Several songs out of a playlist at once: { file_ids } (the songs stay in the library).
pub async fn remove_songs(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let ids = strings(body.get("file_ids"));
    let removed = state
        .db
        .tx(move |c| {
            need_playlist(c, &id, &u.id)?;
            let mut del = c.prepare_cached("DELETE FROM playlist_songs WHERE playlist_id = ? AND file_id = ?")?;
            let mut n = 0;
            for f in ids.iter().take(5000) {
                n += del.execute([&id, f])?;
            }
            Ok(n)
        })
        .await?;
    Ok(Json(json!({ "success": true, "removed": removed })))
}

pub async fn song_cover(State(state): State<AppState>, User(u): User, Path(id): Path<String>, body: JsonBody) -> AppResult<Json<Value>> {
    let cover = crate::js::string(body.get("cover_file_id").filter(|v| v.is_string()));
    state
        .db
        .call(move |c| {
            if !owns_file(c, &id, &u.id)? || !owns_file(c, &cover, &u.id)? {
                return Err(AppError::not_found("File not found"));
            }
            c.execute("INSERT OR REPLACE INTO song_covers (file_id, cover_file_id) VALUES (?, ?)", [&id, &cover])?;
            Ok(())
        })
        .await?;
    Ok(ok())
}
