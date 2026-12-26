//! System ("locked") folders. Each section stores its uploads in its own folder, and the images that
//! only serve that section (artwork, covers) sit inside it:
//!
//!   Photos            Music              Videos            Books
//!                       └ Artwork          └ Covers          └ Covers
//!
//! They can't be renamed, moved or deleted, you can't add your own sub-folders, and each only accepts
//! files of the matching type.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::error::{AppError, AppResult};

pub struct SystemFolder {
    pub key: &'static str,
    pub name: &'static str,
    pub section: &'static str,
    pub accepts: &'static str,
    pub parent: Option<&'static str>,
    pub legacy: &'static [&'static str],
    pub role: Option<&'static str>,
    pub opt_in: bool,
    /// Never adopted by name: a user's own "XXX" folder may hold anything.
    pub no_adopt: bool,
}

const fn f(key: &'static str, name: &'static str, section: &'static str, accepts: &'static str) -> SystemFolder {
    SystemFolder { key, name, section, accepts, parent: None, legacy: &[], role: None, opt_in: false, no_adopt: false }
}

pub const SYSTEM: &[SystemFolder] = &[
    SystemFolder { legacy: &["Gallery Uploads"], ..f("gallery", "Photos", "Photos", "image") },
    SystemFolder { legacy: &["Music Library"], ..f("music", "Music", "Music", "audio") },
    SystemFolder {
        parent: Some("music"),
        legacy: &["Music Art"],
        role: Some("Song and playlist artwork"),
        ..f("music_art", "Artwork", "Music", "image")
    },
    f("videos", "Videos", "Videos", "video"),
    SystemFolder { parent: Some("videos"), role: Some("Video cover images"), ..f("video_covers", "Covers", "Videos", "image") },
    f("books", "Books", "Books", "book"),
    SystemFolder { parent: Some("books"), role: Some("Book cover images"), ..f("book_covers", "Covers", "Books", "image") },
    // opt-in (users.show_xxx)
    SystemFolder { opt_in: true, no_adopt: true, ..f("xxx", "XXX", "XXX", "video") },
    SystemFolder { parent: Some("xxx"), opt_in: true, role: Some("XXX cover images"), ..f("xxx_covers", "Covers", "XXX", "image") },
];

pub fn system(key: &str) -> Option<&'static SystemFolder> {
    SYSTEM.iter().find(|s| s.key == key)
}

/// Covers and artwork are managed by their section, so Files doesn't show them.
pub fn hidden() -> Vec<&'static str> {
    SYSTEM.iter().filter(|s| s.parent.is_some()).map(|s| s.key).collect()
}

pub fn shows_xxx(c: &Connection, user_id: &str) -> bool {
    crate::db::scalar::<i64>(c, "SELECT show_xxx FROM users WHERE id = ?", [user_id]).ok().flatten().unwrap_or(0) != 0
}

/// System folders Files, search and the Move picker leave out for this account.
pub fn hidden_keys(c: &Connection, user_id: &str) -> Vec<&'static str> {
    let mut keys = hidden();
    if !shows_xxx(c, user_id) {
        for s in SYSTEM.iter().filter(|s| s.opt_in) {
            if !keys.contains(&s.key) {
                keys.push(s.key);
            }
        }
    }
    keys
}

/// `('a', 'b')` for an SQL IN list of known keys (never user input).
pub fn sql_list(keys: &[&str]) -> String {
    format!("({})", keys.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(", "))
}

pub fn hidden_sql(c: &Connection, user_id: &str) -> String {
    sql_list(&hidden_keys(c, user_id))
}

const BOOK_EXT: &[&str] = &["pdf", "epub", "mobi", "azw", "azw3", "djvu", "fb2", "cbz", "cbr", "txt"];
const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp", "heic", "heif", "svg", "tif", "tiff"];
const AUDIO_EXT: &[&str] = &["mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac", "weba", "wma", "aiff"];
const VIDEO_EXT: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv", "avi", "ogv", "wmv", "flv", "3gp", "ts"];

pub fn category_of(filename: &str, mime: &str) -> &'static str {
    let ext = super::mime::ext_of(filename);
    let m = mime.to_lowercase();
    let has = |list: &[&str]| list.contains(&ext.as_str());
    if has(BOOK_EXT) || m == "application/pdf" || m == "application/epub+zip" {
        "book"
    } else if has(IMAGE_EXT) || m.starts_with("image/") {
        "image"
    } else if has(AUDIO_EXT) || m.starts_with("audio/") {
        "audio"
    } else if has(VIDEO_EXT) || m.starts_with("video/") {
        "video"
    } else {
        "other"
    }
}

/// The account's system folder `key`, made (and put back in place) when needed.
pub fn ensure_system_folder(c: &Connection, user_id: &str, key: &str) -> AppResult<String> {
    let def = system(key).ok_or_else(|| AppError::bad("Unknown system folder"))?;
    let parent = match def.parent {
        Some(p) => Some(ensure_system_folder(c, user_id, p)?),
        None => None,
    };
    let row: Option<(String, Option<String>, Option<String>)> = c
        .prepare_cached("SELECT id, parent_id, trashed_at FROM folders WHERE owner_id = ? AND system_key = ?")?
        .query_row([user_id, key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    if let Some((id, parent_id, trashed)) = row {
        // keep it where it belongs (older versions put everything at the top level)
        if parent_id != parent {
            c.execute("UPDATE folders SET parent_id = ? WHERE id = ?", params![parent, id])?;
        }
        // locked folders can't be trashed; heal anything an older build may have done
        if trashed.is_some() {
            c.execute("UPDATE folders SET trashed_at = NULL, trash_root = NULL WHERE id = ?", [&id])?;
        }
        return Ok(id);
    }
    let id = crate::util::uuid();
    c.execute(
        "INSERT INTO folders (id, owner_id, parent_id, name, system_key) VALUES (?, ?, ?, ?, ?)",
        params![id, user_id, parent, def.name, key],
    )?;
    Ok(id)
}

/// One-time tidy-up of folders made by older versions (safe to run at every start):
///  - adopt "Gallery Uploads", "Music Library", "Music Art" by name
///  - give them their new names and nest Artwork inside Music
///  - split the old shared "Covers" folder into Videos/Covers and Books/Covers
pub fn migrate_layout(c: &Connection) -> AppResult<()> {
    c.execute_batch("BEGIN")?;
    let r = (|| -> AppResult<()> {
        for def in SYSTEM.iter().filter(|d| !d.no_adopt) {
            let names: Vec<&str> = if def.parent.is_some() {
                def.legacy.to_vec()
            } else {
                std::iter::once(def.name).chain(def.legacy.iter().copied()).collect()
            };
            for legacy in names {
                let rows = crate::db::all(
                    c,
                    "SELECT id, owner_id FROM folders WHERE name = ? AND parent_id IS NULL AND system_key IS NULL AND trashed_at IS NULL",
                    [legacy],
                )?;
                for r in rows {
                    let (id, owner) = (crate::js::string(r.get("id")), crate::js::string(r.get("owner_id")));
                    let taken = c
                        .query_row("SELECT 1 FROM folders WHERE owner_id = ? AND system_key = ?", [&owner, def.key], |_| Ok(()))
                        .optional()?;
                    if taken.is_none() {
                        c.execute("UPDATE folders SET system_key = ? WHERE id = ?", [def.key, &id])?;
                    }
                }
            }
        }
        for def in SYSTEM {
            for f in crate::db::all(c, "SELECT id, owner_id, name FROM folders WHERE system_key = ?", [def.key])? {
                let id = crate::js::string(f.get("id"));
                if f["name"].as_str() != Some(def.name) {
                    c.execute("UPDATE folders SET name = ? WHERE id = ?", [def.name, &id])?;
                }
                if def.parent.is_some() {
                    ensure_system_folder(c, &crate::js::string(f.get("owner_id")), def.key)?;
                }
            }
        }
        for old in crate::db::all(c, "SELECT id, owner_id FROM folders WHERE system_key = 'covers'", [])? {
            let (oid, owner) = (crate::js::string(old.get("id")), crate::js::string(old.get("owner_id")));
            for cover in crate::db::all(c, "SELECT id FROM files WHERE folder_id = ?", [&oid])? {
                let cid = crate::js::string(cover.get("id"));
                // put each cover next to the section of the item that uses it
                let user: Option<Option<String>> = c
                    .query_row(
                        "SELECT d.system_key FROM media_meta m JOIN files f ON f.id = m.file_id LEFT JOIN folders d ON d.id = f.folder_id
                         WHERE m.thumb_file_id = ? LIMIT 1",
                        [&cid],
                        |r| r.get(0),
                    )
                    .optional()?;
                let key = if user.flatten().as_deref() == Some("books") { "book_covers" } else { "video_covers" };
                let target = ensure_system_folder(c, &owner, key)?;
                c.execute("UPDATE files SET folder_id = ? WHERE id = ?", [&target, &cid])?;
            }
            let left: i64 = c.query_row(
                "SELECT (SELECT count(*) FROM files WHERE folder_id = ?1) + (SELECT count(*) FROM folders WHERE parent_id = ?1)",
                [&oid],
                |r| r.get(0),
            )?;
            if left == 0 {
                c.execute("DELETE FROM folders WHERE id = ?", [&oid])?;
            } else {
                c.execute("UPDATE folders SET system_key = NULL, name = 'Old covers' WHERE id = ?", [&oid])?;
            }
        }
        Ok(())
    })();
    match r {
        Ok(()) => {
            c.execute_batch("COMMIT")?;
            Ok(())
        }
        Err(e) => {
            let _ = c.execute_batch("ROLLBACK");
            tracing::error!("[library] folder migration failed: {}", e.message);
            Ok(())
        }
    }
}

pub fn system_key_of(c: &Connection, folder_id: Option<&str>) -> rusqlite::Result<Option<String>> {
    let Some(id) = folder_id.filter(|s| !s.is_empty()) else { return Ok(None) };
    Ok(c.prepare_cached("SELECT system_key FROM folders WHERE id = ?")?.query_row([id], |r| r.get(0)).optional()?.flatten())
}

/// Can a file with this name and type live in the given system folder?
pub fn accepts(key: &str, filename: &str, mime: &str) -> bool {
    system(key).is_none_or(|d| category_of(filename, mime) == d.accepts)
}

pub fn reject_message(key: &str) -> String {
    let Some(d) = system(key) else { return String::new() };
    let what = match d.accepts {
        "image" => "images",
        "audio" => "audio files",
        "video" => "videos",
        _ => "books (PDF, EPUB…)",
    };
    format!("“{}” only holds {what}. It’s managed by the {} section.", d.name, d.section)
}

/// A JSON list stored as text (participants, tags), as an array.
pub fn parse_list(v: Option<&Value>) -> Vec<Value> {
    v.and_then(Value::as_str)
        .and_then(|s| serde_json::from_str::<Value>(if s.is_empty() { "[]" } else { s }).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// A media_meta row with its lists parsed.
pub fn with_meta(mut row: Value) -> Value {
    if let Some(o) = row.as_object_mut() {
        for k in ["participants", "tags"] {
            let list = parse_list(o.get(k));
            o.insert(k.into(), Value::Array(list));
        }
    }
    row
}

/// Columns to select (alias m) for any list joined with media_meta.
pub const META_COLS: &str = "m.title, m.participants, m.tags, m.details, m.date, m.series, m.rating, m.duration, m.thumb_file_id, m.progress, m.updated_at AS meta_updated_at, m.width, m.height, m.video_codec, m.source_url, m.creator_url";

pub fn meta_of(c: &Connection, file_id: &str) -> rusqlite::Result<Option<Value>> {
    Ok(crate::db::one(c, "SELECT * FROM media_meta WHERE file_id = ?", [file_id])?.map(with_meta))
}

/// Insert a media_meta row from (column, value) pairs (column names are ours, never input).
pub fn insert_meta(c: &Connection, fields: &[(&str, Value)]) -> rusqlite::Result<()> {
    let cols: Vec<&str> = fields.iter().map(|(k, _)| *k).collect();
    let sql =
        format!("INSERT INTO media_meta ({}, updated_at) VALUES ({}, datetime('now'))", cols.join(", "), crate::db::marks(cols.len()));
    let args: Vec<rusqlite::types::Value> = fields.iter().map(|(_, v)| sql_value(v)).collect();
    c.execute(&sql, rusqlite::params_from_iter(args))?;
    Ok(())
}

pub fn sql_value(v: &Value) -> rusqlite::types::Value {
    use rusqlite::types::Value as S;
    match v {
        Value::Null => S::Null,
        Value::Bool(b) => S::Integer(i64::from(*b)),
        Value::Number(n) => n.as_i64().map_or_else(|| S::Real(n.as_f64().unwrap_or(0.0)), S::Integer),
        Value::String(s) => S::Text(s.clone()),
        other => S::Text(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        assert_eq!(category_of("a.EPUB", ""), "book");
        assert_eq!(category_of("a.bin", "video/mp4"), "video");
        assert_eq!(category_of("a.bin", ""), "other");
        assert!(accepts("music", "a.mp3", "audio/mpeg"));
        assert!(!accepts("music", "a.jpg", ""));
    }
}
