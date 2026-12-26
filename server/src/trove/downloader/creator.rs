//! Where a download's creator lives on its site. Downloads keep the address since 11.3; for older ones
//! yt-dlp is asked about the original link once, when someone wants to go there.

use std::time::Duration;

use rusqlite::params;
use serde_json::Value;

use super::jobs::site_args;
use super::{links, meta};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::trove::library::meta_of;
use crate::trove::tools::exec_text;

/// The creator's page of an item: its address, '' when the site names none, or None when it couldn't be
/// looked up now (the video is gone, the site doesn't answer), so another try may still find it.
pub async fn creator_link(state: &AppState, owner: &str, file_id: &str) -> AppResult<Option<String>> {
    let (f, o) = (file_id.to_owned(), owner.to_owned());
    let row = state
        .db
        .call(move |c| {
            let mine = "SELECT 1 FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL";
            if crate::db::scalar::<i64>(c, mine, [&f, &o])?.is_none() {
                return Err(AppError::not_found("File not found"));
            }
            Ok(meta_of(c, &f)?.unwrap_or(Value::Null))
        })
        .await?;
    if let Some(known) = row["creator_url"].as_str() {
        return Ok(Some(known.to_owned()));
    }
    let source = row["source_url"].as_str().filter(|s| !s.is_empty());
    let source = source.ok_or_else(|| AppError::bad("This file wasn’t downloaded from a link."))?.to_owned();
    // in a task of its own: closing the page mid-way must not skip clearing the work folder
    let (st, o, f) = (state.clone(), owner.to_owned(), file_id.to_owned());
    tokio::spawn(async move { look_up(&st, &o, &f, &source).await }).await?
}

async fn look_up(state: &AppState, owner: &str, file_id: &str, source: &str) -> AppResult<Option<String>> {
    let Some(info) = ask(state, owner, source).await? else { return Ok(None) };
    let page = meta::creator_page(&info).unwrap_or_default();
    let (f, p) = (file_id.to_owned(), page.clone());
    state
        .db
        .call(move |c| {
            Ok(c.execute("UPDATE media_meta SET creator_url = ?, updated_at = datetime('now') WHERE file_id = ?", params![p, f])?)
        })
        .await?;
    Ok(Some(page))
}

/// yt-dlp's details of a link, without downloading it.
async fn ask(state: &AppState, owner: &str, url: &str) -> AppResult<Option<Value>> {
    let d = &state.jobs.downloader;
    let t = d.detected();
    if !d.settings.enabled || t.yt_version.is_none() || links::check_link(url, !d.settings.proxy.is_empty()).await.is_some() {
        return Ok(None);
    }
    let Ok(_slot) = d.lookups.acquire().await else { return Ok(None) };
    // the account's cookies are only in plain text while yt-dlp runs
    let work = state.cfg.temp_dir.join(format!("creator-{}", crate::util::uuid()));
    tokio::fs::create_dir_all(&work).await?;
    let cookies = crate::trove::cookies::write_for(&state.cfg, owner, &work);
    let mut args = site_args(&d.settings, &t, cookies.as_deref());
    args.extend(["-J", "--no-playlist", "--flat-playlist", "--", url].map(String::from));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let raw = exec_text(&t.ytdlp, &args, Duration::from_secs(60)).await;
    let _ = tokio::fs::remove_dir_all(&work).await;
    Ok(serde_json::from_str(&raw).ok().filter(Value::is_object))
}
