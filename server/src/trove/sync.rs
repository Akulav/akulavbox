//! Sync for native apps: "what changed in my files since I last asked", and a status call that can
//! wait for a change (a long poll), so an app stays current without listing every folder again.
//!
//! **The changes log** (`trove.sync_log`) has one row per file and folder: the latest change to it, with
//! a sequence number that only grows. SQLite triggers on `files` and `folders` keep it, so every path
//! that writes them (uploads, moves, the trash, downloads, edits, purges, delete-user) is covered with no
//! code of its own. A deletion leaves a tombstone, swept after `TOMBSTONE_DAYS`.
//!
//! **The cursor** is `<epoch>.<seq>.<xxx>`: `epoch` is a random id made with the log, so a restored backup
//! or a rebuilt trove.db (whose log starts over) is noticed; `xxx` is whether the XXX section was shown,
//! since turning it on or off changes what the account sees. Any mismatch answers `reset: true` with the
//! full list from the start, as does a cursor older than a swept tombstone.
//!
//! The log is derived state: it is not in full backups, and it is rebuilt (from the tables) at start
//! when it is missing. That is why it is made here at start, like `trove.usage`, and not in a migration:
//! a restore swaps trove.db for one made from the backup, which has no log.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::auth::User;
use crate::db::scalar;
use crate::error::AppResult;
use crate::http::Query;
use crate::state::AppState;

/// Tombstones (deleted items) are kept this long; a cursor older than that starts over.
const TOMBSTONE_DAYS: i64 = 90;
/// Most changes in one answer; `more: true` says ask again with the new cursor.
const LIMIT_MAX: i64 = 1000;
/// The longest a status call waits for a change.
pub const WAIT_MAX_SECS: u64 = 30;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS trove.sync_log (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  owner_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  item_id TEXT NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  at INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS trove.idx_sync_log_item ON sync_log(kind, item_id);
CREATE INDEX IF NOT EXISTS trove.idx_sync_log_owner ON sync_log(owner_id, seq);
CREATE TABLE IF NOT EXISTS trove.sync_meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);
";

/// One trigger body: the item's old row goes, a new one (a new seq) comes. DELETE + INSERT rather than
/// INSERT OR REPLACE: an outer statement's conflict clause (INSERT OR IGNORE INTO files) would override
/// the trigger's own.
fn log_sql(kind: &str, row: &str, deleted: u8) -> String {
    format!(
        "DELETE FROM sync_log WHERE kind = '{kind}' AND item_id = {row}.id;
         INSERT INTO sync_log (owner_id, kind, item_id, deleted, at) VALUES ({row}.owner_id, '{kind}', {row}.id, {deleted}, CAST(strftime('%s', 'now') AS INTEGER));"
    )
}

fn triggers() -> String {
    let mut out = String::new();
    // the columns an app shows or that change the contents (iv_hex: a trim or an edit replaced them)
    for (table, kind, cols) in [
        ("files", "file", "folder_id, filename, size_bytes, mime_type, is_encrypted, public_hash, trashed_at, iv_hex"),
        ("folders", "folder", "name, parent_id, trashed_at, system_key"),
    ] {
        out.push_str(&format!(
            "CREATE TRIGGER IF NOT EXISTS trove.sync_{table}_ins AFTER INSERT ON {table} BEGIN {} END;
             CREATE TRIGGER IF NOT EXISTS trove.sync_{table}_upd AFTER UPDATE OF {cols} ON {table} BEGIN {} END;
             CREATE TRIGGER IF NOT EXISTS trove.sync_{table}_del AFTER DELETE ON {table} BEGIN {} END;\n",
            log_sql(kind, "NEW", 0),
            log_sql(kind, "NEW", 0),
            log_sql(kind, "OLD", 1),
        ));
    }
    out
}

/// Make the log and its triggers when they are missing; a new log starts a new epoch, filled from the
/// files and folders there are. Runs at start, after Trove's tables are in trove.db.
pub fn ensure(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(SCHEMA)?;
    let has_epoch = scalar::<String>(c, "SELECT v FROM trove.sync_meta WHERE k = 'epoch'", [])?.is_some();
    if !has_epoch {
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(
            "DELETE FROM trove.sync_log;
             INSERT INTO trove.sync_log (owner_id, kind, item_id, deleted, at)
               SELECT owner_id, 'folder', id, 0, CAST(strftime('%s', 'now') AS INTEGER) FROM trove.folders;
             INSERT INTO trove.sync_log (owner_id, kind, item_id, deleted, at)
               SELECT owner_id, 'file', id, 0, CAST(strftime('%s', 'now') AS INTEGER) FROM trove.files;",
        )?;
        tx.execute("INSERT OR REPLACE INTO trove.sync_meta (k, v) VALUES ('epoch', ?)", [crate::util::random_hex(6)])?;
        tx.execute("INSERT OR REPLACE INTO trove.sync_meta (k, v) VALUES ('pruned', '0')", [])?;
        tx.commit()?;
    }
    c.execute_batch(&triggers())
}

/// Forget the log (Trove's tables were replaced): the next `ensure` starts a new epoch.
pub fn reset(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("DROP TABLE IF EXISTS trove.sync_log; DROP TABLE IF EXISTS trove.sync_meta;")
}

/// The hourly sweep: tombstones older than TOMBSTONE_DAYS; cursors from before them start over.
pub fn prune(c: &Connection) -> rusqlite::Result<()> {
    let cutoff = crate::util::now_secs() - TOMBSTONE_DAYS * 86_400;
    let top: Option<i64> = scalar(c, "SELECT MAX(seq) FROM sync_log WHERE deleted = 1 AND at < ?", [cutoff])?.flatten();
    if let Some(top) = top {
        c.execute("DELETE FROM sync_log WHERE deleted = 1 AND at < ?", [cutoff])?;
        c.execute("UPDATE sync_meta SET v = MAX(CAST(v AS INTEGER), ?) WHERE k = 'pruned'", [top])?;
    }
    Ok(())
}

/// Wakes the status calls that wait: rung by SQLite's update hook when Trove's files, folders or
/// download queue change, and on any change in Tick.
#[derive(Default)]
pub struct Bell {
    notify: Notify,
    rings: AtomicU64,
}

impl Bell {
    pub fn ring(&self) {
        self.rings.fetch_add(1, Ordering::Relaxed);
        self.notify.notify_waiters();
    }
}

/// Listen for changes on both databases (called once at start).
pub fn listen(state: &AppState) {
    let bell = std::sync::Arc::clone(&state.bell);
    let main = state.db.lock().update_hook(Some(move |_: rusqlite::hooks::Action, db: &str, table: &str, _: i64| {
        if db == "trove" && matches!(table, "files" | "folders" | "downloads") {
            bell.ring();
        }
    }));
    let bell = std::sync::Arc::clone(&state.bell);
    let tasks = state.tasks.lock().update_hook(Some(move |_: rusqlite::hooks::Action, _: &str, _: &str, _: i64| bell.ring()));
    if main.is_err() || tasks.is_err() {
        // status calls still answer; they just wait out their time instead of waking at once
        tracing::warn!("couldn’t listen for database changes: /api/sync/status won’t wake early");
    }
}

struct Cursor {
    seq: i64,
    fresh: bool,
}

/// Read a cursor against the current epoch and XXX setting: None when the app must start over.
fn read_cursor(raw: Option<&str>, epoch: &str, xxx: bool, pruned: i64) -> Option<Cursor> {
    let raw = raw?;
    let mut parts = raw.split('.');
    let (e, seq, x) = (parts.next()?, parts.next()?.parse::<i64>().ok()?, parts.next()?);
    (e == epoch && x == if xxx { "1" } else { "0" } && seq >= pruned && parts.next().is_none()).then_some(Cursor { seq, fresh: false })
}

fn make_cursor(epoch: &str, seq: i64, xxx: bool) -> String {
    format!("{epoch}.{seq}.{}", if xxx { 1 } else { 0 })
}

fn meta(c: &Connection, k: &str) -> rusqlite::Result<String> {
    Ok(scalar::<String>(c, "SELECT v FROM sync_meta WHERE k = ?", [k])?.unwrap_or_default())
}

const FILE_COLS: &str = "f.id, f.folder_id, f.filename, f.size_bytes, f.mime_type, f.created_at, f.public_hash, f.trashed_at, f.iv_hex,
  m.width, m.height, m.duration, m.title, d.system_key AS folder_key";

fn file_json(c: &Connection, id: &str, owner: &str, hidden: &[&str]) -> rusqlite::Result<Option<Value>> {
    let row = c
        .prepare_cached(&format!(
            "SELECT {FILE_COLS} FROM files f LEFT JOIN media_meta m ON m.file_id = f.id LEFT JOIN folders d ON d.id = f.folder_id
             WHERE f.id = ? AND f.owner_id = ?"
        ))?
        .query_row([id, owner], |r| {
            let trashed = r.get::<_, Option<String>>(7)?.is_some();
            let key: Option<String> = r.get(13)?;
            let hash: Option<String> = r.get(6)?;
            let iv: Option<String> = r.get(8)?;
            Ok((
                trashed || key.as_deref().is_some_and(|k| hidden.contains(&k)),
                json!({
                    "id": r.get::<_, String>(0)?, "folder_id": r.get::<_, Option<String>>(1)?, "filename": r.get::<_, String>(2)?,
                    "size_bytes": r.get::<_, i64>(3)?, "mime_type": r.get::<_, Option<String>>(4)?, "created_at": r.get::<_, Option<String>>(5)?,
                    "shared_url": hash.map(|h| format!("/shared/{h}")),
                    // changes when the contents do (a trim, an edit): the app's cache key
                    "version": iv.map(|v| v.chars().take(12).collect::<String>()),
                    "width": r.get::<_, Option<i64>>(9)?, "height": r.get::<_, Option<i64>>(10)?,
                    "duration": r.get::<_, Option<f64>>(11)?, "title": r.get::<_, Option<String>>(12)?,
                }),
            ))
        })
        .optional()?;
    Ok(row.and_then(|(gone, v)| (!gone).then_some(v)))
}

fn folder_json(c: &Connection, id: &str, owner: &str, hidden: &[&str]) -> rusqlite::Result<Option<Value>> {
    let row = c
        .prepare_cached("SELECT id, name, parent_id, system_key, trashed_at FROM folders WHERE id = ? AND owner_id = ?")?
        .query_row([id, owner], |r| {
            let key: Option<String> = r.get(3)?;
            let gone = r.get::<_, Option<String>>(4)?.is_some() || key.as_deref().is_some_and(|k| hidden.contains(&k));
            Ok((
                gone,
                json!({
                    "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "parent_id": r.get::<_, Option<String>>(2)?,
                    "system_key": key,
                }),
            ))
        })
        .optional()?;
    Ok(row.and_then(|(gone, v)| (!gone).then_some(v)))
}

/// GET /api/sync/changes?cursor=&limit=: my files and folders changed since the cursor (all of them
/// without one), the ones deleted, trashed or hidden since, and the cursor to ask with next time.
pub async fn changes(State(state): State<AppState>, User(u): User, q: Query) -> AppResult<Json<Value>> {
    let cursor = q.get("cursor").map(str::to_owned);
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(500).clamp(1, LIMIT_MAX);
    let out = state
        .db
        .call(move |c| {
            let (epoch, pruned) = (meta(c, "epoch")?, meta(c, "pruned")?.parse::<i64>().unwrap_or(0));
            let xxx = crate::trove::library::shows_xxx(c, &u.id);
            let hidden = crate::trove::library::hidden_keys(c, &u.id);
            let asked = cursor.is_some();
            let from = read_cursor(cursor.as_deref(), &epoch, xxx, pruned).unwrap_or(Cursor { seq: 0, fresh: true });
            let rows: Vec<(i64, String, String, bool)> = c
                .prepare_cached(
                    "SELECT seq, kind, item_id, deleted FROM sync_log WHERE owner_id = ?1 AND seq > ?2 AND (?2 > 0 OR deleted = 0)
                     ORDER BY seq LIMIT ?3",
                )?
                .query_map(params![u.id, from.seq, limit + 1], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)))?
                .collect::<rusqlite::Result<_>>()?;
            let more = rows.len() as i64 > limit;
            let rows = &rows[..rows.len().min(limit as usize)];
            let top: i64 = if more {
                rows.last().map_or(from.seq, |r| r.0)
            } else {
                // nothing more: the newest seq of all, so the next call starts after every change so far
                scalar::<i64>(c, "SELECT COALESCE(MAX(seq), 0) FROM sync_log", [])?.unwrap_or(0).max(from.seq)
            };
            let (mut files, mut folders, mut gone_files, mut gone_folders) = (vec![], vec![], vec![], vec![]);
            for (_, kind, id, deleted) in rows {
                let is_file = kind == "file";
                let current = if *deleted {
                    None
                } else if is_file {
                    file_json(c, id, &u.id, &hidden)?
                } else {
                    folder_json(c, id, &u.id, &hidden)?
                };
                match (current, is_file) {
                    (Some(v), true) => files.push(v),
                    (Some(v), false) => folders.push(v),
                    (None, _) if from.seq == 0 => {}
                    (None, true) => gone_files.push(json!(id)),
                    (None, false) => gone_folders.push(json!(id)),
                }
            }
            Ok(json!({
                "cursor": make_cursor(&epoch, top, xxx),
                "reset": asked && from.fresh,
                "more": more,
                "folders": folders,
                "files": files,
                "deleted": { "folders": gone_folders, "files": gone_files },
            }))
        })
        .await?;
    Ok(Json(out))
}

/// What the status call reports, and a short fingerprint of it.
fn status_of(c: &Connection, uid: &str) -> rusqlite::Result<Value> {
    let space = crate::apps::space(c, uid)?;
    let seq: i64 = scalar(c, "SELECT COALESCE(MAX(seq), 0) FROM sync_log WHERE owner_id = ?", [uid])?.unwrap_or(0);
    let mut active = 0;
    let (mut done, mut failed) = (0, 0);
    let mut st = c.prepare_cached("SELECT status, COUNT(*) FROM downloads WHERE owner_id = ? GROUP BY status")?;
    for r in st.query_map([uid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (status, n) = r?;
        match status.as_str() {
            "done" => done += n,
            "error" => failed += n,
            s if crate::trove::downloader::ACTIVE.contains(&s) => active += n,
            _ => {}
        }
    }
    Ok(json!({
        "files_seq": seq,
        "storage": space.map(|s| json!({ "used_bytes": s.used_bytes, "quota_bytes": s.quota_bytes })),
        "downloads": { "active": active, "done": done, "failed": failed },
    }))
}

fn fingerprint(v: &Value) -> String {
    crate::util::b64url(&Sha256::digest(v.to_string().as_bytes()))[..16].to_owned()
}

/// GET /api/sync/status?state=&wait=: a small summary (files changed, storage, link downloads, open
/// tasks) and its `state`. With the `state` of an earlier answer and `wait` (seconds, at most 30) it
/// answers as soon as something changes, or when the time is up with `changed: false`: a long poll, so
/// an app in the foreground hears of changes at once without asking every few seconds.
pub async fn status(State(state): State<AppState>, User(u): User, q: Query) -> AppResult<Json<Value>> {
    let known = q.get("state").map(str::to_owned);
    let wait = q.get("wait").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).min(WAIT_MAX_SECS);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait);
    loop {
        // listen before looking, so a change in between still wakes this call
        let rung = state.bell.notify.notified();
        tokio::pin!(rung);
        rung.as_mut().enable();
        let uid = u.id.clone();
        let mut v = state.db.call(move |c| Ok(status_of(c, &uid)?)).await?;
        let uid = u.id.clone();
        let open = state.tasks.call(move |c| Ok(crate::tasks::store::open_count(c, &uid))).await.unwrap_or(0);
        v["tasks"] = json!({ "open": open });
        let fp = fingerprint(&v);
        let changed = known.as_deref() != Some(fp.as_str());
        if changed || wait == 0 || tokio::time::Instant::now() >= deadline {
            v["state"] = json!(fp);
            v["changed"] = json!(changed);
            v["version"] = json!(crate::VERSION);
            return Ok(Json(v));
        }
        if tokio::time::timeout_at(deadline, rung).await.is_err() {
            v["state"] = json!(fp);
            v["changed"] = json!(false);
            v["version"] = json!(crate::VERSION);
            return Ok(Json(v));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "ATTACH DATABASE ':memory:' AS trove;
             CREATE TABLE trove.folders (id TEXT PRIMARY KEY, owner_id TEXT, name TEXT, parent_id TEXT, system_key TEXT, trashed_at TEXT);
             CREATE TABLE trove.files (id TEXT PRIMARY KEY, owner_id TEXT, folder_id TEXT, filename TEXT, size_bytes INTEGER, mime_type TEXT,
               is_encrypted INTEGER, public_hash TEXT, trashed_at TEXT, iv_hex TEXT, created_at TEXT);
             INSERT INTO trove.files (id, owner_id, filename, size_bytes) VALUES ('old', 'u', 'a.txt', 1);",
        )
        .unwrap();
        c
    }

    #[test]
    fn the_log_follows_every_write() {
        let c = db();
        ensure(&c).unwrap();
        ensure(&c).unwrap(); // idempotent
        let seq = |id: &str| scalar::<i64>(&c, "SELECT seq FROM sync_log WHERE item_id = ?", [id]).unwrap();
        let first = seq("old").unwrap();
        c.execute("INSERT OR IGNORE INTO files (id, owner_id, filename, size_bytes) VALUES ('new', 'u', 'b.txt', 2)", []).unwrap();
        assert!(seq("new").unwrap() > first);
        c.execute("UPDATE files SET filename = 'c.txt' WHERE id = 'old'", []).unwrap();
        let renamed = seq("old").unwrap();
        assert!(renamed > seq("new").unwrap());
        // a column apps don't see changes nothing
        c.execute("UPDATE files SET created_at = 'x' WHERE id = 'old'", []).unwrap();
        assert_eq!(seq("old").unwrap(), renamed);
        c.execute("DELETE FROM files WHERE id = 'new'", []).unwrap();
        let tomb: i64 = scalar(&c, "SELECT deleted FROM sync_log WHERE item_id = 'new'", []).unwrap().unwrap();
        assert_eq!(tomb, 1);
        assert_eq!(scalar::<i64>(&c, "SELECT COUNT(*) FROM sync_log", []).unwrap().unwrap(), 2);
    }

    #[test]
    fn cursors() {
        assert!(read_cursor(Some("abc.5.0"), "abc", false, 0).is_some());
        assert!(read_cursor(Some("abc.5.0"), "abd", false, 0).is_none());
        assert!(read_cursor(Some("abc.5.0"), "abc", true, 0).is_none());
        assert!(read_cursor(Some("abc.5.0"), "abc", false, 9).is_none());
        assert!(read_cursor(Some("junk"), "abc", false, 0).is_none());
        assert_eq!(make_cursor("abc", 7, true), "abc.7.1");
    }
}
