//! Admin → Backup and restore: full backups (export, scheduled ones, and restores staged for the next
//! start).
//!
//!   format    the .akbx layout and what goes into a backup
//!   export    writing one
//!   restore   unpacking one into import-staging/, and the swap at the next start
//!   schedule  daily or weekly backups into a folder

pub mod cli;
pub mod export;
pub mod format;
pub mod restore;
pub mod schedule;

use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::AtomicU64;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use regex::Regex;
use serde_json::{Value, json};

use crate::activity;
use crate::auth::{Admin, TokenAuth, user_from_form};
use crate::error::{AppError, AppResult};
use crate::http::{BodyWriter, Ctx, JsonBody, Query};
use crate::state::AppState;

static IMPORT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{8,64}$").expect("valid regex"));
/// The largest chunk of an uploaded backup (proxies often cap request size).
const CHUNK_MAX: usize = 32 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/admin/restart", post(restart))
        .route("/api/admin/backup", get(overview))
        .route("/api/admin/backup/schedule", put(save_schedule))
        .route("/api/admin/backup/schedule/run", post(run_now))
        .route("/api/admin/backup/export", post(export_route))
        .route("/api/admin/backup/upload", get(uploaded).put(upload).layer(DefaultBodyLimit::max(CHUNK_MAX)))
        .route("/api/admin/backup/import", post(import).delete(cancel_import))
}

async fn log(state: &AppState, ctx: &Ctx, a: &crate::auth::Account, action: &'static str, target: Option<String>, detail: Option<String>) {
    activity::log_async(state, ctx.who(a), action, target, detail).await;
}

/// Restart so a staged restore is applied. Needs a service manager (systemd, pm2, Docker) to start the
/// process again; the page says so before offering it.
async fn restart(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin) -> Json<Value> {
    log(&state, &ctx, &a, "admin.server_restart", None, None).await;
    tokio::spawn(async {
        // after the answer is sent; the database is closed cleanly on the way out
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        crate::RESTART.notify_one();
    });
    Json(json!({ "success": true }))
}

async fn overview(State(state): State<AppState>, _a: Admin) -> AppResult<Json<Value>> {
    let cfg = state.cfg.clone();
    let estimate = state.db.call(move |c| Ok(format::estimate(&cfg, c)?)).await?;
    let mut import = restore::status_json();
    if let Some(o) = import.as_object_mut() {
        o.insert("staging".into(), json!(restore::staging_by(&state.cfg)));
        o.insert("pending".into(), json!(restore::pending(&state.cfg)));
    }
    Ok(Json(json!({
        "estimate": estimate,
        "import": import,
        "restored": restore::RESTORED.get(),
        "schedule": schedule::status(&state).await,
    })))
}

/// Scheduled backups: { enabled, every, hour, weekday, keep, dir, passphrase? }.
async fn save_schedule(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin, body: JsonBody) -> AppResult<Json<Value>> {
    let s = schedule::save(&state, body.obj()).await.map_err(AppError::bad)?;
    let detail = if s["enabled"].as_bool() == Some(true) {
        format!(
            "{} at {:02}:00, keep {}, in {}",
            if s["every"] == "weekly" { "Weekly" } else { "Daily" },
            s["hour"].as_u64().unwrap_or(0),
            s["keep"],
            s["dir"].as_str().or(s["default_dir"].as_str()).unwrap_or("")
        )
    } else {
        "Off".to_owned()
    };
    log(&state, &ctx, &a, "backup.schedule_changed", None, Some(detail)).await;
    Ok(Json(s))
}

/// Make a scheduled-style backup now; GET /api/admin/backup shows the progress.
async fn run_now(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin) -> AppResult<Json<Value>> {
    if schedule::RUNNING.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(AppError::conflict("A scheduled backup is already running."));
    }
    let who = ctx.who(&a);
    let st = state.clone();
    tokio::spawn(async move {
        let _ = schedule::run(&st, Some(who)).await; // the outcome is in the status
    });
    Ok(Json(json!({ "success": true, "started": true })))
}

fn plain(status: StatusCode, text: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text.to_owned()).into_response()
}

/// A form post (token, passphrase), so the browser streams the file straight to disk.
async fn export_route(State(state): State<AppState>, ctx: Ctx, auth: TokenAuth, body: JsonBody) -> AppResult<Response> {
    let a = user_from_form(&state, &auth, body.get("token").and_then(Value::as_str)).await?;
    if !a.is_admin() {
        return Err(AppError::forbidden("Admins only"));
    }
    let pass = body.str("passphrase");
    if let Err(e) = export::check_passphrase(&pass) {
        return Ok(plain(StatusCode::BAD_REQUEST, e));
    }
    let name = format!("akulavbox-backup-{}.akbx", &crate::util::now_iso()[..10]);
    log(&state, &ctx, &a, "backup.exported", Some(name.clone()), None).await;
    let (out, stream) = BodyWriter::channel();
    let st = state.clone();
    tokio::task::spawn_blocking(move || {
        let cut = out.clone();
        if let Err(e) = export::write(&st.cfg, &st.db, &pass, out, &AtomicU64::new(0)) {
            tracing::error!("backup export failed: {e:#}");
            cut.fail("backup export failed"); // so an incomplete backup is never taken for a whole one
        }
    });
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        stream,
    )
        .into_response())
}

fn import_path(state: &AppState, id: &str) -> PathBuf {
    state.cfg.temp_dir.join(format!("import-{id}.akbx"))
}

fn uploaded_size(state: &AppState, id: &str) -> u64 {
    std::fs::metadata(import_path(state, id)).map_or(0, |m| m.len())
}

/// How much of an upload the server has, so a dropped connection or a reload resumes.
async fn uploaded(State(state): State<AppState>, _a: Admin, q: Query) -> AppResult<Json<Value>> {
    let id = q.get("id").unwrap_or("");
    if !IMPORT_ID.is_match(id) {
        return Err(AppError::bad("Bad upload id"));
    }
    Ok(Json(json!({ "size": uploaded_size(&state, id) })))
}

/// A backup in raw chunks: PUT ?id=&offset=.
async fn upload(State(state): State<AppState>, _a: Admin, q: Query, body: Bytes) -> AppResult<Json<Value>> {
    let id = q.get("id").unwrap_or("").to_owned();
    let offset = q.get("offset").and_then(|o| o.parse::<u64>().ok());
    let Some(offset) = offset.filter(|_| IMPORT_ID.is_match(&id)) else { return Err(AppError::bad("Bad upload id or offset")) };
    let current = uploaded_size(&state, &id);
    // the answer carries the size, so the page can carry on from there
    if offset > current {
        return Err(AppError::conflict("Upload chunk out of order").with("size", json!(current)));
    }
    if !crate::disk::has_room_for(&state.cfg, body.len() as u64 * 2) {
        return Err(AppError::new(StatusCode::INSUFFICIENT_STORAGE, "The server’s disk is full."));
    }
    std::fs::create_dir_all(&state.cfg.temp_dir)?;
    let p = import_path(&state, &id);
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(offset == 0).open(&p)?;
    f.set_len(offset)?;
    std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(offset))?;
    std::io::Write::write_all(&mut f, &body)?;
    Ok(Json(json!({ "success": true, "size": offset + body.len() as u64 })))
}

/// Unpack and verify an uploaded backup ({ id }) or one already on the server ({ server_path }). Runs
/// in the background; GET /api/admin/backup shows the progress. The swap happens on the next restart.
async fn import(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin, body: JsonBody) -> AppResult<Json<Value>> {
    let server_path = body.get("server_path").filter(|v| crate::js::truthy(Some(v))).map(|v| crate::js::string(Some(v)));
    let id = body.str("id");
    let file = match &server_path {
        Some(p) => Some(std::path::absolute(p).unwrap_or_else(|_| PathBuf::from(p))),
        None => IMPORT_ID.is_match(&id).then(|| import_path(&state, &id)),
    };
    let Some(file) = file.filter(|f| f.is_file()) else {
        return Err(AppError::bad(if server_path.is_some() { "No file at that path on the server." } else { "Upload the backup first." }));
    };
    if restore::STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).running || restore::staging_by(&state.cfg).is_some() {
        return Err(AppError::conflict("An import is already running."));
    }
    let pass = body.str("passphrase");
    // fail fast on a wrong passphrase or a wrong file
    let (f2, p2) = (file.clone(), pass.clone());
    tokio::task::spawn_blocking(move || restore::open_header(&f2, &p2))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|e| AppError::bad(e.to_string()))?;
    let who = ctx.who(&a);
    let st = state.clone();
    let uploaded = server_path.is_none();
    tokio::spawn(async move {
        let schema = crate::db::migrations::latest();
        let cfg = st.cfg.clone();
        let f2 = file.clone();
        let r = tokio::task::spawn_blocking(move || restore::stage(&cfg, &f2, &pass, schema)).await;
        match r {
            Ok(Ok(ready)) => {
                if uploaded {
                    let _ = std::fs::remove_file(&file);
                }
                let detail = format!(
                    "Backup from {}: {} accounts, {} files. Applied at the next restart.",
                    ready["created_at"].as_str().unwrap_or("?"),
                    ready["users"],
                    ready["files"]
                );
                activity::log_async(&st, who, "backup.import_staged", None, Some(detail)).await;
            }
            Ok(Err(e)) => {
                let msg = e.to_string();
                tracing::warn!("backup import failed: {msg}");
                // bad bytes: a retry must upload again; anything else (a full disk) keeps the upload
                if uploaded && ["damaged", "incomplete", "changed"].iter().any(|w| msg.contains(w)) {
                    let _ = std::fs::remove_file(&file);
                }
                activity::log_async(&st, who, "backup.import_failed", None, Some(msg)).await;
            }
            Err(e) => tracing::error!("backup import stopped: {e}"),
        }
    });
    Ok(Json(json!({ "success": true, "started": true })))
}

async fn cancel_import(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin) -> AppResult<Json<Value>> {
    if !restore::cancel_pending(&state.cfg) {
        return Err(AppError::conflict("The import is still running."));
    }
    log(&state, &ctx, &a, "backup.import_cancelled", None, None).await;
    Ok(Json(json!({ "success": true })))
}
