//! Tick's database: DATA_DIR/tasks/tasks.db. Rows belong to AkulavBox accounts directly (user_id is the
//! account id), so there is no account table of its own; prefs holds each account's settings. Schema
//! changes are numbered steps: append, never edit.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::db::{Step, add_column, run_steps};

pub fn path(cfg: &crate::config::Config) -> PathBuf {
    cfg.app_data_dir("tasks").join("tasks.db")
}

const STEPS: &[Step] = &[
    Step { name: "lists, tasks with tags and a checklist, per-account preferences", up: step1 },
    // Tick 1.1 has no "in progress" any more: a task is to do or done ('doing' stays allowed by the
    // CHECK, and the API reads it as 'todo')
    Step { name: "no more in progress", up: |c| c.execute_batch("UPDATE tasks SET status = 'todo' WHERE status = 'doing';") },
    Step { name: "groups of lists", up: step3 },
];

fn step1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        r"
  CREATE TABLE lists (
    id         INTEGER PRIMARY KEY,
    user_id    TEXT NOT NULL,
    name       TEXT NOT NULL,
    color      TEXT NOT NULL DEFAULT '#8b5cf6',
    icon       TEXT NOT NULL DEFAULT 'list',
    position   REAL NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
  );
  CREATE INDEX lists_user ON lists(user_id, position);

  CREATE TABLE tasks (
    id           INTEGER PRIMARY KEY,
    user_id      TEXT NOT NULL,
    list_id      INTEGER REFERENCES lists(id) ON DELETE SET NULL,
    title        TEXT NOT NULL,
    notes        TEXT NOT NULL DEFAULT '',
    status       TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'doing', 'done')),
    priority     INTEGER NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 3),
    flagged      INTEGER NOT NULL DEFAULT 0,
    due_date     TEXT,
    due_time     TEXT,
    repeat       TEXT,
    position     REAL NOT NULL DEFAULT 0,
    created_at   TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at   TEXT NOT NULL DEFAULT (datetime('now')),
    completed_at TEXT
  );
  CREATE INDEX tasks_user_status ON tasks(user_id, status);
  CREATE INDEX tasks_user_due ON tasks(user_id, due_date);
  CREATE INDEX tasks_list ON tasks(list_id);

  CREATE TABLE task_tags (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    tag     TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY (task_id, tag)
  );
  CREATE INDEX task_tags_tag ON task_tags(tag);

  CREATE TABLE checklist (
    id       INTEGER PRIMARY KEY,
    task_id  INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    text     TEXT NOT NULL,
    done     INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 0
  );
  CREATE INDEX checklist_task ON checklist(task_id, position);

  CREATE TABLE prefs (
    user_id TEXT PRIMARY KEY,
    value   TEXT NOT NULL
  );
  ",
    )
}

fn step3(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        r"
  CREATE TABLE IF NOT EXISTS list_groups (
    id         INTEGER PRIMARY KEY,
    user_id    TEXT NOT NULL,
    name       TEXT NOT NULL,
    position   REAL NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
  );
  CREATE INDEX IF NOT EXISTS list_groups_user ON list_groups(user_id, position);
  ",
    )?;
    add_column(c, "lists", "group_id", "INTEGER REFERENCES list_groups(id) ON DELETE SET NULL")?;
    c.execute_batch("CREATE INDEX IF NOT EXISTS lists_group ON lists(group_id);")
}

pub fn open(file: &Path, wal: bool) -> anyhow::Result<Connection> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let c = Connection::open(file)?;
    if wal {
        c.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    }
    c.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
    run_steps(&c, STEPS, "Tasks database", |_| Ok(None))?;
    Ok(c)
}
