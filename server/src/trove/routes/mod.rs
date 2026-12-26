//! Trove's API at /api/… and public share links at /shared/<hash>.

mod albums;
mod downloads;
pub mod files;
mod library;
mod media;
mod music;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::routing::{delete, get, patch, post, put};

use crate::auth::User;
use crate::http::JsonBody;
use crate::state::AppState;
use albums::Table;

/// 50 GB a file, the most a single upload request may carry.
pub const UPLOAD_MAX: usize = 50 * 1024 * 1024 * 1024;

/// Title, notes and favourite routes, the same for photo collections and albums.
fn titled(table: Table) -> Router<AppState> {
    let base = match table {
        Table::Collections => "/api/collections/{id}",
        Table::Albums => "/api/albums/{id}",
    };
    Router::new()
        .route(
            &format!("{base}/title"),
            patch(move |State(s): State<AppState>, User(u): User, Path(id): Path<String>, b: JsonBody| {
                albums::rename(s, u.id, table, id, b)
            }),
        )
        .route(
            &format!("{base}/notes"),
            patch(move |State(s): State<AppState>, User(u): User, Path(id): Path<String>, b: JsonBody| {
                albums::notes(s, u.id, table, id, b)
            }),
        )
        .route(
            &format!("{base}/favorite"),
            patch(move |State(s): State<AppState>, User(u): User, Path(id): Path<String>| albums::favorite(s, u.id, table, id)),
        )
}

pub fn router() -> Router<AppState> {
    Router::new()
        // folders and files
        .route("/api/folders", post(files::create))
        .route("/api/folders/path", post(files::make_path))
        .route("/api/folders/all", get(files::all_folders))
        .route("/api/folders/{id}", delete(files::delete_folder))
        .route("/api/folders/{id}/name", patch(files::rename_folder))
        .route("/api/folders/{id}/move", patch(files::move_folder_route))
        .route("/api/folders/{id}/download", get(albums::folder_zip))
        .route("/api/directory", get(files::directory))
        .route("/api/directory/", get(files::directory))
        .route("/api/directory/{folder}", get(files::directory))
        .route("/api/search", get(files::search))
        .route("/api/files/upload", post(files::upload).layer(DefaultBodyLimit::max(UPLOAD_MAX)))
        .route("/api/files/upload/{upload}", get(files::upload_status).put(files::upload_raw).layer(DefaultBodyLimit::max(UPLOAD_MAX)))
        .route("/api/files/dims", post(media::dims))
        .route("/api/files/{id}", get(files::file_info).delete(files::delete_file))
        .route("/api/files/{id}/move", patch(files::move_file_route))
        .route("/api/files/{id}/name", patch(files::rename_file))
        .route("/api/files/{id}/share", patch(files::share))
        .route("/api/files/{id}/content", put(files::save_content))
        .route("/api/files/{id}/view", get(media::view))
        .route("/api/files/{id}/thumb", get(media::thumb).put(media::put_thumb).layer(DefaultBodyLimit::max(3 * 1024 * 1024)))
        .route("/api/thumbs/status", get(media::thumbs_status))
        .route("/api/items/move", post(files::move_items))
        .route("/api/items/trash", post(files::trash_items))
        .route("/api/zip", post(albums::selection_zip))
        .route("/shared/{hash}", get(media::shared))
        // native apps: changes since a cursor, and a status that can wait for one
        .route("/api/sync/changes", get(crate::trove::sync::changes))
        .route("/api/sync/status", get(crate::trove::sync::status))
        // the trash
        .route("/api/trash", get(media::trash_list).delete(media::trash_empty))
        .route("/api/trash/restore", post(media::trash_restore))
        .route("/api/trash/delete", post(media::trash_delete))
        // photo collections and albums
        .route("/api/collections", get(albums::collections).post(albums::create_collection))
        .route("/api/collections/{id}", delete(albums::delete_collection))
        .route("/api/collections/{id}/cover", patch(albums::collection_cover))
        .route("/api/collections/{id}/download", get(albums::collection_zip))
        .route("/api/collections/{id}/images", get(albums::collection_images))
        .route("/api/collections/{id}/albums", get(albums::albums).post(albums::create_album))
        .route("/api/albums/{id}", delete(albums::delete_album))
        .route("/api/albums/{id}/download", get(albums::album_zip))
        .route("/api/albums/{id}/images", get(albums::album_images).post(albums::add_image))
        .route("/api/albums/{id}/images/bulk", post(albums::add_images_bulk))
        .route("/api/albums/{id}/images/remove", post(albums::remove_images))
        .route("/api/albums/{id}/images/{file}", delete(albums::remove_image))
        .route("/api/albums/{id}/cover", patch(albums::album_cover))
        .merge(titled(Table::Collections))
        .merge(titled(Table::Albums))
        // music
        .route("/api/music/songs", get(music::songs))
        .route("/api/music/songs/{id}/cover", post(music::song_cover))
        .route("/api/music/playlists", get(music::playlists).post(music::create_playlist))
        .route("/api/music/playlists/{id}", delete(music::delete_playlist))
        .route("/api/music/playlists/{id}/title", patch(music::rename_playlist))
        .route("/api/music/playlists/{id}/favorite", patch(music::favorite_playlist))
        .route("/api/music/playlists/{id}/cover", patch(music::playlist_cover))
        .route("/api/music/playlists/{id}/songs", get(music::playlist_songs).post(music::add_song))
        .route("/api/music/playlists/{id}/songs/bulk", post(music::add_songs_bulk))
        .route("/api/music/playlists/{id}/songs/remove", post(music::remove_songs))
        .route("/api/music/playlists/{id}/songs/{file}", delete(music::remove_song))
        .route("/api/music/playlists/{id}/order", put(music::order))
        // library sections and video/book collections
        .route("/api/library/folder/{key}", get(library::folder))
        .route("/api/library/meta/bulk", post(library::bulk_meta))
        .route("/api/library/meta/{file}", patch(library::patch_meta))
        .route("/api/library/creator/{file}", post(library::creator))
        .route("/api/library/{section}", get(library::section))
        .route("/api/media-collections", get(library::collections).post(library::create_collection))
        .route("/api/media-collections/{id}", patch(library::update_collection).delete(library::delete_collection))
        .route("/api/media-collections/{id}/favorite", patch(library::favorite_collection))
        .route("/api/media-collections/{id}/items", get(library::collection_items).post(library::add_items))
        .route("/api/media-collections/{id}/items/remove", post(library::remove_items))
        .route("/api/media-collections/{id}/order", put(library::order_items))
        // link downloads
        .route("/api/downloads", get(downloads::list).post(downloads::add))
        .route("/api/downloads/status", get(downloads::status))
        .route("/api/downloads/from-videos", post(downloads::from_videos))
        .route("/api/downloads/trim", post(downloads::trim))
        .route("/api/downloads/av1", post(downloads::av1))
        .route("/api/downloads/clear", post(downloads::clear))
        .route("/api/downloads/tools", post(downloads::tools))
        .route("/api/downloads/cookies", get(downloads::cookies_info).put(downloads::cookies_save).delete(downloads::cookies_remove))
        .route("/api/downloads/{id}", delete(downloads::cancel))
}
