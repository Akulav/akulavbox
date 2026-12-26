//! Where a download's creator lives on its site. Downloads keep the address since 11.3; for older ones
//! yt-dlp is asked about the original link: slowly in the background, so the button is ready before
//! anyone clicks it, or right away when someone does.

use std::collections::HashSet;
use std::time::Duration;

use rusqlite::{OptionalExtension, params};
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
    tokio::spawn(async move { look_up(&st, &o, &f, &source, true).await }).await?
}

/// `cookies`: ask with the account's saved sign-in.
async fn look_up(state: &AppState, owner: &str, file_id: &str, source: &str, cookies: bool) -> AppResult<Option<String>> {
    let Some(info) = ask(state, owner, source, cookies).await? else { return Ok(None) };
    let page = meta::creator_page(&info).unwrap_or_default();
    let (f, o, src, p) = (file_id.to_owned(), owner.to_owned(), source.to_owned(), page.clone());
    state
        .db
        .call(move |c| {
            // a video and the song made from it share the link: one answer does for both. updated_at stays
            // as it is, it orders "recently played"
            let sql =
                "UPDATE media_meta SET creator_url = ? WHERE file_id = ? OR (owner_id = ? AND source_url = ? AND creator_url IS NULL)";
            Ok(c.execute(sql, params![p, f, o, src])?)
        })
        .await?;
    Ok(Some(page))
}

/// The longest pause after lookups that found nothing.
const LONGEST: Duration = Duration::from_secs(3600);
/// When every download was tried: how long until the ones without an answer get another try.
const AGAIN: Duration = Duration::from_secs(24 * 3600);

/// Fill in the creators of downloads from before 11.3, one every CREATOR_LOOKUP_SECONDS (0 = only when
/// clicked), and only while nothing downloads: many quick requests get a server blocked by the sites.
pub fn fill_in(state: &AppState) {
    let pause = Duration::from_secs(crate::config::env_num("CREATOR_LOOKUP_SECONDS", 60));
    if pause.is_zero() || !state.jobs.downloader.settings.enabled {
        return;
    }
    let st = state.clone();
    tokio::spawn(async move {
        let mut tried = HashSet::new();
        let mut wait = pause;
        loop {
            tokio::time::sleep(wait).await;
            wait = match fill_one(&st, &mut tried).await {
                Ok(Step::Found | Step::Busy) => pause,
                // the video is gone, or the site has had enough of us: slower each time
                Ok(Step::Nothing) => (wait * 2).min(LONGEST.max(pause)),
                Ok(Step::AllTried) => {
                    tried.clear();
                    AGAIN
                }
                Err(e) => {
                    tracing::warn!("looking up a creator failed: {e:?}");
                    LONGEST
                }
            };
        }
    });
}

enum Step {
    Found,
    Nothing,
    /// Something downloads, or yt-dlp isn't there yet.
    Busy,
    AllTried,
}

async fn fill_one(state: &AppState, tried: &mut HashSet<String>) -> AppResult<Step> {
    if state.jobs.downloader.detected().yt_version.is_none() {
        return Ok(Step::Busy);
    }
    let seen = tried.clone();
    let (busy, next) = state
        .db
        .call(move |c| {
            let active = format!("SELECT 1 FROM downloads WHERE status IN {} LIMIT 1", super::ACTIVE_SQL);
            if c.query_row(&active, [], |_| Ok(())).optional()?.is_some() {
                return Ok((true, None));
            }
            let mut q = c.prepare_cached(
                "SELECT m.file_id, f.owner_id, m.source_url FROM media_meta m JOIN files f ON f.id = m.file_id
                 WHERE m.creator_url IS NULL AND m.source_url LIKE 'http%' AND f.trashed_at IS NULL
                 ORDER BY f.created_at DESC, f.id",
            )?;
            let mut rows = q.query([])?;
            while let Some(r) = rows.next()? {
                let id: String = r.get(0)?;
                if !seen.contains(&id) {
                    return Ok((false, Some((id, r.get::<_, String>(1)?, r.get::<_, String>(2)?))));
                }
            }
            Ok((false, None))
        })
        .await?;
    if busy {
        return Ok(Step::Busy);
    }
    let Some((id, owner, source)) = next else { return Ok(Step::AllTried) };
    tried.insert(id.clone());
    // without the account's cookies: sites may suspend an account that asks for page after page on its own
    Ok(if look_up(state, &owner, &id, &source, false).await?.is_some() { Step::Found } else { Step::Nothing })
}

/// yt-dlp's details of a link, without downloading it.
async fn ask(state: &AppState, owner: &str, url: &str, cookies: bool) -> AppResult<Option<Value>> {
    let d = &state.jobs.downloader;
    let t = d.detected();
    if !d.settings.enabled || t.yt_version.is_none() || links::check_link(url, !d.settings.proxy.is_empty()).await.is_some() {
        return Ok(None);
    }
    let Ok(_slot) = d.lookups.acquire().await else { return Ok(None) };
    // the account's cookies are only in plain text while yt-dlp runs
    let work = state.cfg.temp_dir.join(format!("creator-{}", crate::util::uuid()));
    tokio::fs::create_dir_all(&work).await?;
    let cookies = if cookies { crate::trove::cookies::write_for(&state.cfg, owner, &work) } else { None };
    let mut args = site_args(&d.settings, &t, cookies.as_deref());
    args.extend(["-J", "--no-playlist", "--flat-playlist", "--", url].map(String::from));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let raw = exec_text(&t.ytdlp, &args, Duration::from_secs(60)).await;
    let _ = tokio::fs::remove_dir_all(&work).await;
    Ok(serde_json::from_str(&raw).ok().filter(Value::is_object))
}
