//! The server's one SQLite connection: akulavbox.db with Trove's box/trove.db attached as the schema
//! `trove`, so Trove's queries name its tables without a schema and one transaction covers both files.
//!
//! The connection sits behind a mutex and every use runs on the blocking pool (`Db::call`), so a slow
//! query never stalls the async workers. Rows come back as JSON objects with SQLite's own types
//! (integers stay integers, reals reals), which is exactly what the pages and the AI tools expect.

pub mod migrations;
pub mod trove;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Params, Row};
use serde_json::{Map, Value};

use crate::error::AppResult;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn new(conn: Connection) -> Self {
        Self { conn: Arc::new(Mutex::new(conn)) }
    }

    /// The connection, for code that already runs off the async workers (start-up, background jobs).
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Run `f` with the connection on the blocking pool.
    pub async fn call<R, F>(&self, f: F) -> AppResult<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> AppResult<R> + Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            f(&mut guard)
        })
        .await?
    }

    /// Run `f` inside a transaction; anything that fails rolls it back.
    pub async fn tx<R, F>(&self, f: F) -> AppResult<R>
    where
        R: Send + 'static,
        F: FnOnce(&Connection) -> AppResult<R> + Send + 'static,
    {
        self.call(move |c| {
            let t = c.transaction()?;
            let r = f(&t)?;
            t.commit()?;
            Ok(r)
        })
        .await
    }
}

/// Open akulavbox.db with Trove's database attached, migrate both, and set the pragmas.
pub fn open(cfg: &crate::config::Config) -> anyhow::Result<(Connection, migrations::Outcome)> {
    let conn = Connection::open(&cfg.db_path)?;
    // node:sqlite turned foreign keys on by default; the schema relies on ON DELETE CASCADE
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    trove::attach(&conn, &cfg.trove_db_path, cfg.sqlite_wal)?;
    let outcome = migrations::migrate(&conn, &cfg.backups_dir)?;
    trove::move_in(&conn, &cfg.backups_dir)?;
    crate::trove::sync::ensure(&conn)?;
    // WAL lets readers (thumbnails, listings) run while an upload is being written.
    if cfg.sqlite_wal {
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    }
    conn.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000; PRAGMA temp_store = MEMORY; PRAGMA cache_size = -16000;")?;
    let count: i64 = conn.query_row("SELECT count(*) FROM users", [], |r| r.get(0))?;
    if count == 0 {
        let hash = crate::auth::hash_password("admin")?;
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role, created_at) VALUES (?, ?, ?, 'admin', datetime('now'))",
            rusqlite::params!["admin-uuid-0000", "admin", hash],
        )?;
        tracing::warn!("Default admin created (username \"admin\", password \"admin\"). Change the password after signing in.");
    }
    Ok((conn, outcome))
}

/// One row as a JSON object, keyed by column name.
pub fn row_json(row: &Row<'_>) -> rusqlite::Result<Value> {
    let stmt = row.as_ref();
    let mut map = Map::with_capacity(stmt.column_count());
    for i in 0..stmt.column_count() {
        let name = stmt.column_name(i)?.to_owned();
        map.insert(name, value_of(row.get_ref(i)?));
    }
    Ok(Value::Object(map))
}

pub fn value_of(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::String(crate::util::b64(b)),
    }
}

/// Every row of a query as JSON objects.
pub fn all(c: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = c.prepare_cached(sql)?;
    let rows = stmt.query_map(params, row_json)?;
    rows.collect()
}

/// The first row of a query as a JSON object.
pub fn one(c: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<Option<Value>> {
    let mut stmt = c.prepare_cached(sql)?;
    let mut rows = stmt.query(params)?;
    rows.next()?.map(row_json).transpose()
}

/// The first column of the first row.
pub fn scalar<T: rusqlite::types::FromSql>(c: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<Option<T>> {
    let mut stmt = c.prepare_cached(sql)?;
    let mut rows = stmt.query(params)?;
    match rows.next()? {
        Some(r) => r.get(0).map(Some),
        None => Ok(None),
    }
}

/// Run a statement; returns the number of rows changed.
pub fn run(c: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
    c.prepare_cached(sql)?.execute(params)
}

/// Does `schema` have a table called `name`?
pub fn has_table(c: &Connection, schema: &str, name: &str) -> rusqlite::Result<bool> {
    let sql = format!("SELECT 1 FROM {schema}.sqlite_master WHERE type = 'table' AND name = ?");
    Ok(c.query_row(&sql, [name], |_| Ok(())).is_ok())
}

/// The column names of a table.
pub fn columns_of(c: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = c.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt.query_map([], |r| r.get::<_, String>(1))?;
    names.collect()
}

/// Add a column when it is missing, so a step can run again on a database that already has it.
pub fn add_column(c: &Connection, table: &str, column: &str, definition: &str) -> rusqlite::Result<()> {
    if !columns_of(c, table)?.iter().any(|n| n == column) {
        c.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"))?;
    }
    Ok(())
}

/// A quoted SQL string literal, for statements that can't take parameters (ATTACH, VACUUM INTO).
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// A path as an SQL string literal.
pub fn quote_path(p: &Path) -> String {
    quote(&p.to_string_lossy())
}

/// `?, ?, ?` for `n` parameters.
pub fn marks(n: usize) -> String {
    vec!["?"; n].join(", ")
}

/// Numbered schema steps counted with `PRAGMA user_version`: runs the ones a database hasn't had yet,
/// in order, each in its own transaction. Append new steps; never change one that has shipped.
pub struct Step {
    pub name: &'static str,
    pub up: fn(&Connection) -> rusqlite::Result<()>,
}

pub struct StepRun {
    pub from: i64,
    pub to: i64,
}

pub fn run_steps(
    c: &Connection,
    steps: &[Step],
    label: &str,
    before: impl FnOnce(i64) -> anyhow::Result<Option<String>>,
) -> anyhow::Result<(StepRun, Option<String>)> {
    let from: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let total = i64::try_from(steps.len())?;
    if from >= total {
        return Ok((StepRun { from, to: from }, None));
    }
    let extra = before(from)?;
    for v in from..total {
        let step = &steps[usize::try_from(v)?];
        let run = || -> rusqlite::Result<()> {
            c.execute_batch("BEGIN")?;
            let r = (step.up)(c).and_then(|()| c.execute_batch(&format!("PRAGMA user_version = {}", v + 1)));
            match r {
                Ok(()) => c.execute_batch("COMMIT"),
                Err(e) => {
                    let _ = c.execute_batch("ROLLBACK");
                    Err(e)
                }
            }
        };
        if let Err(e) = run() {
            let safe = extra.as_ref().map(|f| format!("\nYour data is safe in {f}")).unwrap_or_default();
            anyhow::bail!("{label} migration {} ({}) failed: {e}{safe}", v + 1, step.name);
        }
        tracing::info!("{label} migration {}/{total}: {}", v + 1, step.name);
    }
    Ok((StepRun { from, to: total }, extra))
}
