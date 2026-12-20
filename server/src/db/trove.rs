//! Trove's database: DATA_DIR/box/trove.db, ATTACHed to the server's connection as the schema `trove`.
//! Until 5.1 Trove's tables lived in akulavbox.db.
//!
//! Moving the tables (`move_in`) is safe to interrupt: as long as akulavbox.db still has them, they are
//! the real copy. They are copied into trove.db in one transaction (replacing whatever an interrupted
//! earlier attempt left there), and only then dropped from akulavbox.db in a second one. Restored
//! backups (whose akulavbox.db carries Trove's tables again, see `merge_for_backup`) go the same way.
//!
//! Trove's storage counter lives here too: usage(user_id, bytes), what used to be users.used_bytes.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, params};

use super::{has_table, quote_path, scalar};

pub const TABLES: &[&str] = &[
    "files",
    "folders",
    "albums",
    "album_images",
    "collections",
    "playlists",
    "playlist_songs",
    "song_covers",
    "media_meta",
    "media_collections",
    "media_collection_items",
    "downloads",
];
const USAGE: &str = "CREATE TABLE IF NOT EXISTS trove.usage (user_id TEXT PRIMARY KEY, bytes INTEGER NOT NULL DEFAULT 0)";

/// ATTACH trove.db (created when missing) as "trove", with the same settings as the main file.
pub fn attach(c: &Connection, file: &Path, wal: bool) -> rusqlite::Result<()> {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    c.execute_batch(&format!("ATTACH DATABASE {} AS trove", quote_path(file)))?;
    if wal {
        c.query_row("PRAGMA trove.journal_mode = WAL", [], |_| Ok(()))?;
    }
    c.execute_batch("PRAGMA trove.synchronous = NORMAL")
}

// A foreign key can't point into another database file, so the ones to users(id) go (SQLite would
// look for trove.users); delete-user removes Trove's rows itself. The ones between Trove's tables stay.
static USERS_FK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i),\s*FOREIGN KEY\s*\(\s*\w+\s*\)\s*REFERENCES\s+["`]?users["`]?\s*\(\s*id\s*\)(\s+ON\s+(DELETE|UPDATE)\s+(SET\s+NULL|SET\s+DEFAULT|NO\s+ACTION|\w+))*"#).expect("valid regex")
});
static CREATE_TABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)^CREATE TABLE (IF NOT EXISTS )?["`\[]?(\w+)["`\]]?"#).expect("valid regex"));
static CREATE_INDEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)^CREATE (UNIQUE )?INDEX (IF NOT EXISTS )?["`\[]?(\w+)["`\]]?"#).expect("valid regex"));

/// "CREATE TABLE name …" / "CREATE INDEX name …" rewritten into the trove schema.
fn to_trove(sql: &str) -> String {
    let s = USERS_FK.replace_all(sql, "");
    let s = CREATE_TABLE.replace(&s, |c: &regex::Captures<'_>| format!("CREATE TABLE trove.\"{}\"", &c[2]));
    let s = CREATE_INDEX
        .replace(&s, |c: &regex::Captures<'_>| format!("CREATE {}INDEX trove.\"{}\"", c.get(1).map_or("", |m| m.as_str()), &c[3]));
    s.into_owned()
}

/// Run `f` in a transaction; any error rolls it back.
fn in_transaction(c: &Connection, f: impl FnOnce() -> rusqlite::Result<()>) -> rusqlite::Result<()> {
    c.execute_batch("BEGIN")?;
    match f() {
        Ok(()) => c.execute_batch("COMMIT"),
        Err(e) => {
            let _ = c.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// Run `f` with foreign keys off (copying tables one by one would trip over a table that references
/// one not copied yet). The setting only changes outside a transaction; it is put back as it was.
fn without_foreign_keys<T>(c: &Connection, f: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    let was: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    c.execute_batch("PRAGMA foreign_keys = OFF")?;
    let r = f();
    c.execute_batch(&format!("PRAGMA foreign_keys = {}", if was != 0 { "ON" } else { "OFF" }))?;
    r
}

fn sql_of(c: &Connection, kind: &str, name: &str) -> rusqlite::Result<Vec<String>> {
    let col = if kind == "table" { "name" } else { "tbl_name" };
    let mut stmt = c.prepare(&format!("SELECT sql FROM main.sqlite_master WHERE type = '{kind}' AND {col} = ? AND sql IS NOT NULL"))?;
    let rows = stmt.query_map([name], |r| r.get::<_, String>(0))?;
    rows.collect()
}

/// 1. Trove's tables (with their indexes) and its counter into trove.db, replacing a half-done copy.
fn copy_to_trove(c: &Connection, tables: &[&str]) -> rusqlite::Result<()> {
    in_transaction(c, || {
        for t in tables {
            c.execute_batch(&format!("DROP TABLE IF EXISTS trove.\"{t}\""))?;
        }
        for t in tables {
            if let Some(sql) = sql_of(c, "table", t)?.first() {
                c.execute_batch(&to_trove(sql))?;
            }
        }
        for t in tables {
            c.execute_batch(&format!("INSERT INTO trove.\"{t}\" SELECT * FROM main.\"{t}\""))?;
        }
        for t in tables {
            for sql in sql_of(c, "index", t)? {
                c.execute_batch(&to_trove(&sql))?;
            }
        }
        c.execute_batch("DROP TABLE IF EXISTS trove.usage")?;
        c.execute_batch(USAGE)?;
        c.execute_batch("INSERT INTO trove.usage (user_id, bytes) SELECT id, MAX(0, COALESCE(used_bytes, 0)) FROM main.users")
    })
}

/// Move Trove's tables from akulavbox.db into trove.db when akulavbox.db has them: a first start on
/// 5.1, a fresh install, or a restored backup.
pub fn move_in(c: &Connection, backups_dir: &Path) -> anyhow::Result<()> {
    let mut tables = Vec::new();
    for t in TABLES {
        if has_table(c, "main", t)? {
            tables.push(*t);
        }
    }
    if tables.is_empty() {
        c.execute_batch(USAGE)?;
        return Ok(());
    }
    let has_data = has_table(c, "main", "users")? && scalar::<i64>(c, "SELECT COUNT(*) FROM main.users", [])?.unwrap_or(0) > 0;
    let snapshot = if has_data {
        std::fs::create_dir_all(backups_dir)?;
        let file = backups_dir.join(format!("akulavbox-before-trove-db-v{}-{}.db", crate::config::VERSION, crate::util::stamp()));
        c.execute_batch(&format!("VACUUM main INTO {}", quote_path(&file)))?;
        Some(file)
    } else {
        None
    };
    // the changes log describes the tables being replaced: it starts over (a new epoch)
    crate::trove::sync::reset(c)?;
    without_foreign_keys(c, || {
        copy_to_trove(c, &tables).map_err(|e| anyhow::anyhow!("Moving Trove’s tables into trove.db failed (nothing was changed): {e}"))?;
        in_transaction(c, || {
            for t in &tables {
                c.execute_batch(&format!("DROP TABLE main.\"{t}\""))?;
            }
            Ok(())
        })?;
        Ok(())
    })?;
    if has_data {
        let note = snapshot.map(|f| format!(" (backup: {})", f.display())).unwrap_or_default();
        tracing::warn!("Trove’s {} tables moved into box/trove.db{note}", tables.len());
    }
    Ok(())
}

/// For full backups: put Trove's tables (and users.used_bytes) back into a snapshot of akulavbox.db,
/// so a backup keeps the format every version reads, and a restore moves them out again on start.
pub fn merge_for_backup(live: &Connection, snap_path: &Path) -> anyhow::Result<()> {
    let tmp = snap_path.with_extension("db.trove");
    let _ = std::fs::remove_file(&tmp);
    // a consistent copy, even while the server writes
    live.execute_batch(&format!("VACUUM trove INTO {}", quote_path(&tmp)))?;
    let result = (|| -> anyhow::Result<()> {
        let s = Connection::open(snap_path)?;
        s.execute_batch(&format!("ATTACH DATABASE {} AS t", quote_path(&tmp)))?;
        let objs: Vec<(String, String, String)> = {
            let mut st = s.prepare(
                "SELECT type, name, sql FROM t.sqlite_master WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' AND tbl_name NOT IN ('usage', 'sync_log', 'sync_meta')",
            )?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        without_foreign_keys(&s, || {
            in_transaction(&s, || {
                for (kind, name, sql) in &objs {
                    if kind == "table" {
                        s.execute_batch(&format!("DROP TABLE IF EXISTS main.\"{name}\""))?;
                        s.execute_batch(sql)?;
                    }
                }
                for (kind, name, _) in &objs {
                    if kind == "table" {
                        s.execute_batch(&format!("INSERT INTO main.\"{name}\" SELECT * FROM t.\"{name}\""))?;
                    }
                }
                for (kind, _, sql) in &objs {
                    if kind == "index" {
                        s.execute_batch(sql)?;
                    }
                }
                s.execute_batch(
                    "UPDATE main.users SET used_bytes = COALESCE((SELECT bytes FROM t.usage WHERE t.usage.user_id = users.id), 0)",
                )
            })?;
            Ok(())
        })?;
        s.execute_batch("DETACH DATABASE t")?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Trove's storage counter, per account.
pub mod usage {
    use super::{Connection, params, scalar};

    pub fn get(c: &Connection, user_id: &str) -> rusqlite::Result<i64> {
        Ok(scalar(c, "SELECT bytes FROM trove.usage WHERE user_id = ?", [user_id])?.unwrap_or(0))
    }

    /// Add (or with a negative number, give back) bytes; never below 0.
    pub fn add(c: &Connection, user_id: &str, delta: i64) -> rusqlite::Result<()> {
        if delta != 0 {
            c.prepare_cached(
                "INSERT INTO trove.usage (user_id, bytes) VALUES (?1, MAX(0, ?2)) ON CONFLICT(user_id) DO UPDATE SET bytes = MAX(0, bytes + ?2)",
            )?
            .execute(params![user_id, delta])?;
        }
        Ok(())
    }

    pub fn set(c: &Connection, user_id: &str, bytes: i64) -> rusqlite::Result<()> {
        c.prepare_cached(
            "INSERT INTO trove.usage (user_id, bytes) VALUES (?, ?) ON CONFLICT(user_id) DO UPDATE SET bytes = excluded.bytes",
        )?
        .execute(params![user_id, bytes.max(0)])?;
        Ok(())
    }

    pub fn forget(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
        c.prepare_cached("DELETE FROM trove.usage WHERE user_id = ?")?.execute([user_id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_create_statements_into_trove() {
        let t = to_trove(
            "CREATE TABLE files (id TEXT PRIMARY KEY, owner_id TEXT NOT NULL, FOREIGN KEY(owner_id) REFERENCES users(id), FOREIGN KEY(folder_id) REFERENCES folders(id))",
        );
        assert!(t.starts_with("CREATE TABLE trove.\"files\""));
        assert!(!t.contains("users(id)"));
        assert!(t.contains("REFERENCES folders(id)"));
        let i = to_trove("CREATE UNIQUE INDEX IF NOT EXISTS idx_x ON files(id)");
        assert_eq!(i, "CREATE UNIQUE INDEX trove.\"idx_x\" ON files(id)");
    }
}
