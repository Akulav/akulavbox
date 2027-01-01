//! Link downloads (YouTube, Vimeo, SoundCloud, … anything yt-dlp supports), video-to-song conversions,
//! trims and AV1 conversions. Jobs live in the `downloads` table so they survive restarts. Each job:
//!   queued → probing → downloading → (encode_wait →) converting → processing → done | error | cancelled
//! A playlist or channel link turns into one job per entry. Finished media is encrypted into the
//! Videos or Music folder with its title, creator, date, length and cover.
//!
//! Internal jobs have urls of their own: `akulavbox:video/<fileId>` (save a video's sound as a song; with
//! `?trash=1` the video goes to the trash once the song is stored),
//! `akulavbox:trim/<fileId>?s=…&e=…&exact=0|1&copy=0|1`, `akulavbox:av1/<fileId>`.
//!
//! The table holds what must survive a restart: a job's status and details. How far a running job is and
//! how fast it goes changes every second and stays in memory (`Live`), so a download doesn't keep the
//! disk busy with it.

mod creator;
mod jobs;
pub mod links;
pub mod meta;
mod quality;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::Duration;

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::hwenc;
use super::library::ensure_system_folder;
use super::tools::{Tools, exec_text};
use crate::config::env_num;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
pub use creator::creator_link;

pub static CONVERT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^akulavbox:video/([\w-]{1,64})(\?trash=1)?$").expect("valid regex"));
pub static TRIM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^akulavbox:trim/([\w-]{1,64})\?(s=[\d.]+&e=[\d.]+&exact=[01]&copy=[01])$").expect("valid regex"));
pub static AV1_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^akulavbox:av1/([\w-]{1,64})$").expect("valid regex"));

/// Job kinds: what is downloaded, and which locked folders it lands in. 'xxx' is a video kept in the
/// opt-in XXX section instead of Videos.
pub struct Kind {
    pub media: &'static str,
    pub folder: &'static str,
    pub covers: &'static str,
}
pub const KIND_IDS: &[&str] = &["video", "xxx", "audio"];
pub fn kind_of(k: &str) -> Kind {
    match k {
        "xxx" => Kind { media: "video", folder: "xxx", covers: "xxx_covers" },
        "audio" => Kind { media: "audio", folder: "music", covers: "music_art" },
        _ => Kind { media: "video", folder: "videos", covers: "video_covers" },
    }
}

/// 'encode_wait': downloaded, waiting for its turn at the AV1 encoder (no download slot held).
pub const ACTIVE: &[&str] = &["queued", "probing", "downloading", "encode_wait", "converting", "processing"];
pub const ACTIVE_SQL: &str = "('queued', 'probing', 'downloading', 'encode_wait', 'converting', 'processing')";
const COLS: &str = "id, url, kind, status, progress, title, creator, file_id, error, speed, created_at, updated_at";

/// yt-dlp and ffmpeg as they are now.
#[derive(Clone, Default)]
pub struct Detected {
    pub ytdlp: String,
    pub ffmpeg: String,
    pub ffprobe: String,
    pub yt_version: Option<String>,
    /// A JavaScript runtime yt-dlp may use (YouTube needs one to unlock every format).
    pub js_runtime: Option<String>,
    pub ff_version: Option<String>,
    /// The CPU AV1 encoder ffmpeg has.
    pub av1: Option<&'static str>,
    /// A GPU AV1 encoder that works on this machine.
    pub hw: Option<&'static str>,
}

impl Detected {
    pub fn can_av1(&self) -> bool {
        self.hw.is_some() || self.av1.is_some()
    }
}

/// Settings read once from the environment.
pub struct Settings {
    pub parallel: usize,
    /// Finished downloads allowed to wait for the AV1 encoder (each one sits on disk meanwhile).
    pub encode_backlog: usize,
    /// Threads for the CPU AV1 encoders: half the cores by default leaves the server usable.
    pub encode_threads: usize,
    pub cores: usize,
    /// A tool that prints nothing for this long is stuck (a dead connection) and is stopped.
    pub stall: Duration,
    /// AV1 is roughly half the size of H.264 at the same quality; VIDEO_AV1=off keeps what sites serve.
    pub av1: bool,
    pub playlist_max: usize,
    pub enabled: bool,
    pub proxy: String,
}

impl Settings {
    fn load() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let threads = match std::env::var("ENCODE_THREADS").ok().as_deref() {
            Some("0") => 0,
            _ => env_num("ENCODE_THREADS", cores.div_ceil(2)).clamp(1, cores),
        };
        Self {
            parallel: env_num("DOWNLOAD_PARALLEL", 3usize).max(1),
            encode_backlog: env_num("ENCODE_BACKLOG", 4usize).max(1),
            encode_threads: threads,
            cores,
            stall: Duration::from_secs(env_num("DOWNLOAD_STALL_SECONDS", 180u64).max(5)),
            av1: std::env::var("VIDEO_AV1").ok().as_deref() != Some("off"),
            playlist_max: env_num("DOWNLOAD_PLAYLIST_MAX", 200usize).max(1),
            enabled: std::env::var("DOWNLOADS").ok().as_deref() != Some("off"),
            proxy: std::env::var("DOWNLOAD_PROXY").unwrap_or_default().trim().to_owned(),
        }
    }
}

/// Where a running job is now.
#[derive(Clone, Copy)]
pub struct Live {
    pub progress: f64,
    /// Bytes a second, for downloads.
    pub speed: Option<f64>,
}

/// A tool running for a job, for cancelling and for Server settings.
pub struct Running {
    pub name: &'static str,
    pub pid: Option<u32>,
    pub stop: Arc<Notify>,
}

pub struct Downloader {
    pub tools: Tools,
    pub settings: Settings,
    detected: RwLock<Option<Detected>>,
    detecting: tokio::sync::Mutex<()>,
    pub running: Mutex<HashMap<String, Running>>,
    live: Mutex<HashMap<String, Live>>,
    /// Jobs holding one of the download slots. A job gives its slot back while it waits for the
    /// (one-at-a-time) AV1 encoder, so downloads keep flowing meanwhile.
    slots: Mutex<HashSet<String>>,
    /// One encode at a time: AV1 encoding uses every core it is given.
    pub encoder: tokio::sync::Mutex<()>,
    pub encode_waiting: AtomicUsize,
    /// Creator pages looked up at the same time (each one runs yt-dlp).
    lookups: tokio::sync::Semaphore,
    pump: Notify,
    probing: tokio::sync::Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn describe(ytdlp: &str, ffmpeg: &str, yt: &str, help: &str, ff: &str, enc: &str, js: Option<String>) -> Detected {
    let yt_version = yt.lines().next().filter(|s| !s.is_empty()).map(str::to_owned);
    let js_runtime = if yt_version.is_some() && help.contains("--js-runtimes") { js } else { None };
    let ff_line = ff.lines().next().filter(|s| !s.is_empty());
    let av1 = ff_line.and_then(|_| {
        if enc.contains("libsvtav1") {
            Some("libsvtav1")
        } else if enc.contains("libaom-av1") {
            Some("libaom-av1")
        } else {
            None
        }
    });
    // ffprobe sits next to ffmpeg (a .js stand-in answers for both)
    let lower = ffmpeg.to_ascii_lowercase();
    let ffprobe = if [".js", ".cjs", ".mjs"].iter().any(|e| lower.ends_with(e)) {
        ffmpeg.to_owned()
    } else if lower.ends_with("ffmpeg.exe") {
        format!("{}ffprobe.exe", &ffmpeg[..ffmpeg.len() - "ffmpeg.exe".len()])
    } else if lower.ends_with("ffmpeg") {
        format!("{}ffprobe", &ffmpeg[..ffmpeg.len() - "ffmpeg".len()])
    } else {
        "ffprobe".into()
    };
    Detected {
        ytdlp: ytdlp.to_owned(),
        ffmpeg: ffmpeg.to_owned(),
        ffprobe,
        yt_version,
        js_runtime,
        ff_version: ff_line.map(|l| l.trim_start_matches("ffmpeg version").trim().split(' ').next().unwrap_or("").to_owned()),
        av1,
        hw: None,
    }
}

impl Downloader {
    pub fn new(cfg: &crate::config::Config) -> Self {
        Self {
            tools: Tools::new(&cfg.storage_dir),
            settings: Settings::load(),
            detected: RwLock::new(None),
            detecting: tokio::sync::Mutex::new(()),
            running: Mutex::new(HashMap::new()),
            live: Mutex::new(HashMap::new()),
            slots: Mutex::new(HashSet::new()),
            encoder: tokio::sync::Mutex::new(()),
            encode_waiting: AtomicUsize::new(0),
            lookups: tokio::sync::Semaphore::new(2),
            pump: Notify::new(),
            probing: tokio::sync::Mutex::new(()),
        }
    }

    /// The tools as last seen ("not there yet" before the first look).
    pub fn detected(&self) -> Detected {
        if let Some(d) = self.detected.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
            return d;
        }
        let p = self.tools.paths();
        describe(&p.ytdlp, &p.ffmpeg, "", "", "", "", None)
    }

    /// Look at yt-dlp and ffmpeg (in parallel, off the request path). `gpu`: try the GPU encoders too
    /// (a refresh from Server settings keeps the one already found).
    pub async fn detect(&self, gpu: bool) -> Detected {
        let _one = self.detecting.lock().await;
        let p = self.tools.paths();
        let t15 = Duration::from_secs(15);
        let (yt, help, ff, enc, node) = tokio::join!(
            exec_text(&p.ytdlp, &["--version"], t15),
            exec_text(&p.ytdlp, &["--help"], Duration::from_secs(30)),
            exec_text(&p.ffmpeg, &["-version"], t15),
            exec_text(&p.ffmpeg, &["-hide_banner", "-encoders"], t15),
            exec_text("node", &["--version"], t15),
        );
        let js = if node.is_empty() { None } else { Some("node".to_owned()) };
        let mut d = describe(&p.ytdlp, &p.ffmpeg, &yt, &help, &ff, &enc, js);
        let previous = self.detected.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        d.hw = if ff.is_empty() {
            None
        } else if gpu || previous.as_ref().is_none_or(|t| t.ffmpeg != p.ffmpeg) {
            hwenc::pick(&p.ffmpeg, &enc).await
        } else {
            previous.and_then(|t| t.hw)
        };
        *self.detected.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(d.clone());
        d
    }

    pub fn status(&self) -> Value {
        let t = self.detected();
        let s = self.tools.state();
        let en = self.settings.enabled;
        json!({
            "enabled": en, "available": en && t.yt_version.is_some(), "ytdlp": t.yt_version, "ffmpeg": t.ff_version,
            "av1": self.settings.av1 && t.can_av1(),
            // "Convert to AV1" on a library video only needs the encoder (VIDEO_AV1=off is about downloads)
            "convert": en && t.ff_version.is_some(), "encode_av1": en && t.can_av1(),
            "encoder": hwenc::label(t.hw.or(t.av1)), "installing": s.installing, "step": s.step, "error": s.error,
            "autoInstall": self.tools.auto,
        })
    }

    /// Start the next queued jobs.
    pub fn kick(&self) {
        self.pump.notify_one();
    }

    pub fn set_live(&self, id: &str, now: Live) {
        lock(&self.live).insert(id.to_owned(), now);
    }

    pub fn clear_live(&self, id: &str) {
        lock(&self.live).remove(id);
    }

    /// Put the running jobs' progress into rows read from the table.
    pub fn add_live(&self, rows: &mut [Value]) {
        let live = lock(&self.live);
        for r in rows.iter_mut().filter(|r| r["status"].as_str().is_some_and(|s| ACTIVE.contains(&s))) {
            if let Some(l) = r["id"].as_str().and_then(|id| live.get(id)).copied() {
                r["progress"] = json!(l.progress);
                r["speed"] = json!(l.speed);
            }
        }
    }

    pub fn release_slot(&self, id: &str) {
        if lock(&self.slots).remove(id) {
            self.kick();
        }
    }
}

/// What the downloader is doing now, for Server settings: jobs by status and the tools running.
pub async fn work(state: &AppState) -> Value {
    let jobs = state
        .db
        .call(|c| {
            let mut m = serde_json::Map::new();
            for r in
                crate::db::all(c, &format!("SELECT status, COUNT(*) AS n FROM downloads WHERE status IN {ACTIVE_SQL} GROUP BY status"), [])?
            {
                m.insert(crate::js::string(r.get("status")), r["n"].clone());
            }
            Ok(Value::Object(m))
        })
        .await
        .unwrap_or_else(|_| json!({}));
    let d = &state.jobs.downloader;
    let procs: Vec<(String, u32)> = lock(&d.running).values().filter_map(|r| r.pid.map(|p| (r.name.to_owned(), p))).collect();
    let mut sys = sysinfo::System::new();
    let pids: Vec<sysinfo::Pid> = procs.iter().map(|(_, p)| sysinfo::Pid::from_u32(*p)).collect();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&pids), true);
    let processes: Vec<Value> = procs
        .iter()
        .map(|(name, pid)| json!({ "name": name, "pid": pid, "rss": sys.process(sysinfo::Pid::from_u32(*pid)).map(sysinfo::Process::memory) }))
        .collect();
    let threads = if d.settings.encode_threads == 0 { d.settings.cores } else { d.settings.encode_threads };
    json!({ "jobs": jobs, "processes": processes, "encode_threads": threads })
}

/// Start the tools (install, detect, daily update) and the job pump. Jobs that were running when the
/// server stopped are queued again; link downloads continue from yt-dlp's partial files.
pub fn start(state: &AppState) {
    let st = state.clone();
    tokio::spawn(async move {
        let d = &st.jobs.downloader;
        let resumable = st
            .db
            .call(|c| {
                c.execute(
                    &format!("UPDATE downloads SET status = 'queued', progress = 0, speed = NULL WHERE status IN {ACTIVE_SQL} AND status != 'queued'"),
                    [],
                )?;
                // link downloads still queued keep their work folder: yt-dlp resumes their partial files
                let ids: std::collections::HashSet<String> = c
                    .prepare("SELECT id, url FROM downloads WHERE status = 'queued'")?
                    .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                    .filter_map(Result::ok)
                    .filter(|(_, url)| !is_internal(url))
                    .map(|(id, _)| id)
                    .collect();
                Ok(ids)
            })
            .await
            .unwrap_or_default();
        if let Ok(entries) = std::fs::read_dir(&st.cfg.temp_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("creator-") || name.strip_prefix("dl-").is_some_and(|id| !resumable.contains(id)) {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        d.detect(true).await;
        pump_loop(st.clone());
        d.kick();
        probe_soon(&st);
        creator::fill_in(&st);
        if d.tools.auto {
            d.tools.ensure(false).await;
            d.detect(false).await;
            d.kick();
            tokio::time::sleep(Duration::from_secs(60)).await;
            loop {
                d.tools.update().await;
                tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
            }
        }
    });
    // codecs of videos uploaded by hand, every half hour
    let st = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30 * 60)).await;
            jobs::probe_missing(&st).await;
        }
    });
}

/// After an upload into Videos: look at it soon (uploads come in batches).
pub fn probe_soon(state: &AppState) {
    let st = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        jobs::probe_missing(&st).await;
    });
}

/// Fill the download slots with queued jobs whenever something changes.
fn pump_loop(state: AppState) {
    tokio::spawn(async move {
        let d = &state.jobs.downloader;
        loop {
            d.pump.notified().await;
            loop {
                if lock(&d.slots).len() >= d.settings.parallel {
                    break;
                }
                let t = d.detected();
                let available = d.settings.enabled && t.yt_version.is_some();
                let convert = d.settings.enabled && t.ff_version.is_some();
                if !available && !convert {
                    break;
                }
                // without yt-dlp (still installing) only conversions can run
                let filter = if available { "" } else { "AND url LIKE 'akulavbox:%'" };
                let next = state
                    .db
                    .call(move |c| {
                        let id: Option<String> = c
                            .query_row(
                                &format!("SELECT id FROM downloads WHERE status = 'queued' {filter} ORDER BY created_at, rowid LIMIT 1"),
                                [],
                                |r| r.get(0),
                            )
                            .optional()?;
                        if let Some(id) = &id {
                            // claimed before the work starts
                            update(c, id, &[("status", json!("probing"))])?;
                        }
                        Ok(id)
                    })
                    .await
                    .ok()
                    .flatten();
                let Some(id) = next else { break };
                lock(&d.slots).insert(id.clone());
                let st = state.clone();
                tokio::spawn(async move {
                    if let Err(e) = jobs::run(&st, &id).await
                        && !e.cancelled
                    {
                        let jid = id.clone();
                        let msg = crate::util::take_chars(&e.message, 500);
                        let _ = st
                            .db
                            .call(move |c| {
                                if job_status(c, &jid)?.as_deref() != Some("cancelled") {
                                    update(c, &jid, &[("status", json!("error")), ("speed", Value::Null), ("error", json!(msg))])?;
                                }
                                Ok(())
                            })
                            .await;
                    }
                    lock(&st.jobs.downloader.running).remove(&id);
                    st.jobs.downloader.clear_live(&id);
                    st.jobs.downloader.release_slot(&id);
                    st.jobs.downloader.kick();
                });
            }
        }
    });
}

/// Update a job's columns (names are ours, never input), and its updated_at.
pub fn update(c: &Connection, id: &str, fields: &[(&str, Value)]) -> rusqlite::Result<()> {
    let sets: Vec<String> = fields.iter().map(|(k, _)| format!("{k} = ?")).collect();
    let mut args: Vec<rusqlite::types::Value> = fields.iter().map(|(_, v)| super::library::sql_value(v)).collect();
    args.push(rusqlite::types::Value::Text(id.to_owned()));
    c.execute(
        &format!("UPDATE downloads SET {}, updated_at = datetime('now') WHERE id = ?", sets.join(", ")),
        rusqlite::params_from_iter(args),
    )?;
    Ok(())
}

pub fn job_status(c: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    c.prepare_cached("SELECT status FROM downloads WHERE id = ?")?.query_row([id], |r| r.get(0)).optional()
}

pub fn add_job(c: &Connection, owner: &str, url: &str, kind: &str, title: Option<&str>) -> rusqlite::Result<String> {
    let id = crate::util::uuid();
    c.execute(
        "INSERT INTO downloads (id, owner_id, url, kind, status, progress, title, created_at, updated_at)
         VALUES (?, ?, ?, ?, 'queued', 0, ?, datetime('now'), datetime('now'))",
        params![id, owner, url, kind, title],
    )?;
    Ok(id)
}

fn base_name(filename: &str) -> String {
    filename.rfind('.').filter(|i| *i > 0).map_or_else(|| filename.to_owned(), |i| filename[..i].to_owned())
}

fn title_or_name(v: &Value) -> String {
    let t = crate::js::string(v.get("title").filter(|x| crate::js::truthy(Some(x))));
    if t.is_empty() { base_name(&crate::js::string(v.get("filename"))) } else { t }
}

/// Videos one request may queue.
pub const BATCH_MAX: usize = 5000;

/// The internal jobs of an account that aren't finished yet, by url.
fn open_jobs(c: &Connection, owner: &str) -> rusqlite::Result<HashSet<String>> {
    c.prepare_cached(&format!("SELECT url FROM downloads WHERE owner_id = ? AND status IN {ACTIVE_SQL} AND url LIKE 'akulavbox:%'"))?
        .query_map([owner], |r| r.get(0))?
        .collect()
}

/// Queue "save as song" for videos the account owns. `trash`: move each video to the trash once its song
/// is stored. Videos already waiting are skipped. Returns (the new job ids, skipped).
pub fn add_conversions(c: &Connection, owner: &str, file_ids: &[String], trash: bool) -> AppResult<(Vec<String>, i64)> {
    let videos = ensure_system_folder(c, owner, "videos")?;
    let open = open_jobs(c, owner)?;
    let mut ids = Vec::new();
    let mut skipped = 0;
    let mut seen = HashSet::new();
    for fid in file_ids.iter().filter(|f| seen.insert(f.as_str())).take(BATCH_MAX) {
        let v = crate::db::one(
            c,
            "SELECT f.id, f.filename, m.title FROM files f LEFT JOIN media_meta m ON m.file_id = f.id
             WHERE f.id = ? AND f.owner_id = ? AND f.folder_id = ? AND f.trashed_at IS NULL",
            params![fid, owner, videos],
        )?;
        let Some(v) = v else { continue };
        let (keep, drop) = (format!("akulavbox:video/{fid}"), format!("akulavbox:video/{fid}?trash=1"));
        if open.contains(&keep) || open.contains(&drop) {
            skipped += 1;
            continue;
        }
        ids.push(add_job(c, owner, if trash { &drop } else { &keep }, "audio", Some(&title_or_name(&v)))?);
    }
    Ok((ids, skipped))
}

/// My video sections: folder id → job kind (the XXX folder only once the section was used).
fn video_sections(c: &Connection, owner: &str) -> AppResult<HashMap<String, &'static str>> {
    let mut out = HashMap::new();
    out.insert(ensure_system_folder(c, owner, "videos")?, "video");
    let xxx: Option<String> = crate::db::scalar(c, "SELECT id FROM folders WHERE owner_id = ? AND system_key = 'xxx'", [owner])?;
    if let Some(x) = xxx {
        out.insert(x, "xxx");
    }
    Ok(out)
}

/// Queue a trim of one of my videos or songs: keep start..end (seconds). `exact` re-encodes so the cut
/// lands exactly; otherwise it cuts at the nearest keyframe, instant and lossless. `copy` keeps the
/// original and saves a new item.
pub fn add_trim(c: &Connection, owner: &str, file_id: &str, start: f64, end: f64, exact: bool, copy: bool) -> AppResult<String> {
    let s = if start.is_finite() { start.max(0.0) } else { 0.0 };
    if !end.is_finite() || end <= s + 0.2 {
        return Err(AppError::bad("Choose an end after the start (at least a fraction of a second)."));
    }
    let mut sections = video_sections(c, owner)?;
    sections.insert(ensure_system_folder(c, owner, "music")?, "audio");
    let v = crate::db::one(
        c,
        "SELECT f.id, f.filename, f.folder_id, m.title, m.duration FROM files f LEFT JOIN media_meta m ON m.file_id = f.id
         WHERE f.id = ? AND f.owner_id = ? AND f.trashed_at IS NULL",
        [file_id, owner],
    )?;
    let kind = v.as_ref().and_then(|v| sections.get(v["folder_id"].as_str().unwrap_or("")).copied());
    let (Some(v), Some(kind)) = (v, kind) else { return Err(AppError::bad("That video or song is no longer in your library.")) };
    if let Some(d) = v["duration"].as_f64().filter(|d| *d > 0.0)
        && s >= d
    {
        return Err(AppError::bad(format!("The start is after the end of the {}.", if kind == "audio" { "song" } else { "video" })));
    }
    let url =
        format!("akulavbox:trim/{}?s={s:.3}&e={end:.3}&exact={}&copy={}", crate::js::string(v.get("id")), u8::from(exact), u8::from(copy));
    Ok(add_job(c, owner, &url, kind, Some(&title_or_name(&v)))?)
}

/// Queue "convert to AV1" for videos the account owns. Videos already AV1, and ones already waiting,
/// are skipped. Returns (ids, skipped).
pub fn add_av1(c: &Connection, owner: &str, file_ids: &[String]) -> AppResult<(Vec<String>, i64)> {
    let sections = video_sections(c, owner)?;
    let open = open_jobs(c, owner)?;
    let mut ids = Vec::new();
    let mut skipped = 0;
    let mut seen = HashSet::new();
    for fid in file_ids.iter().filter(|f| seen.insert(f.as_str())).take(BATCH_MAX) {
        let v = crate::db::one(
            c,
            "SELECT f.id, f.filename, f.folder_id, m.title, m.video_codec FROM files f LEFT JOIN media_meta m ON m.file_id = f.id
             WHERE f.id = ? AND f.owner_id = ? AND f.trashed_at IS NULL",
            [fid, owner],
        )?;
        let Some(v) = v else { continue };
        let Some(kind) = sections.get(v["folder_id"].as_str().unwrap_or("")).copied() else { continue };
        let url = format!("akulavbox:av1/{}", crate::js::string(v.get("id")));
        if v["video_codec"].as_str() == Some("av1") || open.contains(&url) {
            skipped += 1;
            continue;
        }
        ids.push(add_job(c, owner, &url, kind, Some(&title_or_name(&v)))?);
    }
    Ok((ids, skipped))
}

/// Re-queue an internal job (a retry from the downloads list) after checking ownership.
pub fn add_internal(c: &Connection, owner: &str, url: &str) -> AppResult<Option<String>> {
    if let Some(m) = CONVERT_RE.captures(url) {
        return Ok(add_conversions(c, owner, &[m[1].to_owned()], m.get(2).is_some())?.0.into_iter().next());
    }
    if let Some(m) = AV1_RE.captures(url) {
        return Ok(add_av1(c, owner, &[m[1].to_owned()])?.0.into_iter().next());
    }
    if let Some(m) = TRIM_RE.captures(url) {
        let q: HashMap<String, String> = url::form_urlencoded::parse(m[2].as_bytes()).into_owned().collect();
        let num = |k: &str| q.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let flag = |k: &str| q.get(k).map(String::as_str) == Some("1");
        return Ok(add_trim(c, owner, &m[1], num("s"), num("e"), flag("exact"), flag("copy")).ok());
    }
    Ok(None)
}

pub fn is_internal(url: &str) -> bool {
    CONVERT_RE.is_match(url) || TRIM_RE.is_match(url) || AV1_RE.is_match(url)
}

/// Every unfinished job (a long playlist must not be cut off) plus the 60 most recent finished ones.
pub fn list_jobs(c: &Connection, owner: &str, kind: Option<&str>) -> rusqlite::Result<Vec<Value>> {
    let k = if kind.is_some() { "AND kind = ?" } else { "" };
    let args: Vec<&str> = std::iter::once(owner).chain(kind).collect();
    let open = crate::db::all(
        c,
        &format!("SELECT {COLS}, rowid AS _r FROM downloads WHERE owner_id = ? {k} AND status IN {ACTIVE_SQL} LIMIT 2000"),
        rusqlite::params_from_iter(&args),
    )?;
    let done = crate::db::all(
        c,
        &format!(
            "SELECT {COLS}, rowid AS _r FROM downloads WHERE owner_id = ? {k} AND status NOT IN {ACTIVE_SQL} ORDER BY created_at DESC, rowid DESC LIMIT 60"
        ),
        rusqlite::params_from_iter(&args),
    )?;
    let mut all: Vec<Value> = open.into_iter().chain(done).collect();
    all.sort_by(|a, b| {
        let (ca, cb) = (a["created_at"].as_str().unwrap_or(""), b["created_at"].as_str().unwrap_or(""));
        cb.cmp(ca).then_with(|| b["_r"].as_i64().cmp(&a["_r"].as_i64()))
    });
    for j in &mut all {
        if let Some(o) = j.as_object_mut() {
            o.remove("_r");
        }
    }
    Ok(all)
}

/// Cancel a running job (its tool is stopped), or forget a finished one.
pub fn cancel(state: &AppState, c: &Connection, id: &str, owner: &str) -> rusqlite::Result<bool> {
    let Some(status): Option<String> =
        c.query_row("SELECT status FROM downloads WHERE id = ? AND owner_id = ?", [id, owner], |r| r.get(0)).optional()?
    else {
        return Ok(false);
    };
    if ACTIVE.contains(&status.as_str()) {
        update(c, id, &[("status", json!("cancelled")), ("error", Value::Null)])?;
        if let Some(r) = lock(&state.jobs.downloader.running).get(id) {
            r.stop.notify_one();
        }
    } else {
        c.execute("DELETE FROM downloads WHERE id = ?", [id])?;
    }
    Ok(true)
}

pub fn clear_finished(c: &Connection, owner: &str) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM downloads WHERE owner_id = ? AND status IN ('done', 'error', 'cancelled', 'expanded')", [owner])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversion_remembers_what_to_do_with_the_video() {
        let trash = |url: &str| CONVERT_RE.captures(url).map(|m| (m[1].to_owned(), m.get(2).is_some()));
        assert_eq!(trash("akulavbox:video/abc-1"), Some(("abc-1".into(), false)));
        assert_eq!(trash("akulavbox:video/abc-1?trash=1"), Some(("abc-1".into(), true)));
        assert_eq!(trash("akulavbox:video/abc-1?trash=0"), None);
        assert!(!is_internal("akulavbox:video/../x"));
    }
}
