//! The apps that share one AkulavBox account, and what the launcher, the Admin console and delete-user
//! ask of them. The ids and paths never change (data folders, backups and links depend on them);
//! names may.
//!
//! Storage is ONE space per account: users.quota_bytes is the limit, and what Trove holds counts
//! towards it (`space`, `room`). Tick keeps no files.

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value, json};

use crate::db::{self, trove::usage};
use crate::error::AppResult;
use crate::state::AppState;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct AppInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub path: &'static str,
    pub short: &'static str,
    pub tagline: &'static str,
    pub color: &'static str,
    /// Trove: every account has it, and its files live in box/.
    pub core: bool,
    /// The app keeps files, which count towards the account's storage.
    pub quota: bool,
}

pub const APPS: &[AppInfo] = &[
    AppInfo {
        id: "box",
        name: "Trove",
        path: "/box/",
        short: "Files, photos, music, videos and books",
        tagline: "Files, photos, music, videos and books, encrypted on your server.",
        color: "#E8A33D",
        core: true,
        quota: true,
    },
    AppInfo {
        id: "tasks",
        name: "Tick",
        path: "/tasks/",
        short: "Simple to-dos on a board",
        tagline: "Simple to-dos with lists, due dates and a board.",
        color: "#8b5cf6",
        core: false,
        quota: false,
    },
];

/// The apps with a data folder of their own, DATA_DIR/<id> (every one but Trove).
pub fn app_ids() -> impl Iterator<Item = &'static str> {
    APPS.iter().filter(|a| !a.core).map(|a| a.id)
}

/// Apps that were removed. Their ids are never reused; backups made while they existed still restore,
/// leaving their part out. Koma Shelf ("manga", 6.0) and the games (7.0) left their folders on disk;
/// e-Management ("documents") and Purse ("budget") were removed with their data in 11.0.
pub const RETIRED_APP_IDS: &[&str] = &["manga", "ironveil", "wickwright", "documents", "budget"];
/// Retired apps whose data folder is deleted at start.
pub const DELETED_APP_IDS: &[&str] = &["documents", "budget"];

pub fn by_id(id: &str) -> Option<&'static AppInfo> {
    APPS.iter().find(|a| a.id == id)
}

/// May this account use this app? Every account may use every app; the id must be a real one.
pub fn can_use(c: &Connection, user_id: &str, app: &str) -> bool {
    by_id(app).is_some() && !user_id.is_empty() && crate::auth::account_by_id(c, user_id).ok().flatten().is_some()
}

/// Bytes an app stores for the account (None: it stores no files).
pub fn usage_of(c: &Connection, user_id: &str, app: &str) -> Option<i64> {
    match app {
        "box" => usage::get(c, user_id).ok(),
        _ => None,
    }
}

/// The account's storage space, shared by every app that keeps files.
pub struct Space {
    pub quota_bytes: i64,
    pub used_bytes: i64,
    pub by_app: Vec<(&'static AppInfo, i64)>,
}

pub fn space(c: &Connection, user_id: &str) -> rusqlite::Result<Option<Space>> {
    let Some(quota): Option<i64> = db::scalar(c, "SELECT COALESCE(quota_bytes, 0) FROM users WHERE id = ?", [user_id])? else {
        return Ok(None);
    };
    let mut used = 0;
    let mut by_app = Vec::new();
    for a in APPS.iter().filter(|a| a.quota) {
        let b = usage_of(c, user_id, a.id).unwrap_or(0);
        used += b;
        by_app.push((a, b));
    }
    Ok(Some(Space { quota_bytes: quota, used_bytes: used, by_app }))
}

impl Space {
    pub fn free(&self) -> i64 {
        (self.quota_bytes - self.used_bytes).max(0)
    }

    /// `{ quota_bytes, used_bytes, free_bytes, by_app: { box } }`, as apps.space() answered.
    pub fn raw(&self) -> Value {
        let by: serde_json::Map<String, Value> = self.by_app.iter().map(|(a, b)| (a.id.to_owned(), json!(b))).collect();
        json!({ "quota_bytes": self.quota_bytes, "used_bytes": self.used_bytes, "free_bytes": self.free(), "by_app": by })
    }

    /// For the pages: the totals, and each app's part with its name and colour.
    pub fn describe(&self) -> Value {
        let apps: Vec<Value> =
            self.by_app.iter().map(|(a, b)| json!({ "id": a.id, "name": a.name, "color": a.color, "path": a.path, "bytes": b })).collect();
        json!({ "quota_bytes": self.quota_bytes, "used_bytes": self.used_bytes, "free_bytes": self.free(), "apps": apps })
    }
}

pub fn describe_space(c: &Connection, user_id: &str) -> rusqlite::Result<Value> {
    Ok(space(c, user_id)?.map_or(Value::Null, |s| s.describe()))
}

/// Bytes this account may still store: the free space of its one storage space.
pub fn room(c: &Connection, user_id: &str) -> rusqlite::Result<i64> {
    Ok(space(c, user_id)?.map_or(0, |s| s.free()))
}

/// Trove's line for the launcher: "1,234 files".
fn box_summary(c: &Connection, user_id: &str) -> String {
    let n: i64 =
        db::scalar(c, "SELECT COUNT(*) FROM files WHERE owner_id = ? AND trashed_at IS NULL", [user_id]).ok().flatten().unwrap_or(0);
    format!("{} file{}", group_thousands(n), if n == 1 { "" } else { "s" })
}

/// A short line for the launcher and the Admin console.
pub async fn summary(state: &AppState, user_id: &str, app: &str) -> Option<String> {
    match app {
        "box" => {
            let uid = user_id.to_owned();
            state.db.call(move |c| Ok(box_summary(c, &uid))).await.ok()
        }
        "tasks" => Some(crate::tasks::summary(state, user_id).await),
        _ => None,
    }
}

/// `{ bytes, items, label }` for a whole app other than Trove (the Admin console).
pub async fn totals(state: &AppState, app: &str) -> Value {
    match app {
        "tasks" => crate::tasks::totals(state).await,
        _ => Value::Null,
    }
}

/// What the launcher shows: every app, and what the account keeps in each.
pub async fn for_user(state: &AppState, user_id: &str) -> AppResult<Vec<Value>> {
    let mut out = Vec::new();
    for a in APPS {
        let uid = user_id.to_owned();
        let id = a.id;
        let used = if a.quota { state.db.call(move |c| Ok(usage_of(c, &uid, id))).await? } else { None };
        out.push(json!({
            "id": a.id, "name": a.name, "path": a.path, "tagline": a.tagline, "short": a.short, "color": a.color,
            "enabled": true, "available": true, "problem": null,
            "stores_files": a.quota,
            "used_bytes": used,
            "summary": summary(state, user_id, a.id).await,
        }));
    }
    Ok(out)
}

/// Delete-user: every app removes that account's data, then the AI connector drops its tokens. Never
/// fails (the account is already gone); problems are logged.
pub async fn delete_user(state: &AppState, user_id: &str) {
    crate::trove::delete_user(state, user_id).await;
    crate::tasks::delete_user(state, user_id).await;
    let uid = user_id.to_owned();
    if state.db.call(move |c| Ok(crate::connector::tokens::forget_user(c, &uid)?)).await.is_err() {
        tracing::error!("the AI connector couldn’t forget an account's tokens");
    }
}

/// 12345 → "12,345", as `toLocaleString('en')` printed it.
pub fn group_thousands(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Remove the data folders of apps that were removed with their data (e-Management and Purse, 11.0).
pub fn retire_deleted(cfg: &crate::config::Config) {
    for id in DELETED_APP_IDS {
        let dir = cfg.app_data_dir(id);
        if dir.exists() {
            match std::fs::remove_dir_all(&dir) {
                Ok(()) => tracing::warn!("Removed {} ({id}): the app was removed in 11.0.", dir.display()),
                Err(e) => tracing::warn!("Couldn’t remove {} ({id}): {e}", dir.display()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(1234), "1,234");
        assert_eq!(group_thousands(1_234_567), "1,234,567");
    }
}
