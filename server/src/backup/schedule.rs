//! Scheduled full backups: daily or weekly at a set hour (server time), written as
//! akulavbox-auto-<date>-<time>.akbx into a folder (data/backups/scheduled unless set; another drive is
//! better), keeping the newest `keep`. A missed slot (server off at the time) runs once at the next
//! start; a failed run waits for the next slot.
//!
//! The passphrase is BACKUP_PASSPHRASE from .env when set, otherwise the one saved from Admin, sealed
//! with MASTER_KEY in the settings table.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Days, Local, NaiveTime, TimeZone, Utc};
use regex::Regex;
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::activity::Who;
use crate::settings;
use crate::state::AppState;

const KEY: &str = "backup.schedule";
const LAST: &str = "backup.last";
const LAST_OK: &str = "backup.last_ok";
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^akulavbox-auto-\d{8}-\d{6}\.akbx$").expect("valid regex"));
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^akulavbox-auto-.+\.part$").expect("valid regex"));

pub static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);
/// Wakes the timer when the schedule changes.
static CHANGED: LazyLock<Notify> = LazyLock::new(Notify::new);

#[derive(Clone)]
pub struct Schedule {
    pub enabled: bool,
    pub every: String,
    pub hour: u32,
    pub weekday: u32,
    pub keep: usize,
    pub dir: Option<String>,
    pub passphrase: Option<String>,
    pub saved_at: Option<String>,
}

impl Schedule {
    fn from(v: &Value) -> Self {
        let n = |k: &str, d: u64| v[k].as_u64().unwrap_or(d);
        Self {
            enabled: v["enabled"].as_bool().unwrap_or(false),
            every: v["every"].as_str().filter(|e| *e == "weekly").map_or_else(|| "daily".to_owned(), str::to_owned),
            hour: u32::try_from(n("hour", 3)).unwrap_or(3).min(23),
            weekday: u32::try_from(n("weekday", 0)).unwrap_or(0).min(6),
            keep: usize::try_from(n("keep", 7)).unwrap_or(7).clamp(1, 100),
            dir: v["dir"].as_str().map(str::to_owned),
            passphrase: v["passphrase"].as_str().map(str::to_owned),
            saved_at: v["saved_at"].as_str().map(str::to_owned),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "enabled": self.enabled, "every": self.every, "hour": self.hour, "weekday": self.weekday, "keep": self.keep,
            "dir": self.dir, "passphrase": self.passphrase, "saved_at": self.saved_at,
        })
    }

    fn weekly(&self) -> bool {
        self.every == "weekly"
    }
}

fn default_dir(state: &AppState) -> PathBuf {
    state.cfg.backups_dir.join("scheduled")
}

fn dir_of(state: &AppState, s: &Schedule) -> PathBuf {
    s.dir.as_ref().map_or_else(|| default_dir(state), PathBuf::from)
}

fn passphrase_of(state: &AppState, s: &Schedule) -> String {
    std::env::var("BACKUP_PASSPHRASE")
        .ok()
        .filter(|p| !p.is_empty())
        .or_else(|| settings::open(&state.cfg.master_key, s.passphrase.as_deref()))
        .unwrap_or_default()
}

async fn current(state: &AppState) -> (Schedule, Option<Value>, Option<Value>) {
    state
        .db
        .call(|c| Ok((Schedule::from(&settings::get(c, KEY).unwrap_or(Value::Null)), settings::get(c, LAST), settings::get(c, LAST_OK))))
        .await
        .unwrap_or_else(|_| (Schedule::from(&Value::Null), None, None))
}

/// The first scheduled time strictly after `after` (server-local time).
pub fn next_run(s: &Schedule, after: DateTime<Local>) -> DateTime<Local> {
    let at = |date: chrono::NaiveDate| {
        let t = date.and_time(NaiveTime::from_hms_opt(s.hour, 0, 0).unwrap_or_default());
        // a summer-time gap: the next hour that exists
        Local.from_local_datetime(&t).earliest().unwrap_or_else(|| Local.from_utc_datetime(&t))
    };
    let mut date = after.date_naive();
    if s.weekly() {
        let ahead = (s.weekday + 7 - date.weekday().num_days_from_sunday()) % 7;
        date = date + Days::new(u64::from(ahead));
    }
    let step = if s.weekly() { 7 } else { 1 };
    let mut d = at(date);
    while d <= after {
        date = date + Days::new(step);
        d = at(date);
    }
    d
}

fn parse_time(v: Option<&str>) -> Option<DateTime<Local>> {
    v.and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Local))
}

/// When the next run is due, or None when the schedule is off. Counted from the later of the last run
/// and the last change to the schedule.
fn due_at(s: &Schedule, last: Option<&Value>) -> Option<DateTime<Local>> {
    if !s.enabled {
        return None;
    }
    let from = [parse_time(last.and_then(|l| l["at"].as_str())), parse_time(s.saved_at.as_deref())]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or_else(Local::now);
    Some(next_run(s, from))
}

/// Delete scheduled backups beyond the newest `keep`, and .part files of runs that died.
pub fn prune(dir: &Path, keep: usize) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let mut backups: Vec<&String> = names.iter().filter(|n| NAME.is_match(n)).collect();
    backups.sort_unstable_by(|a, b| b.cmp(a));
    let removed = backups.iter().skip(keep).filter(|n| std::fs::remove_file(dir.join(n)).is_ok()).count();
    for n in names.iter().filter(|n| PART.is_match(n)) {
        let p = dir.join(n);
        let stale =
            std::fs::metadata(&p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(3600));
        if !RUNNING.load(Ordering::SeqCst) && stale {
            let _ = std::fs::remove_file(p);
        }
    }
    removed
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024f64.powi(3) {
        format!("{:.2} GB", b / 1024f64.powi(3))
    } else if b >= 1024f64.powi(2) {
        format!("{:.1} MB", b / 1024f64.powi(2))
    } else {
        format!("{} KB", (b / 1024.0).ceil())
    }
}

/// Make one backup now. `who` is set for a run started from Admin.
pub async fn run(state: &AppState, who: Option<Who>) -> Result<Value, String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("A scheduled backup is already running.".into());
    }
    let (s, _, _) = current(state).await;
    let pass = passphrase_of(state, &s);
    let started = Utc::now();
    let clock = Instant::now();
    let dir = dir_of(state, &s);
    let file = dir.join(format!("akulavbox-auto-{}.akbx", started.with_timezone(&Local).format("%Y%m%d-%H%M%S")));
    let part = PathBuf::from(format!("{}.part", file.display()));
    DONE.store(0, Ordering::SeqCst);
    TOTAL.store(0, Ordering::SeqCst);
    let manual = who.is_some();
    let st = state.clone();
    let (d2, f2, p2) = (dir.clone(), file.clone(), part.clone());
    let outcome = async move {
        if pass.encode_utf16().count() < 8 {
            return Err(if s.passphrase.is_some() {
                "The saved passphrase can’t be read (this server uses another MASTER_KEY). Enter it again.".to_owned()
            } else {
                "No passphrase is set for scheduled backups.".to_owned()
            });
        }
        std::fs::create_dir_all(&d2).map_err(|e| e.to_string())?;
        let cfg = st.cfg.clone();
        let est = st.db.call(move |c| Ok(super::format::estimate(&cfg, c)?)).await.map_err(|e| e.message)?;
        let need = est["bytes"].as_u64().unwrap_or(0);
        if let Some(space) = crate::disk::space(&d2)
            && (space.free as f64) < need as f64 * 1.1 + 64.0 * 1024.0 * 1024.0
        {
            return Err(format!(
                "There isn’t enough free space in {} (about {} MB needed).",
                d2.display(),
                (need as f64 / 1024f64.powi(2)).round()
            ));
        }
        TOTAL.store(need, Ordering::SeqCst);
        let st2 = st.clone();
        let p3 = p2.clone();
        tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let out = std::io::BufWriter::new(std::fs::File::create(&p3)?);
            super::export::write(&st2.cfg, &st2.db, &pass, out, &DONE)?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        std::fs::rename(&p2, &f2).map_err(|e| e.to_string())?;
        let bytes = std::fs::metadata(&f2).map_or(0, |m| m.len());
        let pruned = prune(&d2, s.keep);
        Ok((bytes, pruned))
    }
    .await;
    let at = started.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let result = match outcome {
        Ok((bytes, pruned)) => {
            let r = json!({ "at": at, "ok": true, "file": file, "bytes": bytes, "took_ms": clock.elapsed().as_millis() as u64, "pruned": pruned, "manual": manual });
            let detail = format!(
                "{}{}{}",
                human(bytes),
                if pruned > 0 { format!(", {pruned} older removed") } else { String::new() },
                if manual { ", started by hand" } else { "" }
            );
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
            let rv = r.clone();
            let _ = state
                .db
                .call(move |c| {
                    settings::set(c, LAST, &rv)?;
                    settings::set(c, LAST_OK, &rv)?;
                    Ok(())
                })
                .await;
            crate::activity::log_async(state, who.unwrap_or_default(), "backup.scheduled", name, Some(detail)).await;
            Ok(r)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            let last = json!({ "at": at, "ok": false, "error": e, "manual": manual });
            let _ = state.db.call(move |c| Ok(settings::set(c, LAST, &last)?)).await;
            crate::activity::log_async(state, who.unwrap_or_default(), "backup.scheduled_failed", None, Some(e.clone())).await;
            tracing::error!("[backup] Scheduled backup failed: {e}");
            Err(e)
        }
    };
    RUNNING.store(false, Ordering::SeqCst);
    result
}

/// Runs scheduled backups when they are due. Sleeps until the next run, at most an hour at a time (a
/// clock that moved, summer time), and not at all while scheduled backups are off. A slot missed
/// while the server was off runs 15 seconds after start.
pub fn start(state: &AppState) {
    let st = state.clone();
    tokio::spawn(async move {
        let mut wait = Duration::from_secs(15);
        loop {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = CHANGED.notified() => {}
            }
            let (s, last, _) = current(&st).await;
            let Some(due) = due_at(&s, last.as_ref()) else {
                wait = Duration::from_secs(365 * 86400);
                continue;
            };
            let now = Local::now();
            if RUNNING.load(Ordering::SeqCst) {
                wait = Duration::from_secs(60); // a run started by hand: look again after it
            } else if now >= due {
                let _ = run(&st, None).await;
                wait = Duration::from_secs(1);
            } else {
                let ms = (due - now).num_milliseconds().clamp(1000, 3_600_000);
                wait = Duration::from_millis(u64::try_from(ms).unwrap_or(1000));
            }
        }
    });
}

fn timezone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| Local::now().format("UTC%:z").to_string())
}

/// For Admin: everything but the passphrase itself.
pub async fn status(state: &AppState) -> Value {
    let (s, last, last_ok) = current(state).await;
    let due = due_at(&s, last.as_ref());
    let from_env = std::env::var("BACKUP_PASSPHRASE").is_ok_and(|p| !p.is_empty());
    json!({
        "enabled": s.enabled, "every": s.every, "hour": s.hour, "weekday": s.weekday, "keep": s.keep, "dir": s.dir,
        "default_dir": default_dir(state),
        "passphrase_from_env": from_env,
        "has_passphrase": passphrase_of(state, &s).encode_utf16().count() >= 8,
        "passphrase_unreadable": s.passphrase.is_some() && settings::open(&state.cfg.master_key, s.passphrase.as_deref()).is_none() && !from_env,
        "next_at": due.map(|d| d.with_timezone(&Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
        "last": last, "last_ok": last_ok,
        "running": RUNNING.load(Ordering::SeqCst), "done": DONE.load(Ordering::SeqCst), "total": TOTAL.load(Ordering::SeqCst),
        "timezone": timezone(),
    })
}

/// Validate and save from Admin; errors are user-facing sentences.
pub async fn save(state: &AppState, b: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let (s, _, _) = current(state).await;
    let mut next = s.clone();
    if let Some(v) = b.get("enabled") {
        next.enabled = crate::js::truthy(Some(v));
    }
    if let Some(v) = b.get("every") {
        match v.as_str() {
            Some(e @ ("daily" | "weekly")) => next.every = e.to_owned(),
            _ => return Err("Choose daily or weekly.".into()),
        }
    }
    let int = |v: &Value, lo: i64, hi: i64, msg: &str| -> Result<i64, String> {
        let n = crate::js::num(Some(v));
        if n.fract() != 0.0 || n < lo as f64 || n > hi as f64 { Err(msg.to_owned()) } else { Ok(n as i64) }
    };
    if let Some(v) = b.get("hour") {
        next.hour = u32::try_from(int(v, 0, 23, "The hour must be 0 to 23.")?).unwrap_or(0);
    }
    if let Some(v) = b.get("weekday") {
        next.weekday = u32::try_from(int(v, 0, 6, "Choose a day of the week.")?).unwrap_or(0);
    }
    if let Some(v) = b.get("keep") {
        next.keep = usize::try_from(int(v, 1, 100, "Keep between 1 and 100 backups.")?).unwrap_or(7);
    }
    if let Some(v) = b.get("dir") {
        let raw = if crate::js::truthy(Some(v)) { crate::js::string(Some(v)).trim().to_owned() } else { String::new() };
        if raw.is_empty() {
            next.dir = None;
        } else {
            let dir = PathBuf::from(&raw);
            if !dir.is_absolute() {
                return Err("Use a full folder path, like D:\\Backups or /mnt/backup/akulavbox.".into());
            }
            let cfg = &state.cfg;
            let mut own =
                vec![cfg.users_dir.clone(), cfg.import_dir.clone(), cfg.temp_dir.clone(), cfg.thumbs_dir.clone(), cfg.box_dir.clone()];
            own.extend(crate::apps::app_ids().map(|id| cfg.app_data_dir(id)));
            if own.iter().any(|p| dir.starts_with(p)) {
                return Err("Pick a folder outside AkulavBox’s own data folders.".into());
            }
            let probe = dir.join(format!(".akulavbox-write-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(&probe, "ok"))
                .and_then(|()| std::fs::remove_file(&probe))
                .map_err(|e| format!("AkulavBox can’t write to {} ({e}).", dir.display()))?;
            next.dir = Some(dir.display().to_string());
        }
    }
    if let Some(p) = b.get("passphrase").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        super::export::check_passphrase(p).map_err(str::to_owned)?;
        next.passphrase = Some(settings::seal(&state.cfg.master_key, p));
    }
    if next.enabled && passphrase_of(state, &next).encode_utf16().count() < 8 {
        return Err("Set a passphrase for scheduled backups first.".into());
    }
    // turning it on (or changing when) starts counting from now, not from the last run long ago
    if next.enabled && (!s.enabled || next.every != s.every || next.hour != s.hour || next.weekday != s.weekday) {
        next.saved_at = Some(crate::util::now_iso());
    }
    let v = next.to_json();
    state.db.call(move |c| Ok(settings::set(c, KEY, &v)?)).await.map_err(|e| e.message)?;
    CHANGED.notify_one();
    Ok(status(state).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sched(every: &str, hour: u32, weekday: u32) -> Schedule {
        Schedule::from(&json!({ "enabled": true, "every": every, "hour": hour, "weekday": weekday }))
    }

    #[test]
    fn next_runs() {
        let t = Local.with_ymd_and_hms(2026, 3, 4, 10, 0, 0).unwrap(); // a Wednesday
        assert_eq!(next_run(&sched("daily", 3, 0), t), Local.with_ymd_and_hms(2026, 3, 5, 3, 0, 0).unwrap());
        assert_eq!(next_run(&sched("daily", 12, 0), t), Local.with_ymd_and_hms(2026, 3, 4, 12, 0, 0).unwrap());
        assert_eq!(next_run(&sched("weekly", 3, 0), t), Local.with_ymd_and_hms(2026, 3, 8, 3, 0, 0).unwrap());
        assert_eq!(next_run(&sched("weekly", 12, 3), t), Local.with_ymd_and_hms(2026, 3, 4, 12, 0, 0).unwrap());
        assert_eq!(next_run(&sched("weekly", 9, 3), t), Local.with_ymd_and_hms(2026, 3, 11, 9, 0, 0).unwrap());
    }
}
