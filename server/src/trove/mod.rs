//! Trove (/box/): files, photos, music, videos and books, encrypted at rest. The core app of AkulavBox:
//! every account has it.
//!
//!   storage, crypto  the on-disk format and the only permanent delete
//!   thumbs, mime     thumbnails and types
//!   trash, cookies   the trash, saved sign-in cookies for link downloads
//!   routes/          the API at /api/… (files, media, zip, trash, albums, music, library, collections,
//!                    downloads), and the page at /box/

pub mod collections;
pub mod connector;
pub mod cookies;
pub mod crypto;
pub mod downloader;
pub mod hwenc;
pub mod library;
pub mod maintenance;
pub mod mime;
pub mod routes;
pub mod serve;
pub mod storage;
pub mod sync;
pub mod thumbs;
pub mod tools;
pub mod trash;
pub mod zip;

use tokio::sync::Semaphore;

use crate::db::trove::usage;
use crate::state::AppState;

/// Trove's background work.
pub struct Jobs {
    /// Photos made into thumbnails at once (each holds its file and its decoded pixels).
    pub thumbs: Semaphore,
    pub downloader: downloader::Downloader,
    pub locks: storage::FileLocks,
}

impl Jobs {
    pub fn new(cfg: &crate::config::Config) -> Self {
        Self { thumbs: Semaphore::new(2), downloader: downloader::Downloader::new(cfg), locks: storage::FileLocks::default() }
    }
}

/// Foreign keys aren't relied on, so delete-user removes every row by hand (children first).
const FORGET: &[&str] = &[
    "DELETE FROM album_images WHERE album_id IN (SELECT id FROM albums WHERE owner_id = ?)",
    "DELETE FROM albums WHERE owner_id = ?",
    "DELETE FROM collections WHERE owner_id = ?",
    "DELETE FROM playlist_songs WHERE playlist_id IN (SELECT id FROM playlists WHERE owner_id = ?)",
    "DELETE FROM playlists WHERE owner_id = ?",
    "DELETE FROM song_covers WHERE file_id IN (SELECT id FROM files WHERE owner_id = ?)",
    "DELETE FROM media_meta WHERE owner_id = ?",
    "DELETE FROM media_collection_items WHERE collection_id IN (SELECT id FROM media_collections WHERE owner_id = ?)",
    "DELETE FROM media_collections WHERE owner_id = ?",
    "DELETE FROM downloads WHERE owner_id = ?",
    "DELETE FROM files WHERE owner_id = ?",
    "DELETE FROM folders WHERE owner_id = ?",
    // last: deleting the rows above left tombstones
    "DELETE FROM sync_log WHERE owner_id = ?",
];

/// Everything of an account: rows, stored files, thumbnails, saved cookies.
pub async fn delete_user(state: &AppState, user_id: &str) {
    let uid = user_id.to_owned();
    let r = state
        .db
        .tx(move |c| {
            for sql in FORGET {
                c.execute(sql, [&uid])?;
            }
            usage::forget(c, &uid)?;
            Ok(())
        })
        .await;
    if r.is_err() {
        tracing::error!("Trove couldn’t remove an account's rows");
    }
    let _ = tokio::fs::remove_dir_all(storage::user_dir_of(&state.cfg, user_id)).await;
    thumbs::purge_user(&state.cfg, user_id);
    cookies::remove(&state.cfg, user_id);
}
