//! On-disk layout and encryption (unchanged since 1.0, so old files keep working):
//!   box/users/<owner>/<fileId>.enc     AES-256-CTR, IV in files.iv_hex
//!   box/users/<owner>/<fileId>.plain   while the file has a public link
//!
//! Plus the only permanent delete (`purge_file`, and `purge_files` for many), and storing or replacing a
//! file that is already on the server (link downloads, conversions, trims).

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use axum::body::Body;
use bytes::Bytes;
use ctr::cipher::StreamCipher;
use rusqlite::{Connection, params};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::crypto::{self, Ctr};
use crate::config::Config;
use crate::db::{one, trove::usage};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// A row of `files`, as storage needs it.
#[derive(Debug, Clone)]
pub struct FileRow {
    pub id: String,
    pub owner_id: String,
    pub folder_id: Option<String>,
    pub filename: String,
    pub size_bytes: i64,
    pub mime_type: Option<String>,
    pub is_encrypted: bool,
    pub iv_hex: String,
    pub public_hash: Option<String>,
}

impl FileRow {
    pub fn from_value(v: &Value) -> Option<Self> {
        Some(Self {
            id: v.get("id")?.as_str()?.to_owned(),
            owner_id: v.get("owner_id")?.as_str()?.to_owned(),
            folder_id: v.get("folder_id").and_then(Value::as_str).map(str::to_owned),
            filename: v.get("filename").and_then(Value::as_str).unwrap_or("").to_owned(),
            size_bytes: v.get("size_bytes").and_then(Value::as_i64).unwrap_or(0),
            mime_type: v.get("mime_type").and_then(Value::as_str).map(str::to_owned),
            is_encrypted: v.get("is_encrypted").and_then(Value::as_i64).unwrap_or(1) != 0,
            iv_hex: v.get("iv_hex").and_then(Value::as_str).unwrap_or("").to_owned(),
            public_hash: v.get("public_hash").and_then(Value::as_str).map(str::to_owned),
        })
    }

    pub fn iv(&self) -> [u8; 16] {
        crypto::iv_from_hex(&self.iv_hex)
    }

    pub fn mime(&self) -> String {
        super::mime::guess(&self.filename, self.mime_type.as_deref())
    }
}

/// One change to a file's stored contents at a time. Saving, sharing and replacing all write the new
/// data first and its IV after; two of them at once could leave the data of one under the IV of the
/// other, which no key opens again.
#[derive(Default)]
pub struct FileLocks(Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>);

impl FileLocks {
    /// Wait for the file's turn. Read its row after this, not before.
    pub async fn lock(&self, file_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let one = {
            let mut m = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            m.retain(|_, w| w.strong_count() > 0);
            if let Some(l) = m.get(file_id).and_then(Weak::upgrade) {
                l
            } else {
                let l = Arc::new(tokio::sync::Mutex::new(()));
                m.insert(file_id.to_owned(), Arc::downgrade(&l));
                l
            }
        };
        one.lock_owned().await
    }
}

pub fn file_by_id(c: &Connection, id: &str) -> rusqlite::Result<Option<FileRow>> {
    Ok(one(c, "SELECT * FROM files WHERE id = ?", [id])?.as_ref().and_then(FileRow::from_value))
}

/// The account's own file (not in the trash).
pub fn own_file(c: &Connection, id: &str, owner: &str) -> rusqlite::Result<Option<FileRow>> {
    Ok(one(c, "SELECT * FROM files WHERE id = ? AND owner_id = ? AND trashed_at IS NULL", [id, owner])?
        .as_ref()
        .and_then(FileRow::from_value))
}

/// One path segment from the database. A restored backup's database is not to be trusted with paths:
/// "../x" or "a/b" must never reach outside box/users.
pub fn segment(s: &str) -> &str {
    if s.is_empty() || s == "." || s == ".." || s.contains(['/', '\\', '\0']) { "_invalid_" } else { s }
}

pub fn user_dir_of(cfg: &Config, user_id: &str) -> PathBuf {
    cfg.users_dir.join(segment(user_id))
}

pub fn disk_path_of(cfg: &Config, f: &FileRow) -> PathBuf {
    user_dir_of(cfg, &f.owner_id).join(format!("{}.{}", segment(&f.id), if f.is_encrypted { "enc" } else { "plain" }))
}

/// A body streaming the plain bytes start..=end of a stored file, decrypted on the fly.
pub async fn read_range(cfg: &Config, f: &FileRow, start: u64, end: u64) -> std::io::Result<Body> {
    let mut file = tokio::fs::File::open(disk_path_of(cfg, f)).await?;
    file.seek(SeekFrom::Start(start)).await?;
    let cipher = f.is_encrypted.then(|| crypto::ctr_at(&cfg.key(), &f.iv(), start));
    let remaining = end.saturating_sub(start) + 1;
    Ok(Body::from_stream(decrypting_stream(file, cipher, remaining)))
}

/// Chunks of a file, decrypted with `cipher` when there is one, `remaining` bytes in all.
pub fn decrypting_stream(
    file: tokio::fs::File,
    cipher: Option<Ctr>,
    remaining: u64,
) -> impl futures_util::Stream<Item = std::io::Result<Bytes>> + Send {
    futures_util::stream::unfold((file, cipher, remaining), |(mut file, mut cipher, remaining)| async move {
        if remaining == 0 {
            return None;
        }
        let want = usize::try_from(remaining.min(256 * 1024)).unwrap_or(256 * 1024);
        let mut buf = vec![0u8; want];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                if let Some(c) = cipher.as_mut() {
                    c.apply_keystream(&mut buf);
                }
                Some((Ok(Bytes::from(buf)), (file, cipher, remaining - n as u64)))
            }
            Err(e) => Some((Err(e), (file, cipher, 0))),
        }
    })
}

/// The whole stored file, decrypted, into memory (small files: text edits, the AI connector).
pub async fn read_all_bytes(cfg: &Config, f: &FileRow) -> std::io::Result<Vec<u8>> {
    let mut data = tokio::fs::read(disk_path_of(cfg, f)).await?;
    if f.is_encrypted {
        crypto::apply(&cfg.key(), &f.iv(), 0, &mut data);
    }
    Ok(data)
}

const COPY_BUF: usize = 1024 * 1024;

/// Copy up to `max` bytes from here to there, through the keystream when there is one.
fn pipe(input: &mut std::fs::File, out: &mut std::fs::File, mut cipher: Option<Ctr>, max: u64) -> std::io::Result<()> {
    let mut buf = vec![0u8; COPY_BUF];
    let mut left = max;
    while left > 0 {
        let want = usize::try_from(left).unwrap_or(COPY_BUF).min(COPY_BUF);
        let n = input.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        if let Some(c) = cipher.as_mut() {
            c.apply_keystream(&mut buf[..n]);
        }
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    Ok(())
}

async fn blocking<R: Send + 'static>(f: impl FnOnce() -> std::io::Result<R> + Send + 'static) -> std::io::Result<R> {
    tokio::task::spawn_blocking(f).await.map_err(std::io::Error::other)?
}

/// Decrypt a stored file into a plain working copy at `dest` (for ffmpeg). It is thrown away after the
/// job, so it isn't forced to disk.
pub async fn decrypt_to(cfg: &Config, f: &FileRow, dest: &Path) -> std::io::Result<()> {
    let (src, dest) = (disk_path_of(cfg, f), dest.to_path_buf());
    let cipher = f.is_encrypted.then(|| crypto::ctr_at(&cfg.key(), &f.iv(), 0));
    blocking(move || pipe(&mut std::fs::File::open(src)?, &mut std::fs::File::create(dest)?, cipher, u64::MAX)).await
}

/// Decrypt only the first and last `ends` bytes of a stored file, at their real places in a sparse file
/// at `dest`: enough for ffprobe to read a video's format without writing gigabytes. False when the file
/// is so small that `dest` is all of it.
pub async fn decrypt_ends(cfg: &Config, f: &FileRow, dest: &Path, ends: u64) -> std::io::Result<bool> {
    let (src, dest) = (disk_path_of(cfg, f), dest.to_path_buf());
    let (key, iv, encrypted) = (cfg.key(), f.iv(), f.is_encrypted);
    blocking(move || {
        let at = |offset: u64| encrypted.then(|| crypto::ctr_at(&key, &iv, offset));
        let mut input = std::fs::File::open(src)?;
        let mut out = std::fs::File::create(dest)?;
        let size = input.metadata()?.len();
        if size <= ends * 2 {
            pipe(&mut input, &mut out, at(0), u64::MAX)?;
            return Ok(false);
        }
        pipe(&mut input, &mut out, at(0), ends)?;
        out.set_len(size)?;
        let tail = size - ends;
        input.seek(SeekFrom::Start(tail))?;
        out.seek(SeekFrom::Start(tail))?;
        pipe(&mut input, &mut out, at(tail), ends)?;
        Ok(true)
    })
    .await
}

/// Copy `src` to `dest` for keeps (on disk when this returns), through the keystream when there is one
/// (encrypting and decrypting are one).
pub async fn copy_through(src: &Path, dest: &Path, cipher: Option<Ctr>) -> std::io::Result<()> {
    let (src, dest) = (src.to_path_buf(), dest.to_path_buf());
    blocking(move || {
        let mut out = std::fs::File::create(dest)?;
        pipe(&mut std::fs::File::open(src)?, &mut out, cipher, u64::MAX)?;
        out.sync_all()
    })
    .await
}

/// Foreign keys aren't relied on, so every reference is cleaned up by hand.
const PURGE: &[(&str, usize)] = &[
    ("DELETE FROM files WHERE id = ?", 1),
    ("DELETE FROM album_images WHERE file_id = ?", 1),
    ("DELETE FROM playlist_songs WHERE file_id = ?", 1),
    ("DELETE FROM song_covers WHERE file_id = ? OR cover_file_id = ?", 2),
    ("UPDATE albums SET cover_file_id = NULL WHERE cover_file_id = ?", 1),
    ("UPDATE collections SET cover_file_id = NULL WHERE cover_file_id = ?", 1),
    ("UPDATE playlists SET cover_file_id = NULL WHERE cover_file_id = ?", 1),
    ("DELETE FROM media_collection_items WHERE file_id = ?", 1),
    ("UPDATE media_collections SET cover_file_id = NULL WHERE cover_file_id = ?", 1),
    ("DELETE FROM media_meta WHERE file_id = ?", 1),
    ("UPDATE media_meta SET thumb_file_id = NULL WHERE thumb_file_id = ?", 1),
];

/// The rows of a purge, in the caller's transaction: the file, every reference to it, the counter.
fn forget_file(c: &Connection, f: &FileRow) -> rusqlite::Result<()> {
    for (sql, n) in PURGE {
        c.prepare_cached(sql)?.execute(rusqlite::params_from_iter(std::iter::repeat_n(f.id.as_str(), *n)))?;
    }
    usage::add(c, &f.owner_id, -f.size_bytes)
}

/// The data and thumbnails of a purged file. Only once its row is gone for good: a leftover file is an
/// orphan the storage check removes, a row without its file is a lost file.
fn remove_data(cfg: &Config, f: &FileRow) {
    let _ = std::fs::remove_file(disk_path_of(cfg, f));
    super::thumbs::purge(cfg, &f.owner_id, &f.id);
}

/// The only permanent delete: the row and every reference to it, the counter, then the data and its
/// thumbnails. For one file, outside a transaction; `purge_files` for many.
pub fn purge_file(cfg: &Config, c: &Connection, f: &FileRow) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    forget_file(&tx, f)?;
    tx.commit()?;
    remove_data(cfg, f);
    Ok(())
}

/// `purge_file` for many: `pick` chooses the files (and may delete their folders), all rows go in one
/// transaction instead of one each, and the data is removed after it, without holding the database.
/// Runs to its end even if the request that asked goes away.
pub async fn purge_files<R: Send + 'static>(
    state: &AppState,
    pick: impl FnOnce(&Connection) -> rusqlite::Result<(Vec<FileRow>, R)> + Send + 'static,
) -> AppResult<R> {
    let st = state.clone();
    let done = tokio::spawn(async move {
        let (files, r) = st
            .db
            .tx(move |c| {
                let (files, r) = pick(c)?;
                for f in &files {
                    forget_file(c, f)?;
                }
                Ok((files, r))
            })
            .await?;
        let cfg = st.cfg.clone();
        let _ = tokio::task::spawn_blocking(move || files.iter().for_each(|f| remove_data(&cfg, f))).await;
        Ok(r)
    });
    done.await.map_err(|_| AppError::internal())?
}

/// Why a file can't be stored.
fn check_room(state: &AppState, c: &Connection, owner: &str, extra: i64, size: u64) -> AppResult<()> {
    if extra > 0 && crate::apps::room(c, owner)? < extra {
        return Err(AppError::too_large("Storage quota exceeded").with("code", "QUOTA".into()));
    }
    if !crate::disk::has_room_for(&state.cfg, size) {
        return Err(AppError::new(axum::http::StatusCode::INSUFFICIENT_STORAGE, "The server’s disk is full").with("code", "DISK".into()));
    }
    Ok(())
}

/// Encrypt a file that is already on this server (a finished link download) into someone's storage.
/// Checks quota and free disk first. Returns the new row.
pub async fn store_file(state: &AppState, owner: &str, folder: Option<&str>, src: &Path, filename: &str, mime: &str) -> AppResult<FileRow> {
    let size = tokio::fs::metadata(src).await?.len();
    let size_i = i64::try_from(size).unwrap_or(i64::MAX);
    let o = owner.to_owned();
    let st = state.clone();
    state.db.call(move |c| check_room(&st, c, &o, size_i, size)).await?;
    let id = crate::util::uuid();
    let iv_hex = crate::util::random_hex(16);
    let dir = user_dir_of(&state.cfg, owner);
    tokio::fs::create_dir_all(&dir).await?;
    let dest = dir.join(format!("{id}.enc"));
    copy_through(src, &dest, Some(crypto::ctr_at(&state.cfg.key(), &crypto::iv_from_hex(&iv_hex), 0))).await?;
    let (o, fo, name, m, idc) = (owner.to_owned(), folder.map(str::to_owned), filename.to_owned(), mime.to_owned(), id.clone());
    state
        .db
        .tx(move |c| {
            c.execute(
                "INSERT INTO files (id, owner_id, folder_id, filename, size_bytes, mime_type, is_encrypted, iv_hex, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, 1, ?, datetime('now'))",
                params![idc, o, fo, name, size_i, m, iv_hex],
            )?;
            usage::add(c, &o, size_i)?;
            Ok(())
        })
        .await?;
    let idc = id.clone();
    state.db.call(move |c| file_by_id(c, &idc)?.ok_or_else(AppError::internal)).await
}

/// Swap a stored file's contents for a file on this server, keeping its id (and so its albums,
/// collections, details and share link). A fresh IV: a CTR IV is never reused with new content. Shared
/// files stay plain. Readers see the old or the new file, never half of one. `f` is the file `src` was
/// made from: if its contents changed since, the newer ones are kept and this is refused.
pub async fn replace_file(state: &AppState, f: &FileRow, src: &Path, filename: Option<&str>, mime: Option<&str>) -> AppResult<FileRow> {
    let _turn = state.jobs.locks.lock(&f.id).await;
    let size = tokio::fs::metadata(src).await?.len();
    let size_i = i64::try_from(size).unwrap_or(i64::MAX);
    let (st, id, was) = (state.clone(), f.id.clone(), f.size_bytes);
    // the row as it is now: a long conversion leaves time to share the file, or to delete it
    let f = state
        .db
        .call(move |c| {
            let f = file_by_id(c, &id)?.ok_or_else(|| AppError::not_found("The file was deleted meanwhile."))?;
            if f.size_bytes != was {
                return Err(AppError::conflict("The file changed meanwhile, so it was left as it is."));
            }
            check_room(&st, c, &f.owner_id, size_i - was, size)?;
            Ok(f)
        })
        .await?;
    let dest = disk_path_of(&state.cfg, &f);
    let tmp = dest.with_extension(format!("{}.tmp", crate::util::random_hex(6)));
    let iv_hex = if f.is_encrypted { crate::util::random_hex(16) } else { f.iv_hex.clone() };
    let cipher = f.is_encrypted.then(|| crypto::ctr_at(&state.cfg.key(), &crypto::iv_from_hex(&iv_hex), 0));
    if let Err(e) = copy_through(src, &tmp, cipher).await.and_then(|()| std::fs::rename(&tmp, &dest)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    let (id, name, m) = (f.id.clone(), filename.map(str::to_owned), mime.map(str::to_owned));
    let row = state.db.tx(move |c| set_contents(c, &id, size_i, &iv_hex, name.as_deref(), m.as_deref())).await?;
    super::thumbs::purge(&state.cfg, &f.owner_id, &f.id);
    row.ok_or_else(|| {
        // purged while the data was written: nothing points at it any more
        let _ = std::fs::remove_file(&dest);
        AppError::not_found("The file was deleted meanwhile.")
    })
}

/// Point a file's row at its new contents and move the counter by the difference. None when the file is
/// gone (then the counter already is right).
pub fn set_contents(
    c: &Connection,
    id: &str,
    size: i64,
    iv_hex: &str,
    filename: Option<&str>,
    mime: Option<&str>,
) -> AppResult<Option<FileRow>> {
    let Some(before) = file_by_id(c, id)? else { return Ok(None) };
    c.execute(
        "UPDATE files SET size_bytes = ?, iv_hex = ?, filename = COALESCE(?, filename), mime_type = COALESCE(?, mime_type) WHERE id = ?",
        params![size, iv_hex, filename, mime, id],
    )?;
    usage::add(c, &before.owner_id, size - before.size_bytes)?;
    Ok(file_by_id(c, id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_never_climb() {
        assert_eq!(segment("abc-123"), "abc-123");
        assert_eq!(segment(".."), "_invalid_");
        assert_eq!(segment("a/b"), "_invalid_");
        assert_eq!(segment(""), "_invalid_");
    }

    #[tokio::test]
    async fn one_change_to_a_file_at_a_time() {
        let locks = FileLocks::default();
        let first = locks.lock("a").await;
        assert!(tokio::time::timeout(std::time::Duration::from_millis(20), locks.lock("a")).await.is_err());
        drop(locks.lock("b").await);
        drop(first);
        drop(locks.lock("a").await);
        // finished ones aren't kept
        drop(locks.lock("c").await);
        assert_eq!(locks.0.lock().unwrap().len(), 1);
    }
}
