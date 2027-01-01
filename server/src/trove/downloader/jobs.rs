//! Running one job: a link download, a video-to-song conversion, a trim or an AV1 conversion. Each runs
//! in a private work folder (temp/dl-<id>) that is removed afterwards.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::Notify;

use super::meta::{clean_title, creator_of, creator_page, fmt_bytes, iso_date, tags_of};
use super::{ACTIVE_SQL, AV1_RE, CONVERT_RE, Detected, Live, Running, TRIM_RE, add_job, job_status, kind_of, links, quality, update};
use crate::state::AppState;
use crate::trove::library::{ensure_system_folder, insert_meta, meta_of};
use crate::trove::storage::{FileRow, decrypt_ends, decrypt_to, own_file, replace_file, store_file};
use crate::trove::tools::{command, exec_text};
use crate::trove::{collections, mime, thumbs, trash};

/// Why a job stopped.
#[derive(Debug)]
pub struct JobError {
    pub message: String,
    pub cancelled: bool,
    pub network: bool,
}

impl JobError {
    fn new(m: impl Into<String>) -> Self {
        Self { message: m.into(), cancelled: false, network: false }
    }
    fn cancelled() -> Self {
        Self { message: "Cancelled".into(), cancelled: true, network: false }
    }
}

impl From<crate::error::AppError> for JobError {
    fn from(e: crate::error::AppError) -> Self {
        Self::new(e.message)
    }
}
impl From<std::io::Error> for JobError {
    fn from(e: std::io::Error) -> Self {
        Self::new(e.to_string())
    }
}

type JobResult<T> = Result<T, JobError>;

async fn set(state: &AppState, id: &str, fields: Vec<(&'static str, Value)>) {
    let jid = id.to_owned();
    let new_step = fields.iter().any(|(k, _)| *k == "progress");
    let _ = state.db.call(move |c| Ok(update(c, &jid, &fields)?)).await;
    if new_step {
        // the table is right again until the next progress line
        state.jobs.downloader.clear_live(id);
    }
}

async fn throw_if_cancelled(state: &AppState, id: &str) -> JobResult<()> {
    let jid = id.to_owned();
    let s = state.db.call(move |c| Ok(job_status(c, &jid)?)).await.ok().flatten();
    if s.as_deref() == Some("cancelled") { Err(JobError::cancelled()) } else { Ok(()) }
}

async fn db<R: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&mut rusqlite::Connection) -> crate::error::AppResult<R> + Send + 'static,
) -> JobResult<R> {
    Ok(state.db.call(f).await?)
}

/// Run a tool for a job: its stdout (or each line to `on_line`), or the last error line it printed.
/// A tool that prints nothing for `stall` is a dead connection and is stopped.
async fn spawn_for(
    state: &AppState,
    job_id: &str,
    bin: &str,
    args: Vec<String>,
    name: &'static str,
    stall: Option<Duration>,
    mut on_line: Option<&mut (dyn FnMut(&str) + Send)>,
) -> JobResult<String> {
    let mut cmd = command(bin, &args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| JobError::new(format!("Couldn’t run {name}: {e}")))?;
    let stop = Arc::new(Notify::new());
    state
        .jobs
        .downloader
        .running
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(job_id.to_owned(), Running { name, pid: child.id(), stop: Arc::clone(&stop) });
    let mut lines = child.stdout.take().map(|s| BufReader::new(s).lines());
    let mut stderr = child.stderr.take();
    let (mut out, mut err) = (String::new(), String::new());
    let (mut out_done, mut err_done) = (lines.is_none(), stderr.is_none());
    let mut stalled = false;
    let mut buf = vec![0u8; 4096];
    let limit = stall.unwrap_or(Duration::from_secs(365 * 86400));
    while !(out_done && err_done) {
        tokio::select! {
            l = async { lines.as_mut().expect("piped").next_line().await }, if !out_done => match l {
                Ok(Some(line)) => match on_line.as_mut() {
                    Some(f) => f(line.trim()),
                    None => { out.push_str(&line); out.push('\n'); }
                },
                _ => out_done = true,
            },
            n = async { stderr.as_mut().expect("piped").read(&mut buf).await }, if !err_done => match n {
                Ok(0) | Err(_) => err_done = true,
                Ok(n) => {
                    err.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if err.len() > 8000 {
                        let cut = err.len() - 4000;
                        let cut = (cut..err.len()).find(|i| err.is_char_boundary(*i)).unwrap_or(0);
                        err.drain(..cut);
                    }
                }
            },
            () = stop.notified() => { let _ = child.start_kill(); break; }
            () = tokio::time::sleep(limit) => { stalled = true; let _ = child.start_kill(); break; }
        }
    }
    let status = child.wait().await;
    if throw_if_cancelled(state, job_id).await.is_err() {
        return Err(JobError::cancelled());
    }
    if stalled {
        return Err(JobError {
            message: format!("The connection stalled (nothing arrived for {} minutes)", (limit.as_secs_f64() / 60.0).round()),
            cancelled: false,
            network: true,
        });
    }
    match status {
        Ok(s) if s.success() => Ok(out),
        s => {
            let last = err
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .rev()
                .find(|l| l.contains("ERROR"))
                .or_else(|| err.trim().lines().last())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{name} exited with {}", s.map(|s| s.to_string()).unwrap_or_default()));
            let last = last.trim_start_matches("ERROR:").trim_start();
            let last = Regex::new(r"^\[[^\]]+\]\s*").map(|r| r.replace(last, "").into_owned()).unwrap_or_else(|_| last.to_owned());
            Err(JobError::new(crate::util::take_chars(&last, 400)))
        }
    }
}

/// yt-dlp asks for cookies on age-restricted, members-only and region-checked videos.
fn explain(e: JobError, had_cookies: bool) -> JobError {
    let needs = Regex::new(
        r"(?i)sign in|confirm your age|age[- ]restrict|age[- ]verif|inappropriate|--cookies|log ?in to|login required|members[- ]only|private video|not a bot",
    )
    .is_ok_and(|r| r.is_match(&e.message));
    if e.cancelled || !needs {
        return e;
    }
    let hint = if had_cookies {
        " Your saved sign-in cookies may have expired: export fresh ones in Trove settings → Link downloads."
    } else {
        " Save your browser’s sign-in cookies in Trove settings → Link downloads, then try again."
    };
    let head = Regex::new(r" Use --cookies| See https?://")
        .ok()
        .and_then(|r| r.split(&e.message).next().map(str::to_owned))
        .unwrap_or_else(|| e.message.clone());
    JobError { message: crate::util::take_chars(&format!("{}{hint}", head.trim()), 500), ..e }
}

pub async fn run(state: &AppState, id: &str) -> JobResult<()> {
    let jid = id.to_owned();
    let job = db(state, move |c| Ok(crate::db::one(c, "SELECT * FROM downloads WHERE id = ?", [&jid])?)).await?;
    let Some(job) = job else { return Ok(()) };
    let owner = crate::js::string(job.get("owner_id"));
    let o = owner.clone();
    let jid = id.to_owned();
    let alive = db(state, move |c| {
        let alive = crate::db::scalar::<i64>(c, "SELECT 1 FROM users WHERE id = ?", [&o])?.is_some();
        if !alive {
            c.execute("DELETE FROM downloads WHERE id = ?", [&jid])?;
        }
        Ok(alive)
    })
    .await?;
    if !alive {
        return Ok(());
    }
    let work = state.cfg.temp_dir.join(format!("dl-{id}"));
    let url = crate::js::string(job.get("url"));
    if super::is_internal(&url) {
        let _ = tokio::fs::remove_dir_all(&work).await;
    } else {
        // a link download interrupted by a restart resumes from yt-dlp's partial files
        keep_partials(&work);
    }
    tokio::fs::create_dir_all(&work).await?;
    let kind = crate::js::string(job.get("kind"));
    let r = if CONVERT_RE.is_match(&url) {
        convert_video(state, id, &owner, &url, &work).await
    } else if TRIM_RE.is_match(&url) {
        trim_media(state, id, &owner, &url, &kind, &work).await
    } else if AV1_RE.is_match(&url) {
        encode_av1(state, id, &owner, &url, &work).await
    } else {
        download(state, id, &owner, &url, &kind, &work).await
    };
    let _ = tokio::fs::remove_dir_all(&work).await;
    r
}

/// Whether a file in a work folder is yt-dlp's unfinished download (`.part`, and `.ytdl` for its
/// fragment state), which `--continue` picks up where it stopped.
fn is_partial(name: &str) -> bool {
    name.ends_with(".part") || name.ends_with(".ytdl") || name.contains(".part-Frag")
}

/// Empty a work folder except for partial downloads (a stale cookie copy or thumbnail goes).
fn keep_partials(work: &Path) {
    let Ok(entries) = std::fs::read_dir(work) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        } else if !is_partial(&e.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// The library item that already came from this source, in the same section.
fn already_have(c: &rusqlite::Connection, owner: &str, folder: &str, source: &str) -> rusqlite::Result<Option<String>> {
    crate::db::scalar(
        c,
        "SELECT f.id FROM media_meta m JOIN files f ON f.id = m.file_id
         WHERE m.owner_id = ? AND m.source_id = ? AND f.folder_id = ? AND f.trashed_at IS NULL LIMIT 1",
        [owner, source, folder],
    )
}

/// Fill in tags on an item that came from this source before it had any (re-pasting repairs it).
fn fill_missing_tags(c: &rusqlite::Connection, file_id: &str, info: &Value) -> rusqlite::Result<()> {
    let tags = tags_of(info);
    if !tags.is_empty() {
        c.execute(
            "UPDATE media_meta SET tags = ?, updated_at = datetime('now') WHERE file_id = ? AND (tags IS NULL OR tags = '' OR tags = '[]')",
            [json!(tags).to_string(), file_id.to_owned()],
        )?;
    }
    Ok(())
}

/// Store a cover image next to the media it belongs to; a missing cover is fine.
async fn store_cover(state: &AppState, owner: &str, key: &'static str, src: &Path, title: &str) -> Option<String> {
    let ext = src.extension().map_or_else(|| ".jpg".to_owned(), |e| format!(".{}", e.to_string_lossy().to_lowercase()));
    let name = format!("{title} cover{ext}");
    let o = owner.to_owned();
    let folder = state.db.call(move |c| ensure_system_folder(c, &o, key)).await.ok()?;
    let cover = store_file(state, owner, Some(&folder), src, &name, &mime::guess(&name, None)).await.ok()?;
    let id = cover.id.clone();
    thumbs::warm(state, cover);
    Some(id)
}

/// Before every `-i` (and for ffprobe): only this one local file, and only as a real media container. A
/// "video" may really be a playlist (HLS, DASH, concat, SDP) naming addresses in the server's network or
/// other files on its disk, which ffmpeg would open.
const SAFE_INPUT: [&str; 4] = [
    "-protocol_whitelist",
    "file,pipe",
    "-format_whitelist",
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,flv,live_flv,asf,mpegts,mpeg,mpegvideo,ogg,mp3,wav,w64,flac,aac,ac3,eac3,aiff,caf,amr,dts,ape,wv,tta,\
     au,h264,hevc,m4v,av1,obu,ivf,dv,gxf,mxf,nut,rm,swf,wtv,yuv4mpegpipe,mjpeg,h263,vc1,dirac",
];

/// What ffprobe says about a local file: `args` choose the entries (printed as bare values).
async fn probe(t: &Detected, file: &str, args: &[&str], timeout: u64) -> String {
    if t.ff_version.is_none() {
        return String::new();
    }
    let mut all = vec!["-v", "error"];
    all.extend(SAFE_INPUT);
    all.extend(args);
    all.push(file);
    exec_text(&t.ffprobe, &all, Duration::from_secs(timeout)).await
}

/// How long a media file plays, in seconds.
async fn length_of(t: &Detected, file: &str) -> Option<f64> {
    probe(t, file, &["-show_entries", "format=duration", "-of", "csv=p=0"], 30).await.trim().parse().ok().filter(|v| *v > 0.0)
}

/// Width and height of a video's first video stream.
async fn video_size(t: &Detected, file: &Path) -> Option<(i64, i64)> {
    let args = ["-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"];
    let out = probe(t, &file.to_string_lossy(), &args, 30).await;
    let (w, h) = out.lines().next()?.split_once('x')?;
    let h: String = h.chars().take_while(char::is_ascii_digit).collect();
    Some((w.trim().parse().ok()?, h.parse().ok()?))
}

/// Codec of a video's first video stream ("av1", "h264", …), or ''.
async fn codec_of(t: &Detected, file: &Path) -> String {
    let args = ["-select_streams", "v:0", "-show_entries", "stream=codec_name", "-of", "csv=p=0"];
    let out = probe(t, &file.to_string_lossy(), &args, 30).await;
    crate::util::take_chars(out.lines().next().unwrap_or("").trim(), 32)
}

fn size_fields(size: Option<(i64, i64)>) -> Vec<(&'static str, Value)> {
    size.map_or_else(Vec::new, |(w, h)| vec![("width", json!(w)), ("height", json!(h))])
}

/// Link a song to its artwork.
fn set_song_cover(c: &rusqlite::Connection, file_id: &str, cover: Option<&str>) -> rusqlite::Result<()> {
    if let Some(cv) = cover {
        c.execute("INSERT OR REPLACE INTO song_covers (file_id, cover_file_id) VALUES (?, ?)", [file_id, cv])?;
    }
    Ok(())
}

/// Keeps a job's progress (in memory) from the lines its tool prints, at most every half second.
fn progress_writer(state: &AppState, id: &str, parse: impl Fn(&str) -> Option<Live> + Send) -> impl FnMut(&str) + Send {
    let st = state.clone();
    let id = id.to_owned();
    let mut last: Option<Instant> = None;
    move |line: &str| {
        if last.is_some_and(|l| l.elapsed() < Duration::from_millis(500)) {
            return;
        }
        let Some(now) = parse(line) else { return };
        last = Some(Instant::now());
        st.jobs.downloader.set_live(&id, now);
    }
}

/// What yt-dlp needs to reach a site, whatever it is asked for.
pub(super) fn site_args(settings: &super::Settings, t: &Detected, cookies: Option<&Path>) -> Vec<String> {
    let mut args: Vec<String> = vec!["--no-warnings".into()];
    if let Some(c) = cookies {
        args.extend(["--cookies".into(), c.to_string_lossy().into_owned()]);
    }
    if !settings.proxy.is_empty() {
        args.extend(["--proxy".into(), settings.proxy.clone()]);
    }
    // YouTube needs a JavaScript runtime to unlock every format
    if let Some(js) = &t.js_runtime {
        args.extend(["--js-runtimes".into(), js.clone()]);
    }
    // --socket-timeout: a dead connection fails in 30 s instead of yt-dlp's long retries
    args.extend(["--socket-timeout".into(), "30".into()]);
    args
}

/// yt-dlp's details with the qualities only the page names (see `quality`), saved for
/// `--load-info-json`, or None when there are none to add. yt-dlp fetches the page, so the account's
/// cookies and the proxy apply. Only a cancelled job is an error: without the page, the download goes on
/// with what yt-dlp found.
async fn more_qualities(
    state: &AppState,
    id: &str,
    t: &Detected,
    common: &[String],
    url: &str,
    info: &Value,
    work: &Path,
) -> JobResult<Option<PathBuf>> {
    if !quality::unlabelled(info) {
        return Ok(None);
    }
    let mut args = common.to_vec();
    args.extend(["--simulate", "--no-playlist", "--dump-pages", "--", url].map(String::from));
    let out = match spawn_for(state, id, &t.ytdlp, args, "yt-dlp", Some(Duration::from_secs(120)), None).await {
        Ok(out) => out,
        Err(e) if e.cancelled => return Err(e),
        Err(_) => String::new(),
    };
    let mut better = info.clone();
    quality::add_from_page(&mut better, &quality::pages(&out));
    let file = work.join("details.json");
    std::fs::write(&file, better.to_string())?;
    Ok(Some(file))
}

async fn download(state: &AppState, id: &str, owner: &str, url: &str, kind_id: &str, work: &Path) -> JobResult<()> {
    let d = &state.jobs.downloader;
    let target = kind_of(kind_id);
    let audio = target.media == "audio";
    let t = d.detected();
    if t.yt_version.is_none() {
        return Err(JobError::new("The downloader isn’t ready yet."));
    }
    let cookie_file = crate::trove::cookies::write_for(&state.cfg, owner, work);
    let common = site_args(&d.settings, &t, cookie_file.as_deref());
    let o = owner.to_owned();
    let folder = db(state, move |c| ensure_system_folder(c, &o, target.folder)).await?;

    // checked again here, not only when pasted: playlist entries come from the site, and a name may
    // point somewhere else by now
    if let Some(p) = links::check_link(url, !d.settings.proxy.is_empty()).await {
        return Err(JobError::new(p));
    }

    // 1. the link's details (playlists only list their entries; a big channel can take a while)
    let mut args = common.clone();
    args.extend(["-J", "--flat-playlist", "--"].map(String::from));
    args.push(url.to_owned());
    let stall = d.settings.stall.max(Duration::from_secs(300));
    let raw = spawn_for(state, id, &t.ytdlp, args, "yt-dlp", Some(stall), None).await.map_err(|e| explain(e, cookie_file.is_some()))?;
    let info: Value = serde_json::from_str(&raw).map_err(|_| JobError::new("yt-dlp’s answer couldn’t be read."))?;

    if info["_type"].as_str() == Some("playlist") || info["entries"].is_array() {
        return expand_playlist(state, id, owner, kind_id, &folder, &info, audio).await;
    }

    let title =
        clean_title(&crate::js::string(if audio && crate::js::truthy(info.get("track")) { info.get("track") } else { info.get("title") }));
    let creator = creator_of(&info, audio);
    let extractor = [info.get("extractor_key"), info.get("extractor")]
        .into_iter()
        .flatten()
        .find(|v| crate::js::truthy(Some(v)))
        .map_or_else(|| "web".to_owned(), |v| crate::js::string(Some(v)));
    let source_id =
        format!("{extractor}:{}", if crate::js::truthy(info.get("id")) { crate::js::string(info.get("id")) } else { url.to_owned() });
    set(state, id, vec![("title", json!(title)), ("creator", json!(creator)), ("status", json!("downloading"))]).await;

    // already have it? link the existing copy instead of downloading again
    let (o, f, s, i) = (owner.to_owned(), folder.clone(), source_id.clone(), info.clone());
    let existing = db(state, move |c| {
        let e = already_have(c, &o, &f, &s)?;
        if let Some(e) = &e {
            fill_missing_tags(c, e, &i)?;
        }
        Ok(e)
    })
    .await?;
    if let Some(e) = existing {
        set(
            state,
            id,
            vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(e)), ("error", json!("Already in your library"))],
        )
        .await;
        return Ok(());
    }

    // what is left of the account's storage
    let o = owner.to_owned();
    let left = db(state, move |c| Ok(crate::apps::room(c, &o)?)).await?;
    let approx = info["filesize"].as_f64().filter(|n| *n > 0.0).or_else(|| info["filesize_approx"].as_f64()).unwrap_or(0.0);
    if approx > 0.0 && approx > left as f64 {
        return Err(JobError::new("Not enough storage left for this download"));
    }

    // 2. download into the job's private work folder
    // a site yt-dlp doesn't know may offer better qualities than the one it found
    let mut details = if audio { None } else { more_qualities(state, id, &t, &common, url, &info, work).await? };
    // a file per quality: a job resumed after a restart must not continue one quality's partial file with
    // another's data
    let media_name = if details.is_some() { "media.%(height)sp.%(ext)s" } else { "media.%(ext)s" };

    let ff = t.ff_version.is_some();
    let mut base: Vec<String> = vec![
        "--no-playlist".into(),
        "--newline".into(),
        "--no-mtime".into(),
        // partial files stay in the work folder, so a retry or a restart continues the download
        "--continue".into(),
        "-o".into(),
        work.join(media_name).to_string_lossy().into_owned(),
        "-o".into(),
        format!("thumbnail:{}", work.join("thumb.%(ext)s").to_string_lossy()),
        "--write-thumbnail".into(),
        "--max-filesize".into(),
        left.max(1).to_string(),
        "--progress-template".into(),
        "download:AKP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s".into(),
    ];
    if ff {
        base.extend(["--ffmpeg-location".into(), t.ffmpeg.clone(), "--convert-thumbnails".into(), "jpg".into()]);
    }
    // with ffmpeg: an AV1 stream when the site has one, up to 1080p. Sites that only offer combined
    // streams fall through to `b`.
    let video_format = format!(
        "{}bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/bv*[height<=1080]+ba/b[height<=1080]/b",
        if d.settings.av1 { "bv*[vcodec^=av01][height<=1080]+ba[ext=m4a]/bv*[vcodec^=av01][height<=1080]+ba/" } else { "" }
    );
    let sv = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<String>>();
    // format choices, best first; when none of the preferred ones exists, whatever the video has
    let attempts: Vec<Vec<String>> = match (audio, ff) {
        (false, true) => [vec!["-f".into(), video_format], sv(&["-f", "bv*+ba/b"]), vec![]]
            .into_iter()
            .map(|mut f| {
                f.extend(sv(&["--merge-output-format", "mp4"]));
                f
            })
            .collect(),
        (false, false) => vec![sv(&["-f", "b[ext=mp4]/b"]), vec![]],
        (true, true) => [sv(&["-f", "ba/b"]), vec![]]
            .into_iter()
            .map(|mut f| {
                f.extend(sv(&["-x", "--audio-format", "m4a", "--audio-quality", "0"]));
                f
            })
            .collect(),
        (true, false) => vec![sv(&["-f", "ba[ext=m4a]/ba[ext=mp3]/ba/b"]), vec![]],
    };
    let akp = Regex::new(r"^AKP (\S+) (\S+) (\S+) (\S+)").map_err(|_| JobError::new("bad pattern"))?;
    let network = Regex::new(
        r"(?i)timed out|stalled|Connection (reset|refused|aborted)|Temporary failure|HTTP Error 5\d\d|IncompleteRead|Read timed out|EOF occurred",
    )
    .map_err(|_| JobError::new("bad pattern"))?;
    let (mut i, mut net_tries) = (0usize, 0u32);
    loop {
        let mut args = common.clone();
        args.extend(base.iter().cloned());
        args.extend(attempts[i].iter().cloned());
        match &details {
            Some(file) => args.extend(["--load-info-json".into(), file.to_string_lossy().into_owned()]),
            None => args.extend(["--".into(), url.to_owned()]),
        }
        let akp = akp.clone();
        let mut on_line = progress_writer(state, id, move |line| {
            let m = akp.captures(line)?;
            let n = |k: usize| m[k].parse::<f64>().ok().filter(|v| v.is_finite());
            let done = n(1).unwrap_or(0.0);
            let total = n(2).filter(|v| *v > 0.0).or_else(|| n(3)).unwrap_or(0.0);
            let progress = if total > 0.0 { (done / total).min(0.99) } else { 0.0 };
            Some(Live { progress, speed: n(4).filter(|v| *v > 0.0) })
        });
        let r = spawn_for(state, id, &t.ytdlp, args, "yt-dlp", Some(d.settings.stall), Some(&mut on_line))
            .await
            .map_err(|e| explain(e, cookie_file.is_some()));
        match r {
            Ok(_) => break,
            Err(e) => {
                if e.cancelled {
                    return Err(e);
                }
                let is_network = (e.network || network.is_match(&e.message)) && net_tries < 2;
                // a network retry continues the partial download; another format starts afresh
                if let Ok(entries) = std::fs::read_dir(work) {
                    for en in entries.flatten() {
                        let name = en.file_name().to_string_lossy().into_owned();
                        if name.starts_with("media.") && !(is_network && is_partial(&name)) {
                            let _ = std::fs::remove_file(en.path());
                        }
                    }
                }
                if e.message.to_lowercase().contains("requested format is not available") && i < attempts.len() - 1 {
                    i += 1;
                    continue;
                }
                // the address from the page doesn't work: what yt-dlp found by itself still may
                if !is_network && details.take().is_some() {
                    (i, net_tries) = (0, 0);
                    continue;
                }
                if is_network {
                    net_tries += 1;
                    set(
                        state,
                        id,
                        vec![
                            ("status", json!("downloading")),
                            ("progress", json!(0)),
                            ("speed", Value::Null),
                            ("error", json!(format!("Connection problem, retrying ({net_tries} of 2)…"))),
                        ],
                    )
                    .await;
                    tokio::time::sleep(Duration::from_secs(5 * u64::from(net_tries))).await;
                    throw_if_cancelled(state, id).await?;
                    continue;
                }
                return Err(e);
            }
        }
    }
    set(state, id, vec![("error", Value::Null)]).await;

    // 3. store it
    set(state, id, vec![("status", json!("processing")), ("progress", json!(0.99)), ("speed", Value::Null)]).await;
    let files: Vec<(String, PathBuf, u64)> = std::fs::read_dir(work)?
        .flatten()
        .filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), e.path(), e.metadata().ok()?.len())))
        .collect();
    let media = files.iter().filter(|f| f.0.starts_with("media.") && !is_partial(&f.0)).max_by_key(|f| f.2).cloned();
    let Some((mut media_name, mut media_path, _)) = media else {
        return Err(JobError::new("The download didn’t produce a file (it may be larger than your free space)"));
    };
    if !audio && d.settings.av1 && t.can_av1() {
        let smaller = to_av1(state, id, &media_path, info["duration"].as_f64().unwrap_or(0.0), false).await?;
        throw_if_cancelled(state, id).await?;
        if let Some(s) = smaller {
            media_name = s.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            media_path = s;
        }
        set(state, id, vec![("status", json!("processing")), ("progress", json!(0.99))]).await;
    }
    let ext = Path::new(&media_name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let filename = format!("{title}.{ext}");
    let file = store_file(state, owner, Some(&folder), &media_path, &filename, &mime::guess(&filename, None)).await?;
    let thumb = files.iter().find(|f| f.0.starts_with("thumb.") && f.2 > 0);
    let cover = match thumb {
        Some(th) => store_cover(state, owner, target.covers, &th.1, &title).await,
        None => None,
    };

    // 4. details
    let mut fields: Vec<(&str, Value)> = vec![
        ("file_id", json!(file.id)),
        ("owner_id", json!(owner)),
        ("title", json!(title)),
        ("participants", json!(json!([creator]).to_string())),
        ("tags", json!(json!(tags_of(&info)).to_string())),
        (
            "details",
            if crate::js::truthy(info.get("description")) {
                json!(crate::util::take_chars(&crate::js::string(info.get("description")), 4000))
            } else {
                Value::Null
            },
        ),
        (
            "date",
            json!(if audio && crate::js::truthy(info.get("release_year")) {
                Some(crate::js::string(info.get("release_year")))
            } else {
                iso_date(info.get("upload_date"))
            }),
        ),
        (
            "series",
            if audio && crate::js::truthy(info.get("album")) {
                json!(crate::util::take_chars(&crate::js::string(info.get("album")), 300))
            } else {
                Value::Null
            },
        ),
        ("duration", info["duration"].as_f64().filter(|d| *d > 0.0).map_or(Value::Null, |d| json!(d))),
        ("thumb_file_id", if audio { Value::Null } else { json!(cover) }),
        (
            "source_url",
            json!(if crate::js::truthy(info.get("webpage_url")) { crate::js::string(info.get("webpage_url")) } else { url.to_owned() }),
        ),
        ("source_id", json!(source_id)),
        ("creator_url", json!(creator_page(&info).unwrap_or_default())),
    ];
    if !audio {
        fields.extend(size_fields(video_size(&t, &media_path).await));
        fields.push(("video_codec", if ff { json!(codec_of(&t, &media_path).await) } else { Value::Null }));
    }
    let owned: Vec<(String, Value)> = fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    let (fid, cv) = (file.id.clone(), cover.clone());
    db(state, move |c| {
        let pairs: Vec<(&str, Value)> = owned.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        insert_meta(c, &pairs)?;
        // grouped by creator in Videos → Creators / Music → Artists; collections are left to the user
        if audio {
            set_song_cover(c, &fid, cv.as_deref())?;
        }
        Ok(())
    })
    .await?;
    set(state, id, vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(file.id)), ("error", Value::Null)]).await;
    Ok(())
}

/// A playlist or channel: one job per entry. Entries already in the library (or already queued) are
/// skipped, so re-pasting a playlist only downloads what's new.
async fn expand_playlist(state: &AppState, id: &str, owner: &str, kind_id: &str, folder: &str, info: &Value, audio: bool) -> JobResult<()> {
    let max = state.jobs.downloader.settings.playlist_max;
    let entries: Vec<Value> = info["entries"]
        .as_array()
        .map(|a| a.iter().filter(|e| crate::js::truthy(Some(e))).take(max).cloned().collect())
        .unwrap_or_default();
    let (o, f, k, inf) = (owner.to_owned(), folder.to_owned(), kind_id.to_owned(), info.clone());
    let n = entries.len();
    let (fresh, have, waiting) = state
        .db
        .tx(move |c| {
            let mut queued: std::collections::HashSet<String> =
                crate::db::all(c, &format!("SELECT url FROM downloads WHERE owner_id = ? AND status IN {ACTIVE_SQL}"), [&o])?
                    .iter()
                    .map(|r| crate::js::string(r.get("url")))
                    .collect();
            let (mut fresh, mut have, mut waiting) = (0, 0, 0);
            for e in &entries {
                let s = |k: &str| crate::js::string(e.get(k).filter(|v| crate::js::truthy(Some(v))));
                let eurl = s("url");
                let url = if !s("webpage_url").is_empty() {
                    s("webpage_url")
                } else if eurl.starts_with("http:") || eurl.starts_with("https:") {
                    eurl
                } else if s("ie_key") == "Youtube" && !s("id").is_empty() {
                    format!("https://www.youtube.com/watch?v={}", s("id"))
                } else {
                    continue;
                };
                // a listing that points into the server's network is skipped
                if links::check_url(&url).is_some() {
                    continue;
                }
                let ie = [s("ie_key"), crate::js::string(inf.get("extractor_key")), crate::js::string(inf.get("extractor"))]
                    .into_iter()
                    .find(|x| !x.is_empty())
                    .unwrap_or_default();
                let known =
                    if !s("id").is_empty() && !ie.is_empty() { already_have(c, &o, &f, &format!("{ie}:{}", s("id")))? } else { None };
                if let Some(known) = known {
                    // a flat listing rarely carries tags, but when it does they repair older downloads
                    if crate::js::truthy(e.get("tags")) || crate::js::truthy(e.get("categories")) {
                        fill_missing_tags(c, &known, e)?;
                    }
                    have += 1;
                    continue;
                }
                if queued.contains(&url) {
                    waiting += 1;
                    continue;
                }
                let title = s("title");
                add_job(c, &o, &url, &k, (!title.is_empty()).then_some(title.as_str()))?;
                queued.insert(url);
                fresh += 1;
            }
            Ok((fresh, have, waiting))
        })
        .await?;
    let mut parts = vec![format!("{n} item{}", if n == 1 { "" } else { "s" })];
    if have > 0 || waiting > 0 {
        parts.push(format!("{fresh} new"));
    }
    if have > 0 {
        parts.push(format!("{have} already in your library"));
    }
    if waiting > 0 {
        parts.push(format!("{waiting} already queued"));
    }
    let name = if crate::js::truthy(info.get("title")) { crate::js::string(info.get("title")) } else { "Playlist".into() };
    set(
        state,
        id,
        vec![
            ("status", json!("expanded")),
            ("progress", json!(1)),
            ("title", json!(crate::util::take_chars(&format!("{name} ({})", parts.join(", ")), 300))),
            ("creator", json!(creator_of(info, audio))),
        ],
    )
    .await;
    state.jobs.downloader.kick();
    Ok(())
}

/// ffmpeg with -progress, reporting progress from `from` to `to` over `seconds` of output.
async fn ffmpeg_with_progress(state: &AppState, id: &str, mut args: Vec<String>, seconds: f64, from: f64, to: f64) -> JobResult<()> {
    let t = state.jobs.downloader.detected();
    let out = args.pop().unwrap_or_default();
    let mut all: Vec<String> = ["-hide_banner", "-nostats", "-y"].map(String::from).to_vec();
    all.extend(args);
    all.extend(["-progress".into(), "pipe:1".into(), out]);
    let mut on_line = progress_writer(state, id, move |line| {
        let us: f64 = line.strip_prefix("out_time_us=")?.parse().ok()?;
        (seconds > 0.0).then(|| Live { progress: (from + (to - from) * (us / 1e6 / seconds)).min(to), speed: None })
    });
    spawn_for(state, id, &t.ffmpeg, all, "ffmpeg", None, Some(&mut on_line)).await?;
    Ok(())
}

async fn own(state: &AppState, owner: &str, file_id: &str) -> JobResult<Option<FileRow>> {
    let (o, f) = (owner.to_owned(), file_id.to_owned());
    db(state, move |c| Ok(own_file(c, &f, &o)?)).await
}

fn ext_with_dot(filename: &str, default: &str) -> String {
    let e = mime::ext_of(filename);
    if e.is_empty() || !filename.contains('.') { default.to_owned() } else { format!(".{e}") }
}

/// Decrypt a stored file into the work folder (ffmpeg needs to seek).
async fn plain_copy(state: &AppState, f: &FileRow, dest: &Path, noun: &str) -> JobResult<()> {
    if !crate::disk::has_room_for(&state.cfg, u64::try_from(f.size_bytes).unwrap_or(0) * 2) {
        return Err(JobError::new(format!("The server’s disk is too full to {noun}")));
    }
    decrypt_to(&state.cfg, f, dest).await.map_err(|_| JobError::new("The file is missing on the server."))
}

/// Audio that browsers play natively is copied as-is; anything else is encoded to AAC.
fn audio_copy_ext(codec: &str) -> Option<&'static str> {
    match codec {
        "aac" => Some("m4a"),
        "mp3" => Some("mp3"),
        "opus" => Some("opus"),
        "flac" => Some("flac"),
        "vorbis" => Some("ogg"),
        _ => None,
    }
}

async fn convert_video(state: &AppState, id: &str, owner: &str, url: &str, work: &Path) -> JobResult<()> {
    let t = state.jobs.downloader.detected();
    if t.ff_version.is_none() {
        return Err(JobError::new("Converting needs ffmpeg, which isn’t installed on the server yet."));
    }
    let caps = CONVERT_RE.captures(url).ok_or_else(|| JobError::new("Unknown job"))?;
    let (file_id, to_trash) = (caps[1].to_owned(), caps.get(2).is_some());
    let video = own(state, owner, &file_id).await?.ok_or_else(|| JobError::new("The video is no longer in your library."))?;
    let (f, o) = (file_id.clone(), owner.to_owned());
    let (meta, music) = db(state, move |c| Ok((meta_of(c, &f)?, ensure_system_folder(c, &o, "music")?))).await?;
    let meta = meta.unwrap_or_else(|| json!({ "participants": [], "tags": [] }));
    let mt = |k: &str| crate::js::string(meta.get(k).filter(|v| crate::js::truthy(Some(v))));
    let title = clean_title(&if mt("title").is_empty() { super::base_name(&video.filename) } else { mt("title") });
    let artist = meta["participants"].get(0).cloned().unwrap_or(Value::Null);
    let source = if mt("source_id").is_empty() { format!("akulavbox:{file_id}") } else { mt("source_id") };
    set(state, id, vec![("title", json!(title)), ("creator", artist), ("status", json!("processing")), ("progress", json!(0.05))]).await;
    let (o, m, s) = (owner.to_owned(), music.clone(), source.clone());
    let vid = file_id.clone();
    let existing = db(state, move |c| {
        let e = already_have(c, &o, &m, &s)?;
        if e.is_some() && to_trash {
            trash::trash_file(c, &vid, &o)?;
        }
        Ok(e)
    })
    .await?;
    if let Some(e) = existing {
        let note = if to_trash { "Already in your music. The video is in the trash" } else { "Already in your music" };
        set(state, id, vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(e)), ("error", json!(note))]).await;
        return Ok(());
    }

    // 1. the video, decrypted
    let src = work.join(format!("video{}", ext_with_dot(&video.filename, ".mp4")));
    plain_copy(state, &video, &src, "convert this video").await?;
    throw_if_cancelled(state, id).await?;

    // 2. take the sound out
    let srcs = src.to_string_lossy().into_owned();
    let codec = probe(&t, &srcs, &["-select_streams", "a:0", "-show_entries", "stream=codec_name", "-of", "csv=p=0"], 30).await;
    let codec = codec.lines().next().unwrap_or("").trim().to_owned();
    if codec.is_empty() {
        return Err(JobError::new("This video has no sound to save."));
    }
    let ext = audio_copy_ext(&codec).unwrap_or("m4a");
    let out = work.join(format!("song.{ext}"));
    let mut args: Vec<String> = SAFE_INPUT.map(String::from).to_vec();
    args.extend(["-i".into(), srcs.clone(), "-map".into(), "0:a:0".into(), "-vn".into()]);
    if audio_copy_ext(&codec).is_some() {
        args.extend(["-c:a".into(), "copy".into()]);
    } else {
        args.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
    }
    if ext == "m4a" {
        args.extend(["-movflags".into(), "+faststart".into()]);
    }
    args.extend(["-map_metadata".into(), "-1".into(), out.to_string_lossy().into_owned()]);
    set(state, id, vec![("status", json!("converting")), ("progress", json!(0.1))]).await;
    let duration = meta["duration"].as_f64().unwrap_or(0.0);
    ffmpeg_with_progress(state, id, args, duration, 0.1, 0.95).await?;
    throw_if_cancelled(state, id).await?;
    if std::fs::metadata(&out).map_or(0, |m| m.len()) == 0 {
        return Err(JobError::new("ffmpeg didn’t produce any audio."));
    }
    let length = length_of(&t, &out.to_string_lossy()).await;
    // a damaged video can end early without an error: then the video is still the better copy
    let complete = length.is_none_or(|l| duration <= 0.0 || l >= duration * 0.9 - 2.0);

    // 3. the song, and its artwork: the video's cover, or a frame from the video
    set(state, id, vec![("status", json!("processing")), ("progress", json!(0.97))]).await;
    let name = format!("{title}.{ext}");
    let song = store_file(state, owner, Some(&music), &out, &name, &mime::guess(&name, None)).await?;
    let mut art: Option<PathBuf> = None;
    let cover = match meta["thumb_file_id"].as_str() {
        Some(cid) => own(state, owner, cid).await?,
        None => None,
    };
    if let Some(cv) = cover {
        let p = work.join(format!("art{}", ext_with_dot(&cv.filename, ".jpg")));
        if decrypt_to(&state.cfg, &cv, &p).await.is_ok() {
            art = Some(p);
        }
    } else {
        let at = if duration > 0.0 { (duration / 10.0).min(10.0) } else { 1.0 };
        let frame = work.join("art.jpg");
        let fs = frame.to_string_lossy().into_owned();
        exec_text(
            &t.ffmpeg,
            &[
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                SAFE_INPUT[0],
                SAFE_INPUT[1],
                SAFE_INPUT[2],
                SAFE_INPUT[3],
                "-ss",
                &at.to_string(),
                "-i",
                &srcs,
                "-frames:v",
                "1",
                "-vf",
                "scale=960:-2",
                "-q:v",
                "3",
                &fs,
            ],
            Duration::from_secs(60),
        )
        .await;
        if std::fs::metadata(&frame).is_ok_and(|m| m.len() > 0) {
            art = Some(frame);
        }
    }
    let cover_id = match &art {
        Some(a) => store_cover(state, owner, "music_art", a, &title).await,
        None => None,
    };
    let mut fields: Vec<(String, Value)> = vec![
        ("file_id".into(), json!(song.id)),
        ("owner_id".into(), json!(owner)),
        ("title".into(), json!(title)),
        ("participants".into(), json!(meta["participants"].to_string())),
        ("tags".into(), json!(meta["tags"].to_string())),
    ];
    for k in ["details", "date", "series", "rating", "source_url", "creator_url"] {
        fields.push((k.into(), meta.get(k).filter(|v| crate::js::truthy(Some(v))).cloned().unwrap_or(Value::Null)));
    }
    fields.push(("duration".into(), json!(length.or((duration > 0.0).then_some(duration)))));
    fields.push(("source_id".into(), json!(source)));
    let (sid, o) = (song.id.clone(), owner.to_owned());
    // the video goes in the same step that finishes the song, never before it
    let trashed = state
        .db
        .tx(move |c| {
            let pairs: Vec<(&str, Value)> = fields.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            insert_meta(c, &pairs)?;
            set_song_cover(c, &sid, cover_id.as_deref())?;
            Ok(to_trash && complete && trash::trash_file(c, &file_id, &o)?)
        })
        .await?;
    let note = match (to_trash, trashed) {
        (true, true) => json!("The video is in the trash"),
        (true, false) => json!("The song is shorter than the video, so the video was kept"),
        _ => Value::Null,
    };
    set(state, id, vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(song.id)), ("error", note)]).await;
    Ok(())
}

/// ffmpeg arguments for an AV1 encode (the GPU's when there is one): (before -i, after), or None.
fn av1_args(state: &AppState, t: &Detected, keyframes: bool) -> Option<(Vec<String>, Vec<String>)> {
    if let Some(hw) = t.hw {
        return Some(crate::trove::hwenc::args_for(hw));
    }
    let threads = state.jobs.downloader.settings.encode_threads;
    // the decoder's threads are capped too (-threads before -i), not only the encoder's
    let cap: Vec<String> = if threads > 0 { vec!["-threads".into(), threads.to_string()] } else { vec![] };
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<String>>();
    match t.av1 {
        Some("libsvtav1") => {
            let mut out = s(&["-c:v", "libsvtav1", "-preset", "8", "-crf", "35"]);
            if keyframes {
                out.extend(s(&["-g", "240"]));
            }
            if threads > 0 {
                out.extend(["-svtav1-params".into(), format!("lp={threads}")]);
            }
            out.extend(s(&["-pix_fmt", "yuv420p"]));
            Some((cap, out))
        }
        Some("libaom-av1") => {
            let mut out = s(&["-c:v", "libaom-av1", "-crf", "34", "-b:v", "0", "-cpu-used", "8", "-row-mt", "1"]);
            out.extend(cap.iter().cloned());
            out.extend(s(&["-pix_fmt", "yuv420p"]));
            Some((cap, out))
        }
        _ => None,
    }
}

async fn trim_media(state: &AppState, id: &str, owner: &str, url: &str, kind: &str, work: &Path) -> JobResult<()> {
    let audio = kind == "audio";
    let noun = if audio { "song" } else { "video" };
    let t = state.jobs.downloader.detected();
    if t.ff_version.is_none() {
        return Err(JobError::new("Trimming needs ffmpeg, which isn’t installed on the server yet."));
    }
    let caps = TRIM_RE.captures(url).ok_or_else(|| JobError::new("Unknown job"))?;
    let file_id = caps[1].to_owned();
    let q: std::collections::HashMap<String, String> = url::form_urlencoded::parse(caps[2].as_bytes()).into_owned().collect();
    let num = |k: &str| q.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let (start, end) = (num("s"), num("e"));
    let exact = q.get("exact").map(String::as_str) == Some("1");
    let keep_original = q.get("copy").map(String::as_str) == Some("1");
    let video = own(state, owner, &file_id).await?.ok_or_else(|| JobError::new(format!("The {noun} is no longer in your library.")))?;
    let f = file_id.clone();
    let meta = db(state, move |c| Ok(meta_of(c, &f)?)).await?;
    let creator = meta.as_ref().and_then(|m| m["participants"].get(0).cloned()).unwrap_or(Value::Null);
    set(state, id, vec![("status", json!("processing")), ("progress", json!(0.02)), ("creator", creator)]).await;

    let src_ext = ext_with_dot(&video.filename, if audio { ".m4a" } else { ".mp4" });
    let src = work.join(format!("source{src_ext}"));
    plain_copy(state, &video, &src, &format!("trim this {noun}")).await?;
    throw_if_cancelled(state, id).await?;

    let length = end - start;
    // a fast cut keeps the container; an exact cut is re-encoded: video to MP4 (AV1 when available),
    // audio to AAC in M4A
    let ext = if exact { if audio { ".m4a" } else { ".mp4" }.to_owned() } else { src_ext.clone() };
    let out = work.join(format!("trimmed{ext}"));
    let (enc_in, enc_out) = av1_args(state, &t, false).unwrap_or_else(|| {
        (vec![], ["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p"].map(String::from).to_vec())
    });
    let faststart: Vec<String> =
        if [".mp4", ".m4v", ".mov", ".m4a"].contains(&ext.as_str()) { vec!["-movflags".into(), "+faststart".into()] } else { vec![] };
    let mut args: Vec<String> = if exact && !audio { enc_in } else { vec![] };
    args.extend(SAFE_INPUT.map(String::from));
    args.extend(["-ss".into(), start.to_string(), "-i".into(), src.to_string_lossy().into_owned(), "-t".into(), length.to_string()]);
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<String>>();
    if !exact {
        args.extend(s(&["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"]));
    } else if audio {
        args.extend(s(&["-map", "0:a:0", "-vn", "-c:a", "aac", "-b:a", "192k"]));
    } else {
        args.extend(s(&["-map", "0:v:0", "-map", "0:a?"]));
        args.extend(enc_out);
        args.extend(s(&["-c:a", "aac", "-b:a", "160k"]));
    }
    args.extend(faststart);
    args.push(out.to_string_lossy().into_owned());
    set(state, id, vec![("status", json!("converting")), ("progress", json!(0.1))]).await;
    ffmpeg_with_progress(state, id, args, length, 0.1, 0.95).await?;
    throw_if_cancelled(state, id).await?;
    if std::fs::metadata(&out).map_or(0, |m| m.len()) == 0 {
        return Err(JobError::new(format!("ffmpeg didn’t produce a {noun}. Try an exact cut.")));
    }
    let outs = out.to_string_lossy().into_owned();
    let real = length_of(&t, &outs).await.unwrap_or(length);

    set(state, id, vec![("status", json!("processing")), ("progress", json!(0.97))]).await;
    let base = super::base_name(&video.filename);
    if keep_original {
        let name = format!("{base} (trimmed){ext}");
        let copy = store_file(state, owner, video.folder_id.as_deref(), &out, &name, &mime::guess(&name, None)).await?;
        let mut fields: Vec<(String, Value)> = Vec::new();
        if let Some(m) = &meta {
            let mv = |k: &str| m.get(k).filter(|v| crate::js::truthy(Some(v))).cloned().unwrap_or(Value::Null);
            fields = vec![
                ("file_id".into(), json!(copy.id)),
                ("owner_id".into(), json!(owner)),
                (
                    "title".into(),
                    m["title"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map_or(Value::Null, |t| json!(crate::util::take_chars(&format!("{t} (trimmed)"), 300))),
                ),
                ("participants".into(), json!(m["participants"].to_string())),
                ("tags".into(), json!(m["tags"].to_string())),
            ];
            for k in ["details", "date", "series", "rating"] {
                fields.push((k.into(), mv(k)));
            }
            fields.push(("duration".into(), json!(real)));
            fields.push(("thumb_file_id".into(), mv("thumb_file_id")));
            fields.push(("source_url".into(), mv("source_url")));
            fields.push(("creator_url".into(), mv("creator_url")));
            if !audio {
                fields.extend(size_fields(video_size(&t, &out).await).into_iter().map(|(k, v)| (k.to_owned(), v)));
                fields.push(("video_codec".into(), json!(codec_of(&t, &out).await)));
            }
        }
        let (vid, cid, o) = (video.id.clone(), copy.id.clone(), owner.to_owned());
        db(state, move |c| {
            if !fields.is_empty() {
                let pairs: Vec<(&str, Value)> = fields.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                insert_meta(c, &pairs)?;
            }
            // next to the original: same collections (videos) or same playlists and artwork (songs)
            for col in crate::db::all(c, "SELECT collection_id FROM media_collection_items WHERE file_id = ?", [&vid])? {
                collections::add_to_collection(c, &crate::js::string(col.get("collection_id")), &o, std::slice::from_ref(&cid))?;
            }
            for p in crate::db::all(c, "SELECT playlist_id FROM playlist_songs WHERE file_id = ?", [&vid])? {
                collections::add_to_playlist(c, &crate::js::string(p.get("playlist_id")), &cid)?;
            }
            let art: Option<String> = crate::db::scalar(c, "SELECT cover_file_id FROM song_covers WHERE file_id = ?", [&vid])?;
            set_song_cover(c, &cid, art.as_deref())?;
            Ok(())
        })
        .await?;
        set(state, id, vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(copy.id)), ("error", Value::Null)]).await;
    } else {
        let name = (ext != src_ext).then(|| format!("{base}{ext}"));
        let m = name.as_ref().map(|n| mime::guess(n, None));
        replace_file(state, &video, &out, name.as_deref(), m.as_deref()).await?;
        let size = if audio { None } else { video_size(&t, &out).await };
        let codec = if audio { None } else { Some(codec_of(&t, &out).await).filter(|c| !c.is_empty()) };
        let (vid, o, has_meta) = (video.id.clone(), owner.to_owned(), meta.is_some());
        db(state, move |c| {
            if has_meta {
                c.execute(
                    "UPDATE media_meta SET duration = ?, width = COALESCE(?, width), height = COALESCE(?, height), video_codec = COALESCE(?, video_codec),
                     progress = NULL, updated_at = datetime('now') WHERE file_id = ?",
                    rusqlite::params![real, size.map(|s| s.0), size.map(|s| s.1), codec, vid],
                )?;
            } else {
                let mut pairs: Vec<(&str, Value)> = vec![("file_id", json!(vid)), ("owner_id", json!(o)), ("duration", json!(real))];
                if let Some(cd) = &codec {
                    pairs.push(("video_codec", json!(cd)));
                }
                insert_meta(c, &pairs)?;
            }
            Ok(())
        })
        .await?;
        set(state, id, vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(video.id)), ("error", Value::Null)]).await;
    }
    Ok(())
}

/// Re-encode a video to AV1 (audio is copied). The new file's path when it came out smaller, otherwise
/// None and the original is kept. Already-AV1 files are skipped. One encode at a time; a job waiting for
/// the encoder gives its download slot back (only a few may wait: each sits on disk).
async fn to_av1(state: &AppState, id: &str, src: &Path, duration: f64, strict: bool) -> JobResult<Option<PathBuf>> {
    let d = &state.jobs.downloader;
    let t = d.detected();
    let codec = codec_of(&t, src).await;
    if codec.is_empty() || codec == "av1" {
        return Ok(None);
    }
    let Some((enc_in, enc_out)) = av1_args(state, &t, true) else { return Ok(None) };
    let out = src.with_file_name("av1.mp4");
    let released = d.encode_waiting.load(Ordering::SeqCst) < d.settings.encode_backlog;
    set(state, id, vec![("status", json!("encode_wait")), ("progress", json!(0)), ("speed", Value::Null)]).await;
    if released {
        d.encode_waiting.fetch_add(1, Ordering::SeqCst);
        d.release_slot(id);
    }
    let _turn = d.encoder.lock().await;
    if released {
        d.encode_waiting.fetch_sub(1, Ordering::SeqCst);
    }
    throw_if_cancelled(state, id).await?;
    set(state, id, vec![("status", json!("converting")), ("progress", json!(0)), ("speed", Value::Null)]).await;
    let mut args: Vec<String> = ["-hide_banner", "-nostats", "-y"].map(String::from).to_vec();
    args.extend(enc_in);
    args.extend(SAFE_INPUT.map(String::from));
    args.extend(["-i".into(), src.to_string_lossy().into_owned(), "-map".into(), "0:v:0".into(), "-map".into(), "0:a?".into()]);
    args.extend(enc_out);
    args.extend(["-c:a", "copy", "-movflags", "+faststart", "-progress", "pipe:1"].map(String::from));
    args.push(out.to_string_lossy().into_owned());
    let mut on_line = progress_writer(state, id, move |line| {
        let us: f64 = line.strip_prefix("out_time_us=")?.parse().ok()?;
        (duration > 0.0).then(|| Live { progress: (us / 1e6 / duration).min(0.99), speed: None })
    });
    if let Err(e) = spawn_for(state, id, &t.ffmpeg, args, "ffmpeg", None, Some(&mut on_line)).await {
        // a download keeps its original when the encode fails; an explicit conversion reports why
        if strict || e.cancelled {
            return Err(e);
        }
        return Ok(None);
    }
    // only worth keeping when it actually saves space
    let (a, b) = (std::fs::metadata(&out).map(|m| m.len()), std::fs::metadata(src).map(|m| m.len()));
    Ok(match (a, b) {
        (Ok(a), Ok(b)) if a < b => Some(out),
        _ => None,
    })
}

/// Remember a video's codec (videos uploaded by hand have no details row yet).
fn set_codec(c: &rusqlite::Connection, file_id: &str, owner: &str, codec: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR IGNORE INTO media_meta (file_id, owner_id, updated_at) VALUES (?, ?, datetime('now'))", [file_id, owner])?;
    c.execute("UPDATE media_meta SET video_codec = ? WHERE file_id = ?", [codec, file_id])?;
    Ok(())
}

/// "Convert to AV1": re-encode a library video in place (same id, details, collections and links).
async fn encode_av1(state: &AppState, id: &str, owner: &str, url: &str, work: &Path) -> JobResult<()> {
    let t = state.jobs.downloader.detected();
    if !t.can_av1() {
        return Err(JobError::new("Converting to AV1 needs ffmpeg with an AV1 encoder, which this server doesn’t have yet."));
    }
    let file_id = AV1_RE.captures(url).map(|m| m[1].to_owned()).unwrap_or_default();
    let video = own(state, owner, &file_id).await?.ok_or_else(|| JobError::new("The video is no longer in your library."))?;
    let f = file_id.clone();
    let meta = db(state, move |c| Ok(meta_of(c, &f)?)).await?;
    let creator = meta.as_ref().and_then(|m| m["participants"].get(0).cloned()).unwrap_or(Value::Null);
    set(state, id, vec![("status", json!("processing")), ("progress", json!(0.02)), ("creator", creator)]).await;

    let src = work.join(format!("source{}", ext_with_dot(&video.filename, ".mp4")));
    plain_copy(state, &video, &src, "convert this video").await?;
    throw_if_cancelled(state, id).await?;
    let codec = codec_of(&t, &src).await;
    if codec.is_empty() {
        return Err(JobError::new("ffmpeg couldn’t read a video stream in this file."));
    }
    let (vid, o) = (video.id.clone(), owner.to_owned());
    if codec == "av1" {
        db(state, move |c| Ok(set_codec(c, &vid, &o, "av1")?)).await?;
        set(
            state,
            id,
            vec![("status", json!("done")), ("progress", json!(1)), ("file_id", json!(video.id)), ("error", json!("Already AV1"))],
        )
        .await;
        return Ok(());
    }
    let duration = meta.as_ref().and_then(|m| m["duration"].as_f64()).unwrap_or(0.0);
    let out = to_av1(state, id, &src, duration, true).await?;
    throw_if_cancelled(state, id).await?;
    let Some(out) = out else {
        let cd = codec.clone();
        db(state, move |c| Ok(set_codec(c, &vid, &o, &cd)?)).await?;
        set(
            state,
            id,
            vec![
                ("status", json!("done")),
                ("progress", json!(1)),
                ("file_id", json!(video.id)),
                ("error", json!("Kept the original: the AV1 version wasn’t smaller")),
            ],
        )
        .await;
        return Ok(());
    };
    set(state, id, vec![("status", json!("processing")), ("progress", json!(0.98))]).await;
    let before = u64::try_from(video.size_bytes).unwrap_or(0);
    let after = std::fs::metadata(&out)?.len();
    // the encoder writes MP4; the name follows so the browser and downloads get the right type
    let name = (!video.filename.to_lowercase().ends_with(".mp4")).then(|| format!("{}.mp4", super::base_name(&video.filename)));
    let m = name.as_ref().map(|n| mime::guess(n, None));
    replace_file(state, &video, &out, name.as_deref(), m.as_deref()).await?;
    let size = video_size(&t, &out).await;
    db(state, move |c| {
        set_codec(c, &vid, &o, "av1")?;
        c.execute(
            "UPDATE media_meta SET width = COALESCE(?, width), height = COALESCE(?, height), updated_at = datetime('now') WHERE file_id = ?",
            rusqlite::params![size.map(|s| s.0), size.map(|s| s.1), vid],
        )?;
        Ok(())
    })
    .await?;
    let pct = if before > 0 { ((1.0 - after as f64 / before as f64) * 100.0).round() } else { 0.0 };
    set(
        state,
        id,
        vec![
            ("status", json!("done")),
            ("progress", json!(1)),
            ("file_id", json!(video.id)),
            ("error", json!(format!("{} → {} ({pct}% smaller)", fmt_bytes(before), fmt_bytes(after)))),
        ],
    )
    .await;
    Ok(())
}

/// How much of each end of a video the background probe decrypts.
const PROBE_ENDS: u64 = 16 * 1024 * 1024;

/// Codecs of videos added before 3.1, or uploaded by hand. One video at a time, in the background; a
/// file ffprobe can't read is marked '' so it isn't tried again. The probe reads a decrypted copy of the
/// video's first and last few MB, where the format is described; the whole video is only decrypted when
/// that wasn't enough.
pub async fn probe_missing(state: &AppState) {
    let d = &state.jobs.downloader;
    let Ok(_one) = d.probing.try_lock() else { return };
    let t = d.detected();
    if t.ff_version.is_none() {
        return;
    }
    let todo = state
        .db
        .call(|c| {
            Ok(crate::db::all(
                c,
                "SELECT f.* FROM files f JOIN folders d ON d.id = f.folder_id LEFT JOIN media_meta m ON m.file_id = f.id
                 WHERE d.system_key IN ('videos', 'xxx') AND f.trashed_at IS NULL AND m.video_codec IS NULL ORDER BY f.created_at DESC LIMIT 200",
                [],
            )?)
        })
        .await
        .unwrap_or_default();
    let work = state.cfg.temp_dir.join("probe");
    for row in todo {
        let Some(f) = FileRow::from_value(&row) else { continue };
        let _ = tokio::fs::create_dir_all(&work).await;
        let tmp = work.join(format!("{}{}", crate::trove::storage::segment(&f.id), ext_with_dot(&f.filename, ".mp4")));
        let ts = tmp.to_string_lossy().into_owned();
        let args = ["-select_streams", "v:0", "-show_entries", "stream=codec_name,width,height", "-of", "csv=p=0"];
        let mut found = None;
        if let Ok(partial) = decrypt_ends(&state.cfg, &f, &tmp, PROBE_ENDS).await {
            let mut line = probe(&t, &ts, &args, 60).await;
            if line.is_empty()
                && partial
                && crate::disk::has_room_for(&state.cfg, u64::try_from(f.size_bytes).unwrap_or(0))
                && decrypt_to(&state.cfg, &f, &tmp).await.is_ok()
            {
                line = probe(&t, &ts, &args, 300).await;
            }
            found = Some(line);
        }
        let _ = tokio::fs::remove_file(&tmp).await;
        let (fid, owner) = (f.id.clone(), f.owner_id.clone());
        let _ = state
            .db
            .call(move |c| {
                if crate::db::scalar::<i64>(c, "SELECT 1 FROM files WHERE id = ?", [&fid])?.is_none() {
                    return Ok(());
                }
                let line = found.unwrap_or_default();
                let mut parts = line.lines().next().unwrap_or("").trim().split(',');
                let codec = crate::util::take_chars(parts.next().unwrap_or(""), 32);
                set_codec(c, &fid, &owner, &codec)?;
                let w = parts.next().and_then(|v| v.parse::<i64>().ok()).filter(|v| *v > 0);
                let h = parts.next().and_then(|v| v.parse::<i64>().ok()).filter(|v| *v > 0);
                if let (Some(w), Some(h)) = (w, h) {
                    c.execute(
                        "UPDATE media_meta SET width = COALESCE(width, ?), height = COALESCE(height, ?) WHERE file_id = ?",
                        rusqlite::params![w, h, fid],
                    )?;
                }
                Ok(())
            })
            .await;
    }
    let _ = tokio::fs::remove_dir_all(&work).await;
}
