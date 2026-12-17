//! Collections group library items (videos, books) the way playlists group songs. Both are made by the
//! account only: downloads are grouped by creator / artist in the Creators and Artists views instead.

use rusqlite::{Connection, OptionalExtension, params};

pub const KINDS: &[&str] = &["videos", "books", "xxx"];
pub const TITLE_MAX: usize = 200;

pub fn create_collection(c: &Connection, owner: &str, kind: &str, title: &str) -> rusqlite::Result<String> {
    let id = crate::util::uuid();
    c.execute(
        "INSERT INTO media_collections (id, owner_id, kind, title, created_at) VALUES (?, ?, ?, ?, datetime('now'))",
        params![id, owner, kind, crate::util::take_chars(title, TITLE_MAX)],
    )?;
    Ok(id)
}

/// Append files (owned, not trashed) to a collection; how many were new.
pub fn add_to_collection(c: &Connection, collection_id: &str, owner: &str, file_ids: &[String]) -> rusqlite::Result<i64> {
    let mut pos: i64 =
        c.query_row("SELECT COALESCE(MAX(position), -1) FROM media_collection_items WHERE collection_id = ?", [collection_id], |r| {
            r.get(0)
        })?;
    let mut owned = c.prepare_cached("SELECT 1 FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL")?;
    let mut ins = c.prepare_cached(
        "INSERT OR IGNORE INTO media_collection_items (collection_id, file_id, position, added_at) VALUES (?, ?, ?, datetime('now'))",
    )?;
    let mut n = 0;
    for id in file_ids.iter().take(5000) {
        if owned.query_row([id, owner], |_| Ok(())).optional()?.is_some() && ins.execute(params![collection_id, id, pos + 1])? > 0 {
            pos += 1;
            n += 1;
        }
    }
    Ok(n)
}

pub fn add_to_playlist(c: &Connection, playlist_id: &str, file_id: &str) -> rusqlite::Result<()> {
    let pos: i64 =
        c.query_row("SELECT COALESCE(MAX(position), -1) FROM playlist_songs WHERE playlist_id = ?", [playlist_id], |r| r.get(0))?;
    c.execute(
        "INSERT OR IGNORE INTO playlist_songs (playlist_id, file_id, position) VALUES (?, ?, ?)",
        params![playlist_id, file_id, pos + 1],
    )?;
    Ok(())
}
