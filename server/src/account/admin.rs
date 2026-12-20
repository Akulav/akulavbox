//! The Admin console (/admin): every account with its storage and what it keeps in each app, account
//! management (create, delete, rename, password, storage, role, sign out), server health, the storage
//! check and the activity log.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};

use crate::activity;
use crate::auth::{self, Admin, PASSWORD_MIN};
use crate::db::{all, scalar};
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody, Query};
use crate::js;
use crate::state::AppState;

/// 5 GB for a new account unless the admin says otherwise.
const DEFAULT_QUOTA: i64 = 5_368_709_120;

async fn log(state: &AppState, ctx: &Ctx, a: &auth::Account, action: &'static str, target: Option<String>, detail: Option<String>) {
    activity::log_async(state, ctx.who(a), action, target, detail).await;
}

async fn name_of(state: &AppState, id: &str) -> String {
    let i = id.to_owned();
    state
        .db
        .call(move |c| Ok(scalar::<String>(c, "SELECT username FROM users WHERE id = ?", [&i])?))
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| id.to_owned())
}

fn not_found() -> AppError {
    AppError::not_found("User not found")
}

pub async fn create_user(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin, body: JsonBody) -> AppResult<Json<Value>> {
    let username = js::string(body.get("username").filter(|v| js::truthy(Some(v)))).trim().to_owned();
    let password = body.get("password").filter(|v| js::truthy(Some(v))).map(|v| js::string(Some(v)));
    let role = if body.get("role").and_then(Value::as_str) == Some("admin") { "admin" } else { "user" };
    let Some(password) = password.filter(|_| !username.is_empty()) else {
        return Err(AppError::bad("Username and password are required"));
    };
    let n = username.clone();
    if let Some(p) = state.db.call(move |c| Ok(auth::username_problem(c, &n, None)?)).await? {
        return Err(AppError::bad(p));
    }
    if password.encode_utf16().count() < PASSWORD_MIN {
        return Err(AppError::bad(format!("Passwords need at least {PASSWORD_MIN} characters.")));
    }
    let quota = js::num(body.get("quota"));
    let quota = if quota > 0.0 { quota.floor() as i64 } else { DEFAULT_QUOTA };
    let id = crate::util::uuid();
    let hash = auth::hash_password_async(password).await?;
    let (i, n) = (id.clone(), username.clone());
    state
        .db
        .call(move |c| {
            c.execute(
                "INSERT INTO users (id, username, password_hash, role, quota_bytes, created_at) VALUES (?, ?, ?, ?, ?, datetime('now'))",
                rusqlite::params![i, n, hash, role, quota],
            )?;
            Ok(())
        })
        .await?;
    log(&state, &ctx, &a, "admin.user_created", Some(username.clone()), (role == "admin").then(|| "Admin".to_owned())).await;
    Ok(Json(json!({ "success": true, "id": id, "username": username })))
}

/// Delete an account and everything it keeps in every app.
pub async fn delete_user(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin, Path(id): Path<String>) -> AppResult<Json<Value>> {
    if id == a.id {
        return Err(AppError::bad("You cannot delete your own account."));
    }
    let i = id.clone();
    let name = state
        .db
        .tx(move |c| {
            let Some(name) = scalar::<String>(c, "SELECT username FROM users WHERE id = ?", [&i])? else { return Err(not_found()) };
            activity::forget_user(c, &i)?;
            super::devices::forget(c, &i)?;
            c.execute("DELETE FROM users WHERE id = ?", [&i])?;
            Ok(name)
        })
        .await?;
    // every app forgets the account too: Trove its files, folders, albums and counter, Tick its tasks
    crate::apps::delete_user(&state, &id).await;
    log(&state, &ctx, &a, "admin.user_deleted", Some(name), None).await;
    Ok(Json(json!({ "success": true })))
}

/// Rename an account (its sessions stay signed in: tokens are tied to the id, not the name).
pub async fn rename_user(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(a): Admin,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let username = js::string(body.get("username").filter(|v| js::truthy(Some(v)))).trim().to_owned();
    let (i, n) = (id.clone(), username.clone());
    let before = state
        .db
        .call(move |c| {
            let Some(before) = scalar::<String>(c, "SELECT username FROM users WHERE id = ?", [&i])? else { return Err(not_found()) };
            if let Some(p) = auth::username_problem(c, &n, Some(&i))? {
                return Err(AppError::bad(p));
            }
            auth::rename_user(c, &i, &n)?;
            Ok(before)
        })
        .await?;
    log(&state, &ctx, &a, "admin.user_renamed", Some(username.clone()), Some(format!("Was {before}"))).await;
    Ok(Json(json!({ "success": true, "username": username })))
}

/// Force a password reset (signs the account out everywhere).
pub async fn reset_password(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(a): Admin,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let pw = js::string(body.get("newPassword").filter(|v| js::truthy(Some(v))));
    if pw.encode_utf16().count() < PASSWORD_MIN {
        return Err(AppError::bad(format!("Passwords need at least {PASSWORD_MIN} characters.")));
    }
    let hash = auth::hash_password_async(pw).await?;
    let i = id.clone();
    if !state.db.tx(move |c| Ok(auth::set_password(c, &i, &hash)?)).await? {
        return Err(not_found());
    }
    log(&state, &ctx, &a, "admin.user_password_reset", Some(name_of(&state, &id).await), None).await;
    Ok(Json(json!({ "success": true })))
}

pub async fn set_quota(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(a): Admin,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let q = js::num(body.get("quota")).floor();
    // NaN (not a number) is refused too
    if q.is_nan() || q <= 0.0 {
        return Err(AppError::bad("Invalid quota"));
    }
    let quota = q as i64;
    let i = id.clone();
    if state.db.call(move |c| Ok(c.execute("UPDATE users SET quota_bytes = ? WHERE id = ?", rusqlite::params![quota, i])?)).await? == 0 {
        return Err(not_found());
    }
    let gb = format!("{:.2}", q / 1024f64.powi(3));
    let gb = gb.trim_end_matches('0').trim_end_matches('.');
    log(&state, &ctx, &a, "admin.user_quota", Some(name_of(&state, &id).await), Some(format!("{gb} GB"))).await;
    Ok(Json(json!({ "success": true })))
}

/// Promote or demote. The last admin can't be demoted, and nobody can demote themselves.
pub async fn set_role(
    State(state): State<AppState>,
    ctx: Ctx,
    Admin(a): Admin,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let role = if body.get("role").and_then(Value::as_str) == Some("admin") { "admin" } else { "user" };
    let (i, me) = (id.clone(), a.id.clone());
    let before = state
        .db
        .call(move |c| {
            let Some(before) = scalar::<Option<String>>(c, "SELECT role FROM users WHERE id = ?", [&i])? else { return Err(not_found()) };
            let before = before.unwrap_or_else(|| "user".into());
            if role == "user" && before == "admin" {
                if i == me {
                    return Err(AppError::bad("You can’t remove your own admin rights."));
                }
                if scalar::<i64>(c, "SELECT COUNT(*) FROM users WHERE role = 'admin'", [])?.unwrap_or(0) <= 1 {
                    return Err(AppError::bad("There must be at least one admin."));
                }
            }
            c.execute("UPDATE users SET role = ? WHERE id = ?", [role, &i])?;
            Ok(before)
        })
        .await?;
    if role != before {
        let detail = if role == "admin" { "Made admin" } else { "Admin rights removed" };
        log(&state, &ctx, &a, "admin.user_role", Some(name_of(&state, &id).await), Some(detail.into())).await;
    }
    Ok(Json(json!({ "success": true })))
}

/// Sign an account out on every device.
pub async fn sign_out(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let i = id.clone();
    if !state.db.call(move |c| Ok(auth::revoke_sessions(c, &i)?)).await? {
        return Err(not_found());
    }
    log(&state, &ctx, &a, "admin.user_signed_out", Some(name_of(&state, &id).await), None).await;
    Ok(Json(json!({ "success": true })))
}

const USERS_SQL: &str =
    "SELECT u.id, u.username, u.role, u.quota_bytes, COALESCE((SELECT bytes FROM trove.usage g WHERE g.user_id = u.id), 0) AS used_bytes,
    u.profile_image, u.created_at, u.last_login_at,
    (SELECT COUNT(*) FROM files f WHERE f.owner_id = u.id AND f.trashed_at IS NULL) AS file_count";

pub async fn users(State(state): State<AppState>, _a: Admin) -> AppResult<Json<Value>> {
    let rows = state
        .db
        .call(|c| {
            Ok(all(
                c,
                &format!(
                    "{USERS_SQL}, (SELECT COALESCE(SUM(size_bytes), 0) FROM files f WHERE f.owner_id = u.id AND f.trashed_at IS NOT NULL) AS trash_bytes
                     FROM users u ORDER BY u.role = 'admin' DESC, u.username COLLATE NOCASE"
                ),
                [],
            )?)
        })
        .await?;
    Ok(Json(json!(rows)))
}

/// Every account with its storage space and what it keeps in each app.
pub async fn console(State(state): State<AppState>, _a: Admin) -> AppResult<Json<Value>> {
    let mut users = state
        .db
        .call(|c| {
            let mut users = all(c, &format!("{USERS_SQL} FROM users u ORDER BY u.role = 'admin' DESC, u.username COLLATE NOCASE"), [])?;
            for u in &mut users {
                let id = js::string(u.get("id"));
                let space = crate::apps::space(c, &id)?.map_or(Value::Null, |s| s.raw());
                if let Some(o) = u.as_object_mut() {
                    o.insert("space".into(), space);
                }
            }
            Ok(users)
        })
        .await?;
    let others: Vec<_> = crate::apps::APPS.iter().filter(|a| !a.core).collect();
    for u in &mut users {
        let id = js::string(u.get("id"));
        let mut per_app = serde_json::Map::new();
        for a in &others {
            let (i, aid) = (id.clone(), a.id);
            let used = state.db.call(move |c| Ok(crate::apps::usage_of(c, &i, aid))).await?;
            per_app.insert(a.id.into(), json!({ "used_bytes": used, "summary": crate::apps::summary(&state, &id, a.id).await }));
        }
        if let Some(o) = u.as_object_mut() {
            o.insert("apps".into(), Value::Object(per_app));
        }
    }
    let bytes: i64 = users.iter().map(|u| u["used_bytes"].as_i64().unwrap_or(0)).sum();
    let items: i64 = users.iter().map(|u| u["file_count"].as_i64().unwrap_or(0)).sum();
    let mut apps = Vec::new();
    for a in crate::apps::APPS {
        let totals =
            if a.core { json!({ "bytes": bytes, "items": items, "label": "files" }) } else { crate::apps::totals(&state, a.id).await };
        let folder = if a.core { state.cfg.box_dir.clone() } else { state.cfg.app_data_dir(a.id) };
        apps.push(json!({
            "id": a.id, "name": a.name, "path": a.path, "color": a.color, "tagline": a.tagline, "core": a.core, "quota": a.quota,
            "status": "running", "problem": null, "totals": totals, "folder": folder,
        }));
    }
    Ok(Json(json!({
        "apps": apps,
        "disk": crate::disk::space(&state.cfg.storage_dir),
        "storage_dir": state.cfg.storage_dir,
        "version": crate::VERSION,
        "users": users,
    })))
}

/// The disk breakdown is measured at most every 30 seconds (walking the folders takes a while).
static BREAKDOWN: Mutex<Option<(Instant, String, Value)>> = Mutex::new(None);
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

pub fn mark_started() {
    let _ = STARTED.set(Instant::now());
}

fn forget_breakdown() {
    *BREAKDOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Server health: free disk space where storage lives, what AkulavBox uses, versions, memory and work.
pub async fn system(State(state): State<AppState>, _a: Admin, q: Query) -> AppResult<Json<Value>> {
    let fresh = q.get("fresh") == Some("1");
    let d = &state.jobs.downloader;
    // a refresh re-checks the tools, so installing yt-dlp / ffmpeg needs no restart
    if fresh {
        d.detect(false).await;
    }
    let cached = BREAKDOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let (at_iso, parts) = match cached {
        Some((at, iso, parts)) if !fresh && at.elapsed() < Duration::from_secs(30) => (iso, parts),
        _ => {
            let cfg = state.cfg.clone();
            let parts = tokio::task::spawn_blocking(move || {
                let part = |p: &std::path::Path| {
                    let (b, n) = crate::disk::dir_size(p);
                    json!({ "bytes": b, "files": n })
                };
                // akulavbox.db and Trove's trove.db, with their write-ahead logs
                let mut db_bytes = 0;
                for f in [&cfg.db_path, &cfg.trove_db_path] {
                    for suffix in ["", "-wal", "-shm"] {
                        db_bytes += std::fs::metadata(format!("{}{suffix}", f.display())).map_or(0, |m| m.len());
                    }
                }
                json!({
                    "files": part(&cfg.users_dir), "thumbnails": part(&cfg.thumbs_dir), "uploads_in_progress": part(&cfg.temp_dir),
                    "backups": part(&cfg.backups_dir), "database": { "bytes": db_bytes, "files": 2 },
                })
            })
            .await
            .unwrap_or_else(|_| json!({}));
            let iso = crate::util::now_iso();
            *BREAKDOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), iso.clone(), parts.clone()));
            (iso, parts)
        }
    };
    let (totals, schema) = state
        .db
        .call(|c| {
            let t = crate::db::one(
                c,
                "SELECT (SELECT COUNT(*) FROM users) AS users,
                   (SELECT COUNT(*) FROM files WHERE trashed_at IS NULL) AS files,
                   (SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE trashed_at IS NOT NULL) AS trash_bytes,
                   (SELECT COALESCE(SUM(quota_bytes), 0) FROM users) AS allocated,
                   (SELECT COALESCE(SUM(bytes), 0) FROM trove.usage) AS used",
                [],
            )?
            .unwrap_or(Value::Null);
            let schema: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            Ok((t, schema))
        })
        .await?;
    let space = crate::disk::space(&state.cfg.storage_dir);
    let app_bytes: u64 = parts.as_object().map_or(0, |o| o.values().map(|p| p["bytes"].as_u64().unwrap_or(0)).sum());
    let allocated = totals["allocated"].as_i64().unwrap_or(0);
    let used = totals["used"].as_i64().unwrap_or(0);
    // quotas promised to accounts beyond what the disk can still hold
    let overcommitted = space.map_or(0, |s| (allocated - used - i64::try_from(s.free).unwrap_or(i64::MAX)).max(0));
    let (rss, cpu_ms) = process_stats();
    Ok(Json(json!({
        "disk": space,
        "storage_dir": state.cfg.storage_dir,
        "app_bytes": app_bytes,
        "parts": parts,
        "totals": totals,
        "overcommitted": overcommitted,
        "reserve_bytes": state.cfg.disk_reserve_bytes,
        "version": crate::VERSION,
        "schema": schema,
        "runtime": "Rust",
        "platform": format!("{} {} ({})", sysinfo::System::name().unwrap_or_default(), sysinfo::System::os_version().unwrap_or_default(), std::env::consts::ARCH),
        "uptime_s": STARTED.get().map_or(0, |s| s.elapsed().as_secs()),
        "memory_rss": rss,
        "memory": { "rss": rss },
        "cpu_ms": cpu_ms,
        "work": crate::trove::downloader::work(&state).await,
        "thumbnails": "server",
        "downloader": d.status(),
        "trash_days": state.cfg.trash_days,
        "measured_at": at_iso,
    })))
}

/// This process's resident memory (bytes) and the CPU time it has used (ms).
fn process_stats() -> (u64, u64) {
    let pid = sysinfo::Pid::from_u32(std::process::id());
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    sys.process(pid).map_or((0, 0), |p| (p.memory(), p.accumulated_cpu_time()))
}

pub async fn storage_check(State(state): State<AppState>, _a: Admin) -> AppResult<Json<Value>> {
    let cfg = state.cfg.clone();
    Ok(Json(state.db.call(move |c| Ok(crate::trove::maintenance::scan(&cfg, c)?)).await?))
}

pub async fn storage_clean(State(state): State<AppState>, ctx: Ctx, Admin(a): Admin, body: JsonBody) -> AppResult<Json<Value>> {
    let on = |k: &str| body.get(k) != Some(&Value::Bool(false));
    let (o, m, u) = (on("orphans"), on("missing"), on("usage"));
    let cfg = state.cfg.clone();
    let done = state.db.call(move |c| Ok(crate::trove::maintenance::clean(&cfg, c, o, m, u)?)).await?;
    forget_breakdown();
    let n = |k: &str| done[k].as_i64().unwrap_or(0);
    let detail = format!("{} deleted, {} recovered, {} listings fixed", n("deleted"), n("recovered"), n("repaired") + n("removed_rows"));
    log(&state, &ctx, &a, "admin.storage_cleaned", None, Some(detail)).await;
    let mut out = json!({ "success": true });
    if let (Some(o), Some(d)) = (out.as_object_mut(), done.as_object()) {
        o.extend(d.clone());
    }
    Ok(Json(out))
}

pub async fn activity_log(State(state): State<AppState>, _a: Admin, q: Query) -> AppResult<Json<Value>> {
    let query = activity::Query {
        before: q.get("before").and_then(|v| v.parse().ok()),
        user_id: q.get("user").map(str::to_owned).filter(|s| !s.is_empty()),
        kind: q.get("kind").map(str::to_owned).filter(|s| !s.is_empty()),
        q: q.get("q").map(str::to_owned).filter(|s| !s.is_empty()),
        limit: q.get("limit").and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(100),
        ..Default::default()
    };
    let (items, next) = state.db.call(move |c| Ok(activity::list(c, &query)?)).await?;
    Ok(Json(activity::page(items, next)))
}
