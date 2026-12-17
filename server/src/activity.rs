//! Activity log: sign-ins, account changes, shares, backups and admin actions, and every change made in
//! the apps (`changes`), shown in Server settings → Activity and offered to the AI connector. Rows older
//! than ACTIVITY_DAYS (default 180) are dropped, and at most 50,000 are kept. Logging never breaks the
//! action it records, so every write is guarded.

use rusqlite::Connection;
use rusqlite::types::Value as Sql;
use serde_json::{Value, json};

use crate::db;
use crate::util::take_chars;

const MAX_ROWS: i64 = 50_000;

pub fn keep_days() -> i64 {
    crate::config::env_num("ACTIVITY_DAYS", 180_i64).max(1)
}

/// Who did it, from where.
#[derive(Clone, Debug, Default)]
pub struct Who {
    pub id: Option<String>,
    pub username: Option<String>,
    pub ip: Option<String>,
}

#[derive(Default)]
pub struct Entry<'a> {
    pub target: Option<&'a str>,
    pub detail: Option<&'a str>,
    pub via: Option<&'a str>,
}

fn cap(s: Option<&str>, n: usize) -> Option<String> {
    s.filter(|s| !s.is_empty()).map(|s| take_chars(s, n))
}

/// Record one action.
pub fn log(c: &Connection, who: &Who, action: &str, e: Entry<'_>) {
    let r = c
        .prepare_cached("INSERT INTO activity (at, user_id, username, action, target, detail, ip, via) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .and_then(|mut s| {
            s.execute(rusqlite::params![
                crate::util::now_iso(),
                who.id,
                cap(who.username.as_deref(), 64),
                action,
                cap(e.target, 300),
                cap(e.detail, 1000),
                cap(who.ip.as_deref(), 64),
                cap(e.via, 120),
            ])
        });
    if let Err(err) = r {
        tracing::warn!("couldn’t record {action}: {err}");
    }
}

/// Async convenience: log from a handler without holding anything.
pub async fn log_async(state: &crate::state::AppState, who: Who, action: &'static str, target: Option<String>, detail: Option<String>) {
    let _ = state
        .db
        .call(move |c| {
            log(c, &who, action, Entry { target: target.as_deref(), detail: detail.as_deref(), via: None });
            Ok(())
        })
        .await;
}

pub fn prune(c: &Connection) {
    let cutoff = crate::util::iso_in(-keep_days() * 86_400_000);
    let r = c.execute("DELETE FROM activity WHERE at < ?", [cutoff]).and_then(|_| {
        c.execute("DELETE FROM activity WHERE id <= (SELECT id FROM activity ORDER BY id DESC LIMIT 1 OFFSET ?)", [MAX_ROWS])
    });
    if let Err(e) = r {
        tracing::warn!("activity prune failed: {e}");
    }
}

/// The groups the Admin filter offers, by action prefix.
fn kind_prefixes(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "signin" => &["auth."],
        "account" => &["account.", "admin.user"],
        "share" => &["share."],
        "backup" => &["backup."],
        "server" => &["admin.server", "admin.update", "admin.storage"],
        "change" => &["change.", "connector."],
        "ai" => &["connector."],
        _ => return None,
    })
}

#[derive(Default)]
pub struct Query {
    pub before: Option<i64>,
    pub user_id: Option<String>,
    pub kind: Option<String>,
    pub actions: Option<Vec<String>>,
    pub q: Option<String>,
    pub limit: i64,
}

/// Newest first; `before` is the id to continue after.
pub fn list(c: &Connection, q: &Query) -> rusqlite::Result<(Vec<Value>, Option<i64>)> {
    let mut wh: Vec<String> = Vec::new();
    let mut args: Vec<Sql> = Vec::new();
    if let Some(actions) = &q.actions {
        if actions.is_empty() {
            wh.push("0".into());
        } else {
            wh.push(format!("action IN ({})", db::marks(actions.len())));
            args.extend(actions.iter().cloned().map(Sql::Text));
        }
    }
    if let Some(b) = q.before.filter(|b| *b > 0) {
        wh.push("id < ?".into());
        args.push(Sql::Integer(b));
    }
    if let Some(u) = q.user_id.as_ref().filter(|u| !u.is_empty()) {
        wh.push("user_id = ?".into());
        args.push(Sql::Text(u.clone()));
    }
    match q.kind.as_deref() {
        Some("failed") => {
            wh.push("action IN ('auth.login_failed', 'backup.scheduled_failed', 'backup.restore_failed', 'backup.import_failed')".into())
        }
        Some("ai") => wh.push("(action LIKE 'connector.%' OR via IS NOT NULL)".into()),
        Some(k) => {
            if let Some(prefixes) = kind_prefixes(k) {
                wh.push(format!("({})", vec!["action LIKE ?"; prefixes.len()].join(" OR ")));
                args.extend(prefixes.iter().map(|p| Sql::Text(format!("{p}%"))));
            }
        }
        None => {}
    }
    if let Some(text) = q.q.as_ref().filter(|s| !s.is_empty()) {
        // the search text is literal: % and _ are escaped with !
        let escaped: String =
            take_chars(text, 100).chars().flat_map(|ch| if matches!(ch, '!' | '%' | '_') { vec!['!', ch] } else { vec![ch] }).collect();
        let like = format!("%{escaped}%");
        let cols = ["username", "target", "detail", "ip", "via"];
        wh.push(format!("({})", cols.map(|c| format!("{c} LIKE ? ESCAPE '!'")).join(" OR ")));
        args.extend(cols.iter().map(|_| Sql::Text(like.clone())));
    }
    let n = q.limit.clamp(1, 500);
    let sql = format!(
        "SELECT id, at, user_id, username, action, target, detail, ip, via FROM activity {} ORDER BY id DESC LIMIT ?",
        if wh.is_empty() { String::new() } else { format!("WHERE {}", wh.join(" AND ")) }
    );
    args.push(Sql::Integer(n + 1));
    let mut items = db::all(c, &sql, rusqlite::params_from_iter(args))?;
    let n_usize = usize::try_from(n).unwrap_or(500);
    let next = if items.len() > n_usize { items[n_usize - 1].get("id").and_then(Value::as_i64) } else { None };
    items.truncate(n_usize);
    Ok((items, next))
}

/// Delete-user: their own rows go with the account.
pub fn forget_user(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM activity WHERE user_id = ?", [user_id]).map(|_| ())
}

pub fn page(items: Vec<Value>, next: Option<i64>) -> Value {
    json!({ "items": items, "next": next, "keep_days": keep_days() })
}
