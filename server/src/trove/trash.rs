//! The trash. Deleting a file or folder only marks it (trashed_at). Everything inside a trashed folder
//! is marked too, with trash_root = that folder, so the whole tree comes back (or goes away) together.
//! Items are removed for good when the trash is emptied or after TRASH_DAYS. Callers run these in a
//! transaction (`db.tx`); the ones that remove for good answer with the files to purge, for
//! `storage::purge_files`.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::storage::FileRow;
use crate::db::{all, one};

pub fn trash_file(c: &Connection, file_id: &str, user_id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "UPDATE files SET trashed_at = datetime('now'), trash_root = NULL WHERE id = ? AND owner_id = ? AND trashed_at IS NULL",
        [file_id, user_id],
    )? > 0)
}

const TREE: &str = "WITH RECURSIVE tree(id) AS (
    SELECT ?1 UNION SELECT c.id FROM folders c JOIN tree t ON c.parent_id = t.id WHERE c.trashed_at IS NULL)";

pub fn trash_folder(c: &Connection, folder_id: &str, user_id: &str) -> rusqlite::Result<bool> {
    let f: Option<(String, Option<String>)> = c
        .query_row("SELECT id, system_key FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [folder_id, user_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let Some((id, None)) = f else { return Ok(false) };
    // files first: the tree walk only follows folders that aren't trashed yet
    c.execute(
        &format!(
            "{TREE} UPDATE files SET trashed_at = datetime('now'), trash_root = ?1
             WHERE folder_id IN (SELECT id FROM tree) AND owner_id = ?2 AND trashed_at IS NULL"
        ),
        params![id, user_id],
    )?;
    c.execute(
        &format!(
            "{TREE} UPDATE folders SET trashed_at = datetime('now'), trash_root = CASE WHEN id = ?1 THEN NULL ELSE ?1 END
             WHERE id IN (SELECT id FROM tree) AND owner_id = ?2"
        ),
        params![id, user_id],
    )?;
    Ok(true)
}

fn live_folder(c: &Connection, id: Option<&str>, user_id: &str) -> rusqlite::Result<bool> {
    let Some(id) = id else { return Ok(false) };
    Ok(c.query_row("SELECT 1 FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, user_id], |_| Ok(()))
        .optional()?
        .is_some())
}

pub fn restore_file(c: &Connection, file_id: &str, user_id: &str) -> rusqlite::Result<bool> {
    let f: Option<Option<String>> = c
        .query_row(
            "SELECT folder_id FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NOT NULL AND trash_root IS NULL",
            [file_id, user_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(folder) = f else { return Ok(false) };
    // back where it was, or to the top level if that folder is gone
    let folder = if live_folder(c, folder.as_deref(), user_id)? { folder } else { None };
    c.execute("UPDATE files SET trashed_at = NULL, trash_root = NULL, folder_id = ? WHERE id = ?", params![folder, file_id])?;
    Ok(true)
}

pub fn restore_folder(c: &Connection, folder_id: &str, user_id: &str) -> rusqlite::Result<bool> {
    let f: Option<Option<String>> = c
        .query_row(
            "SELECT parent_id FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NOT NULL AND trash_root IS NULL",
            [folder_id, user_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(parent) = f else { return Ok(false) };
    let parent = if live_folder(c, parent.as_deref(), user_id)? { parent } else { None };
    c.execute("UPDATE folders SET trashed_at = NULL, trash_root = NULL, parent_id = ? WHERE id = ?", params![parent, folder_id])?;
    c.execute("UPDATE folders SET trashed_at = NULL, trash_root = NULL WHERE trash_root = ? AND owner_id = ?", [folder_id, user_id])?;
    c.execute("UPDATE files SET trashed_at = NULL, trash_root = NULL WHERE trash_root = ? AND owner_id = ?", [folder_id, user_id])?;
    Ok(true)
}

fn files_of(c: &Connection, sql: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<FileRow>> {
    Ok(all(c, sql, p)?.iter().filter_map(FileRow::from_value).collect())
}

/// What a permanent delete takes: the files, and how many items (a folder counts as one).
pub type Purge = (Vec<FileRow>, i64);

/// Trashed items picked one by one. Folder rows go right away, their files are the caller's to purge.
pub fn take(c: &Connection, user_id: &str, folders: &[String], files: &[String]) -> rusqlite::Result<Purge> {
    let mut gone: Vec<FileRow> = Vec::new();
    let mut n = 0;
    for id in folders {
        n += i64::from(take_folder(c, id, user_id, &mut gone)?);
    }
    let mut seen: std::collections::HashSet<String> = gone.iter().map(|f| f.id.clone()).collect();
    for id in files.iter().filter(|id| !seen.contains(*id)).cloned().collect::<Vec<_>>() {
        let f = one(c, "SELECT * FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NOT NULL", [id.as_str(), user_id])?;
        // the same id twice in a request is one file
        if let Some(f) = f.as_ref().and_then(FileRow::from_value).filter(|f| seen.insert(f.id.clone())) {
            gone.push(f);
            n += 1;
        }
    }
    Ok((gone, n))
}

fn take_folder(c: &Connection, folder_id: &str, user_id: &str, gone: &mut Vec<FileRow>) -> rusqlite::Result<bool> {
    let found = c
        .query_row(
            "SELECT 1 FROM folders WHERE id = ? AND owner_id = ? AND trashed_at IS NOT NULL AND trash_root IS NULL",
            [folder_id, user_id],
            |_| Ok(()),
        )
        .optional()?;
    if found.is_none() {
        return Ok(false);
    }
    gone.extend(files_of(c, "SELECT * FROM files WHERE trash_root = ? AND owner_id = ?", [folder_id, user_id])?);
    c.execute("DELETE FROM folders WHERE (trash_root = ?1 OR id = ?1) AND owner_id = ?2", [folder_id, user_id])?;
    Ok(true)
}

pub fn list(c: &Connection, user_id: &str, days: i64) -> rusqlite::Result<Value> {
    let files = all(
        c,
        "SELECT f.id, f.filename, f.size_bytes, f.mime_type, f.is_encrypted, f.created_at, f.trashed_at, f.folder_id, d.name AS folder_name
         FROM files f LEFT JOIN folders d ON d.id = f.folder_id
         WHERE f.owner_id = ? AND f.trashed_at IS NOT NULL AND f.trash_root IS NULL ORDER BY f.trashed_at DESC",
        [user_id],
    )?;
    let folders = all(
        c,
        "SELECT d.id, d.name, d.trashed_at, d.parent_id,
           (SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE trash_root = d.id) AS size_bytes,
           (SELECT COUNT(*) FROM files WHERE trash_root = d.id) AS file_count
         FROM folders d WHERE d.owner_id = ? AND d.trashed_at IS NOT NULL AND d.trash_root IS NULL ORDER BY d.trashed_at DESC",
        [user_id],
    )?;
    let (bytes, n): (i64, i64) = c.query_row(
        "SELECT COALESCE(SUM(size_bytes), 0), COUNT(*) FROM files WHERE owner_id = ? AND trashed_at IS NOT NULL",
        [user_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(json!({ "files": files, "folders": folders, "total_bytes": bytes, "total_files": n, "days": days }))
}

/// The whole trash.
pub fn take_all(c: &Connection, user_id: &str) -> rusqlite::Result<Purge> {
    let n: i64 = c.query_row(
        "SELECT (SELECT COUNT(*) FROM folders WHERE owner_id = ?1 AND trashed_at IS NOT NULL AND trash_root IS NULL)
              + (SELECT COUNT(*) FROM files WHERE owner_id = ?1 AND trashed_at IS NOT NULL AND trash_root IS NULL)",
        [user_id],
        |r| r.get(0),
    )?;
    let gone = files_of(c, "SELECT * FROM files WHERE owner_id = ? AND trashed_at IS NOT NULL", [user_id])?;
    c.execute("DELETE FROM folders WHERE owner_id = ? AND trashed_at IS NOT NULL", [user_id])?;
    Ok((gone, n))
}

/// Everything (of every account) that has been in the trash longer than TRASH_DAYS.
pub fn take_expired(c: &Connection, trash_days: i64) -> rusqlite::Result<Purge> {
    let cutoff = format!("-{trash_days} days");
    let roots: Vec<(String, String)> = c
        .prepare(
            "SELECT id, owner_id FROM folders WHERE trashed_at IS NOT NULL AND trash_root IS NULL AND trashed_at < datetime('now', ?)",
        )?
        .query_map([&cutoff], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut gone = files_of(
        c,
        "SELECT * FROM files WHERE trashed_at IS NOT NULL AND trash_root IS NULL AND trashed_at < datetime('now', ?)",
        [&cutoff],
    )?;
    let mut n = i64::try_from(gone.len()).unwrap_or(0);
    for (id, owner) in roots {
        n += i64::from(take_folder(c, &id, &owner, &mut gone)?);
    }
    Ok((gone, n))
}
