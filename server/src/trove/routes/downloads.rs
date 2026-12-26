//! Link downloads (yt-dlp), saving videos as songs, trims and AV1 conversions, all through the job
//! queue in `trove::downloader`; plus the account's sign-in cookies for downloads.

use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};

use crate::auth::{Admin, User};
use crate::error::{AppError, AppResult};
use crate::http::{JsonBody, Query};
use crate::state::AppState;
use crate::trove::downloader::{self as dl, KIND_IDS, links};
use crate::trove::{cookies, library};

fn flag(s: &Value, k: &str) -> bool {
    s[k].as_bool().unwrap_or(false)
}

fn not_ready(s: &Value, needs: &str) -> AppError {
    AppError::new(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        if flag(s, "installing") { "ffmpeg is still being set up. Try again in a minute.".to_owned() } else { needs.to_owned() },
    )
}

fn id_strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(|x| crate::js::string(Some(x))).collect(),
        Some(v) if crate::js::truthy(Some(v)) => vec![crate::js::string(Some(v))],
        _ => vec![],
    }
}

/// Is the downloader ready? (yt-dlp, ffmpeg, AV1, and whether they are being installed right now)
pub async fn status(State(state): State<AppState>, _u: User) -> Json<Value> {
    Json(state.jobs.downloader.status())
}

/// My recent downloads: ?kind=video|audio|xxx.
pub async fn list(State(state): State<AppState>, User(u): User, q: Query) -> AppResult<Json<Value>> {
    let kind = q.get("kind").filter(|k| KIND_IDS.contains(k)).map(str::to_owned);
    let mut rows = state.db.call(move |c| Ok(dl::list_jobs(c, &u.id, kind.as_deref())?)).await?;
    state.jobs.downloader.add_live(&mut rows);
    Ok(Json(json!(rows)))
}

/// { url, kind: 'video' | 'audio' | 'xxx' }. Playlist and channel links become one download per entry;
/// `akulavbox:video/<id>` links (a retried "save as song") are conversions of my own videos.
pub async fn add(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let d = &state.jobs.downloader;
    let s = d.status();
    if !flag(&s, "enabled") {
        return Err(AppError::forbidden("Link downloads are turned off on this server."));
    }
    let urls: Vec<String> = body.str("url").split_whitespace().take(50).map(str::to_owned).collect();
    let kind = body.get("kind").and_then(Value::as_str).filter(|k| KIND_IDS.contains(k)).unwrap_or("video").to_owned();
    let uid = u.id.clone();
    if kind == "xxx" && !state.db.call(move |c| Ok(library::shows_xxx(c, &uid))).await? {
        return Err(AppError::forbidden("The XXX section is turned off. Turn it on in Trove settings."));
    }
    if urls.is_empty() {
        return Err(AppError::bad("Paste a link first."));
    }
    let (internal, links_in): (Vec<String>, Vec<String>) = urls.into_iter().partition(|u| dl::is_internal(u));
    if !links_in.is_empty() && !flag(&s, "available") {
        return Err(AppError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            if flag(&s, "installing") {
                "The downloader is still being set up. Try again in a minute."
            } else {
                "The downloader isn’t available on this server."
            },
        ));
    }
    let proxy = !d.settings.proxy.is_empty();
    for l in &links_in {
        if let Some(p) = links::check_link(l, proxy).await {
            return Err(AppError::bad(p));
        }
    }
    let ids = state
        .db
        .tx(move |c| {
            let mut ids = Vec::new();
            for l in &links_in {
                ids.push(dl::add_job(c, &u.id, l, &kind, None)?);
            }
            for l in &internal {
                if let Some(id) = dl::add_internal(c, &u.id, l)? {
                    ids.push(id);
                }
            }
            Ok(ids)
        })
        .await?;
    if ids.is_empty() {
        return Err(AppError::not_found("That video is no longer in your library."));
    }
    d.kick();
    Ok(Json(json!({ "success": true, "ids": ids })))
}

fn check_batch(files: &[String]) -> AppResult<()> {
    if files.len() > dl::BATCH_MAX {
        return Err(AppError::bad(format!("That’s more than {} videos. Convert them in smaller batches.", dl::BATCH_MAX)));
    }
    Ok(())
}

/// Save videos as songs in Music: { file_ids, delete_videos? }. Same title, creator, tags and artwork.
/// `delete_videos` moves each video to the trash once its song is stored.
pub async fn from_videos(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let s = state.jobs.downloader.status();
    if !flag(&s, "convert") {
        return Err(not_ready(&s, "Converting needs ffmpeg, which isn’t available on this server."));
    }
    let files = id_strings(body.get("file_ids"));
    check_batch(&files)?;
    let trash = body.get("delete_videos").and_then(Value::as_bool).unwrap_or(false);
    let (ids, skipped) = state.db.tx(move |c| dl::add_conversions(c, &u.id, &files, trash)).await?;
    if ids.is_empty() {
        return Err(AppError::bad(if skipped > 0 {
            "Those videos are already being saved as songs."
        } else {
            "Pick one or more videos from your library."
        }));
    }
    state.jobs.downloader.kick();
    Ok(Json(json!({ "success": true, "ids": ids, "skipped": skipped })))
}

/// Trim one of my videos or songs: { file_id, start, end (seconds), exact?, copy? }.
pub async fn trim(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let s = state.jobs.downloader.status();
    if !flag(&s, "convert") {
        return Err(not_ready(&s, "Trimming needs ffmpeg, which isn’t available on this server."));
    }
    let file = crate::js::string(body.get("file_id"));
    let (start, end) = (crate::js::num(body.get("start")), crate::js::num(body.get("end")));
    let (exact, copy) = (crate::js::truthy(body.get("exact")), crate::js::truthy(body.get("copy")));
    let id = state.db.call(move |c| dl::add_trim(c, &u.id, &file, start, end, exact, copy)).await?;
    state.jobs.downloader.kick();
    Ok(Json(json!({ "success": true, "id": id })))
}

/// Re-encode my videos to AV1 in place: { file_ids }. Ones already in AV1 are skipped.
pub async fn av1(State(state): State<AppState>, User(u): User, body: JsonBody) -> AppResult<Json<Value>> {
    let s = state.jobs.downloader.status();
    if !flag(&s, "encode_av1") {
        return Err(not_ready(&s, "Converting to AV1 needs ffmpeg with an AV1 encoder, which isn’t available on this server."));
    }
    let files = id_strings(body.get("file_ids"));
    check_batch(&files)?;
    let (ids, skipped) = state.db.tx(move |c| dl::add_av1(c, &u.id, &files)).await?;
    if ids.is_empty() {
        return Err(AppError::bad(if skipped > 0 {
            "Those videos are already AV1 or already converting."
        } else {
            "Pick one or more videos from your library."
        }));
    }
    state.jobs.downloader.kick();
    Ok(Json(json!({ "success": true, "ids": ids, "skipped": skipped })))
}

/// Cancel a running download, or remove a finished one from the list.
pub async fn cancel(State(state): State<AppState>, User(u): User, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let st = state.clone();
    if !state.db.call(move |c| Ok(dl::cancel(&st, c, &id, &u.id)?)).await? {
        return Err(AppError::not_found("Download not found"));
    }
    Ok(Json(json!({ "success": true })))
}

pub async fn clear(State(state): State<AppState>, User(u): User) -> AppResult<Json<Value>> {
    let n = state.db.call(move |c| Ok(dl::clear_finished(c, &u.id)?)).await?;
    Ok(Json(json!({ "success": true, "removed": n })))
}

/// My sign-in cookies for age-restricted or members-only videos. The values never leave the server.
pub async fn cookies_info(State(state): State<AppState>, User(u): User) -> Json<Value> {
    Json(cookies::info(&state.cfg, &u.id))
}

pub async fn cookies_save(State(state): State<AppState>, User(u): User, body: JsonBody<{ 2 * 1024 * 1024 }>) -> AppResult<Json<Value>> {
    let mut out = json!({ "success": true });
    let saved = cookies::save(&state.cfg, &u.id, &body.str("text"))?;
    if let (Some(o), Value::Object(s)) = (out.as_object_mut(), saved) {
        o.extend(s);
    }
    Ok(Json(out))
}

pub async fn cookies_remove(State(state): State<AppState>, User(u): User) -> Json<Value> {
    Json(json!({ "success": cookies::remove(&state.cfg, &u.id) }))
}

/// Admin: reinstall the tools, or update yt-dlp now. Runs in the background; poll /status.
pub async fn tools(State(state): State<AppState>, _a: Admin, body: JsonBody) -> Json<Value> {
    let update = body.get("action").and_then(Value::as_str) == Some("update");
    let st = state.clone();
    tokio::spawn(async move {
        let d = &st.jobs.downloader;
        if update {
            d.tools.update().await;
        } else {
            d.tools.ensure(true).await;
        }
        d.detect(false).await;
        d.kick();
    });
    Json(json!({ "success": true, "started": if update { "update" } else { "install" } }))
}
