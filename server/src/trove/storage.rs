//! On-disk layout and encryption (unchanged since 1.0, so old files keep working):
//!   box/users/<owner>/<fileId>.enc     AES-256-CTR, IV in files.iv_hex
//!   box/users/<owner>/<fileId>.plain   while the file has a public link
//!
//! Plus the only permanent delete (`purge_file`), and storing or replacing a file that is already on
//! the server (link downloads, conversions, trims).

use std::io::SeekFrom;
use std::path::{Path, PathBuf};

use axum::body::Body;
use bytes::Bytes;
use ctr::cipher::StreamCipher;
use rusqlite::{Connection, params};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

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

/// Decrypt a stored file into a plain copy at `dest` (for ffmpeg, zips of a few files).
pub async fn decrypt_to(cfg: &Config, f: &FileRow, dest: &Path) -> std::io::Result<()> {
    copy_through(&disk_path_of(cfg, f), dest, f.is_encrypted.then(|| crypto::ctr_at(&cfg.key(), &f.iv(), 0))).await
}

/// Copy `src` to `dest`, through the keystream when there is one (encrypting and decrypting are one).
pub async fn copy_through(src: &Path, dest: &Path, mut cipher: Option<Ctr>) -> std::io::Result<()> {
    let mut input = tokio::fs::File::open(src).await?;
    let mut out = tokio::fs::File::create(dest).await?;
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = input.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        if let Some(c) = cipher.as_mut() {
            c.apply_keystream(&mut buf[..n]);
        }
        out.write_all(&buf[..n]).await?;
    }
    out.flush().await?;
    out.sync_all().await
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

/// The only permanent delete: the row and every reference to it (in the caller's transaction, or one of
/// its own), the counter, then the data and its thumbnails.
pub fn purge_file(cfg: &Config, c: &Connection, f: &FileRow) -> rusqlite::Result<()> {
    let own_tx = c.is_autocommit();
    if own_tx {
        c.execute_batch("BEGIN")?;
    }
    let r = (|| {
        for (sql, n) in PURGE {
            let args = vec![f.id.as_str(); *n];
            c.prepare_cached(sql)?.execute(rusqlite::params_from_iter(args))?;
        }
        usage::add(c, &f.owner_id, -f.size_bytes)
    })();
    if own_tx {
        if r.is_ok() {
            c.execute_batch("COMMIT")?;
        } else {
            let _ = c.execute_batch("ROLLBACK");
        }
    }
    r?;
    // the data goes once the row is gone (a leftover file is an orphan the storage check removes)
    let _ = std::fs::remove_file(disk_path_of(cfg, f));
    super::thumbs::purge(cfg, &f.owner_id, &f.id);
    Ok(())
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
/// files stay plain. Readers see the old or the new file, never half of one.
pub async fn replace_file(state: &AppState, f: &FileRow, src: &Path, filename: Option<&str>, mime: Option<&str>) -> AppResult<FileRow> {
    let size = tokio::fs::metadata(src).await?.len();
    let size_i = i64::try_from(size).unwrap_or(i64::MAX);
    let delta = size_i - f.size_bytes;
    let o = f.owner_id.clone();
    let st = state.clone();
    state.db.call(move |c| check_room(&st, c, &o, delta, size)).await?;
    let dest = disk_path_of(&state.cfg, f);
    let tmp = dest.with_extension(format!("{}.tmp", crate::util::random_hex(6)));
    let iv_hex = if f.is_encrypted { crate::util::random_hex(16) } else { f.iv_hex.clone() };
    let cipher = f.is_encrypted.then(|| crypto::ctr_at(&state.cfg.key(), &crypto::iv_from_hex(&iv_hex), 0));
    if let Err(e) = copy_through(src, &tmp, cipher).await.and_then(|()| std::fs::rename(&tmp, &dest)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    let (id, owner, name, m) = (f.id.clone(), f.owner_id.clone(), filename.map(str::to_owned), mime.map(str::to_owned));
    state
        .db
        .tx(move |c| {
            c.execute(
                "UPDATE files SET size_bytes = ?, iv_hex = ?, filename = COALESCE(?, filename), mime_type = COALESCE(?, mime_type) WHERE id = ?",
                params![size_i, iv_hex, name, m, id],
            )?;
            usage::add(c, &owner, delta)?;
            Ok(())
        })
        .await?;
    super::thumbs::purge(&state.cfg, &f.owner_id, &f.id);
    let id = f.id.clone();
    state.db.call(move |c| file_by_id(c, &id)?.ok_or_else(AppError::internal)).await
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
}
