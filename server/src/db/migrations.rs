//! AkulavBox's schema steps (the accounts database), counted with `PRAGMA user_version`.
//!
//! Databases made by versions before 2.0 have user_version = 0 but already contain most tables, so
//! every step is idempotent: tables use IF NOT EXISTS and columns are only added when missing. Steps
//! 1–16 are the ones the Node server shipped, unchanged. Append new steps at the end and never edit a
//! step that has shipped.

use std::path::Path;

use rusqlite::Connection;

use super::{Step, add_column, has_table, quote_path, run_steps};

pub struct Outcome {
    pub from: i64,
    pub to: i64,
    /// The snapshot taken before the first pending step, if any ran on an existing database.
    pub backup: Option<String>,
}

pub const STEPS: &[Step] = &[
    Step { name: "baseline (everything created by 1.x)", up: baseline },
    Step { name: "indexes for every hot lookup (1.x scanned whole tables)", up: indexes },
    Step { name: "account security & bookkeeping (token version, created / last login)", up: account_security },
    Step { name: "trash for files and folders", up: trash },
    Step { name: "stable order for album photos and playlist songs", up: stable_order },
    Step { name: "chat read markers (unread counts survive reloads)", up: chat_reads },
    Step { name: "video collections, link downloads, where media came from", up: collections_downloads },
    Step { name: "opt-in XXX section", up: xxx },
    Step { name: "server settings and activity log", up: settings_activity },
    Step { name: "remove chat, friends and calls", up: remove_chat },
    Step { name: "faster download queue lookups", up: downloads_status },
    Step { name: "video codec (format badge, convert to AV1)", up: video_codec },
    Step { name: "one account for every app: per-user app access and quotas", up: user_apps },
    Step { name: "AI connectors: access tokens and OAuth sign-ins for AI apps", up: connector },
    Step { name: "change log: what an AI connector did", up: activity_via },
    Step { name: "every account can use every app", up: drop_user_apps },
    Step { name: "e-Management and Purse removed", up: retire_documents_budget },
    Step { name: "device sign-ins for native apps (rotating refresh tokens)", up: device_sessions },
    Step { name: "the creator's page of a download", up: creator_url },
];

pub fn latest() -> i64 {
    i64::try_from(STEPS.len()).unwrap_or(i64::MAX)
}

/// Bring the database up to date. An existing database is snapshotted to data/backups before the
/// first pending step, so an upgrade can always be undone.
pub fn migrate(c: &Connection, backups_dir: &Path) -> anyhow::Result<Outcome> {
    let snapshot = |current: i64| -> anyhow::Result<Option<String>> {
        if !has_table(c, "main", "users")? {
            return Ok(None);
        }
        std::fs::create_dir_all(backups_dir)?;
        let file = backups_dir.join(format!("akulavbox-schema{current}-before-v{}-{}.db", crate::config::VERSION, crate::util::stamp()));
        c.execute_batch(&format!("VACUUM INTO {}", quote_path(&file)))?;
        tracing::warn!("Backed up the database to {}", file.display());
        Ok(Some(file.to_string_lossy().into_owned()))
    };
    let (run, backup) = run_steps(c, STEPS, "Database", snapshot)?;
    Ok(Outcome { from: run.from, to: run.to, backup })
}

fn baseline(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS users (
          id TEXT PRIMARY KEY,
          username TEXT UNIQUE NOT NULL,
          password_hash TEXT NOT NULL,
          role TEXT DEFAULT 'user',
          quota_bytes INTEGER DEFAULT 5368709120,
          used_bytes INTEGER DEFAULT 0,
          profile_image TEXT
        );
        CREATE TABLE IF NOT EXISTS folders (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          parent_id TEXT,
          name TEXT NOT NULL,
          FOREIGN KEY(owner_id) REFERENCES users(id)
        );
        CREATE TABLE IF NOT EXISTS files (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          folder_id TEXT,
          filename TEXT NOT NULL,
          size_bytes INTEGER NOT NULL,
          mime_type TEXT,
          is_encrypted INTEGER DEFAULT 1,
          iv_hex TEXT,
          public_hash TEXT UNIQUE,
          FOREIGN KEY(owner_id) REFERENCES users(id),
          FOREIGN KEY(folder_id) REFERENCES folders(id)
        );
        CREATE TABLE IF NOT EXISTS collections (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          title TEXT NOT NULL,
          cover_file_id TEXT,
          FOREIGN KEY(owner_id) REFERENCES users(id)
        );
        CREATE TABLE IF NOT EXISTS albums (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          collection_id TEXT NOT NULL,
          title TEXT NOT NULL,
          cover_file_id TEXT,
          FOREIGN KEY(owner_id) REFERENCES users(id),
          FOREIGN KEY(collection_id) REFERENCES collections(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS album_images (
          album_id TEXT NOT NULL,
          file_id TEXT NOT NULL,
          PRIMARY KEY (album_id, file_id),
          FOREIGN KEY(album_id) REFERENCES albums(id) ON DELETE CASCADE,
          FOREIGN KEY(file_id) REFERENCES files(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS playlists (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          title TEXT NOT NULL,
          cover_file_id TEXT,
          is_favorite INTEGER DEFAULT 0,
          created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS playlist_songs (
          playlist_id TEXT NOT NULL,
          file_id TEXT NOT NULL,
          added_at DATETIME DEFAULT CURRENT_TIMESTAMP,
          PRIMARY KEY (playlist_id, file_id)
        );
        CREATE TABLE IF NOT EXISTS song_covers (
          file_id TEXT PRIMARY KEY,
          cover_file_id TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS media_meta (
          file_id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          title TEXT,
          participants TEXT DEFAULT '[]',
          tags TEXT DEFAULT '[]',
          details TEXT,
          date TEXT,
          series TEXT,
          rating INTEGER,
          duration REAL,
          thumb_file_id TEXT,
          progress TEXT,
          updated_at TEXT,
          width INTEGER,
          height INTEGER
        );
        CREATE TABLE IF NOT EXISTS friends (
          user_id TEXT NOT NULL,
          friend_id TEXT NOT NULL,
          status TEXT DEFAULT 'pending',
          PRIMARY KEY (user_id, friend_id),
          FOREIGN KEY(user_id) REFERENCES users(id),
          FOREIGN KEY(friend_id) REFERENCES users(id)
        );
        CREATE TABLE IF NOT EXISTS messages (
          id TEXT PRIMARY KEY,
          sender_id TEXT NOT NULL,
          receiver_id TEXT NOT NULL,
          content TEXT,
          type TEXT DEFAULT 'text',
          file_path TEXT,
          file_size INTEGER DEFAULT 0,
          file_mime TEXT,
          created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );
        ",
    )?;
    // columns that 1.x added one release at a time
    add_column(db, "files", "created_at", "TEXT")?;
    add_column(db, "folders", "system_key", "TEXT")?;
    add_column(db, "collections", "notes", "TEXT DEFAULT ''")?;
    add_column(db, "collections", "is_favorite", "INTEGER DEFAULT 0")?;
    add_column(db, "albums", "notes", "TEXT DEFAULT ''")?;
    add_column(db, "albums", "is_favorite", "INTEGER DEFAULT 0")?;
    add_column(db, "media_meta", "width", "INTEGER")?;
    add_column(db, "media_meta", "height", "INTEGER")?;
    db.execute_batch(
        r"
        CREATE INDEX IF NOT EXISTS idx_messages_pair ON messages(sender_id, receiver_id, created_at);
        CREATE INDEX IF NOT EXISTS idx_media_meta_owner ON media_meta(owner_id);
        CREATE INDEX IF NOT EXISTS idx_folders_system ON folders(owner_id, system_key);
        CREATE TRIGGER IF NOT EXISTS keep_1000_messages
        AFTER INSERT ON messages
        BEGIN
          DELETE FROM messages
          WHERE id NOT IN (
            SELECT id FROM messages
            WHERE (sender_id = NEW.sender_id AND receiver_id = NEW.receiver_id)
               OR (sender_id = NEW.receiver_id AND receiver_id = NEW.sender_id)
            ORDER BY created_at DESC
            LIMIT 1000
          )
          AND (
            (sender_id = NEW.sender_id AND receiver_id = NEW.receiver_id)
            OR (sender_id = NEW.receiver_id AND receiver_id = NEW.sender_id)
          );
        END;
        ",
    )
}

fn indexes(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        r"
        CREATE INDEX IF NOT EXISTS idx_files_owner_folder ON files(owner_id, folder_id);
        CREATE INDEX IF NOT EXISTS idx_files_folder ON files(folder_id);
        CREATE INDEX IF NOT EXISTS idx_folders_owner_parent ON folders(owner_id, parent_id);
        CREATE INDEX IF NOT EXISTS idx_folders_parent ON folders(parent_id);
        CREATE INDEX IF NOT EXISTS idx_album_images_file ON album_images(file_id);
        CREATE INDEX IF NOT EXISTS idx_albums_collection ON albums(collection_id);
        CREATE INDEX IF NOT EXISTS idx_albums_owner ON albums(owner_id);
        CREATE INDEX IF NOT EXISTS idx_collections_owner ON collections(owner_id);
        CREATE INDEX IF NOT EXISTS idx_playlists_owner ON playlists(owner_id);
        CREATE INDEX IF NOT EXISTS idx_playlist_songs_file ON playlist_songs(file_id);
        CREATE INDEX IF NOT EXISTS idx_media_meta_thumb ON media_meta(thumb_file_id);
        CREATE INDEX IF NOT EXISTS idx_messages_receiver ON messages(receiver_id, sender_id, created_at);
        CREATE INDEX IF NOT EXISTS idx_messages_type ON messages(type, created_at);
        CREATE INDEX IF NOT EXISTS idx_friends_friend ON friends(friend_id);
        ",
    )
}

fn account_security(db: &Connection) -> rusqlite::Result<()> {
    // Bumping token_version signs out every session of that user (password change, deletion)
    add_column(db, "users", "token_version", "INTEGER DEFAULT 0")?;
    add_column(db, "users", "created_at", "TEXT")?;
    add_column(db, "users", "last_login_at", "TEXT")
}

fn trash(db: &Connection) -> rusqlite::Result<()> {
    // trashed_at: when it went to the trash. trash_root: for items that went along with a trashed
    // folder, that folder's id (they come back when it is restored).
    add_column(db, "files", "trashed_at", "TEXT")?;
    add_column(db, "files", "trash_root", "TEXT")?;
    add_column(db, "folders", "trashed_at", "TEXT")?;
    add_column(db, "folders", "trash_root", "TEXT")?;
    db.execute_batch(
        r"
        CREATE INDEX IF NOT EXISTS idx_files_trash ON files(owner_id, trashed_at);
        CREATE INDEX IF NOT EXISTS idx_files_trash_root ON files(trash_root);
        CREATE INDEX IF NOT EXISTS idx_folders_trash ON folders(owner_id, trashed_at);
        CREATE INDEX IF NOT EXISTS idx_folders_trash_root ON folders(trash_root);
        ",
    )
}

fn stable_order(db: &Connection) -> rusqlite::Result<()> {
    add_column(db, "album_images", "added_at", "TEXT")?;
    add_column(db, "playlist_songs", "position", "INTEGER")?;
    // keep today's order: albums by insertion, playlists by when songs were added
    db.execute_batch(
        r"
        UPDATE playlist_songs SET position = (
          SELECT COUNT(*) FROM playlist_songs p2
          WHERE p2.playlist_id = playlist_songs.playlist_id
            AND (p2.added_at < playlist_songs.added_at OR (p2.added_at = playlist_songs.added_at AND p2.rowid < playlist_songs.rowid))
        ) WHERE position IS NULL;
        CREATE INDEX IF NOT EXISTS idx_playlist_songs_order ON playlist_songs(playlist_id, position);
        ",
    )
}

fn chat_reads(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS chat_reads (
          user_id TEXT NOT NULL,
          friend_id TEXT NOT NULL,
          last_read_at TEXT NOT NULL,
          PRIMARY KEY (user_id, friend_id)
        );
        INSERT OR IGNORE INTO chat_reads (user_id, friend_id, last_read_at)
        SELECT receiver_id, sender_id, MAX(created_at) FROM messages GROUP BY receiver_id, sender_id;
        ",
    )
}

fn collections_downloads(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS media_collections (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          kind TEXT NOT NULL DEFAULT 'videos',
          title TEXT NOT NULL,
          notes TEXT DEFAULT '',
          cover_file_id TEXT,
          is_favorite INTEGER DEFAULT 0,
          created_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_media_collections_owner ON media_collections(owner_id, kind);
        CREATE TABLE IF NOT EXISTS media_collection_items (
          collection_id TEXT NOT NULL,
          file_id TEXT NOT NULL,
          position INTEGER,
          added_at TEXT,
          PRIMARY KEY (collection_id, file_id)
        );
        CREATE INDEX IF NOT EXISTS idx_media_collection_items_file ON media_collection_items(file_id);
        CREATE TABLE IF NOT EXISTS downloads (
          id TEXT PRIMARY KEY,
          owner_id TEXT NOT NULL,
          url TEXT NOT NULL,
          kind TEXT NOT NULL,
          status TEXT NOT NULL,
          progress REAL DEFAULT 0,
          title TEXT,
          creator TEXT,
          file_id TEXT,
          error TEXT,
          speed REAL,
          created_at TEXT,
          updated_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_downloads_owner ON downloads(owner_id, created_at);
        ",
    )?;
    // source_id ("Youtube:abc123") lets a second paste of the same link find the copy you already have
    add_column(db, "media_meta", "source_url", "TEXT")?;
    add_column(db, "media_meta", "source_id", "TEXT")?;
    db.execute_batch("CREATE INDEX IF NOT EXISTS idx_media_meta_source ON media_meta(owner_id, source_id)")
}

fn xxx(db: &Connection) -> rusqlite::Result<()> {
    // off by default: the section, its folder and its search hits stay hidden until the user turns it on
    add_column(db, "users", "show_xxx", "INTEGER DEFAULT 0")
}

fn settings_activity(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS settings (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL,
          updated_at TEXT
        );
        CREATE TABLE IF NOT EXISTS activity (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          at TEXT NOT NULL,
          user_id TEXT,
          username TEXT,
          action TEXT NOT NULL,
          target TEXT,
          detail TEXT,
          ip TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_activity_at ON activity(at);
        CREATE INDEX IF NOT EXISTS idx_activity_user ON activity(user_id, id);
        CREATE INDEX IF NOT EXISTS idx_activity_action ON activity(action, id);
        ",
    )
}

fn remove_chat(db: &Connection) -> rusqlite::Result<()> {
    // chat attachments still on disk counted towards the sender's quota
    if has_table(db, "main", "messages")? {
        db.execute_batch(
            r"UPDATE users SET used_bytes = MAX(0, used_bytes - COALESCE((SELECT SUM(m.file_size) FROM messages m
              WHERE m.sender_id = users.id AND m.type = 'file' AND m.file_path IS NOT NULL), 0))",
        )?;
    }
    db.execute_batch(
        r"
        DROP TRIGGER IF EXISTS keep_1000_messages;
        DROP TABLE IF EXISTS chat_reads;
        DROP TABLE IF EXISTS messages;
        DROP TABLE IF EXISTS friends;
        ",
    )
}

fn downloads_status(db: &Connection) -> rusqlite::Result<()> {
    // the queue looks jobs up by status every few seconds while anything is running
    db.execute_batch("CREATE INDEX IF NOT EXISTS idx_downloads_status ON downloads(status)")
}

fn video_codec(db: &Connection) -> rusqlite::Result<()> {
    // ffprobe's codec_name of the first video stream ("av1", "h264", …); '' when it couldn't be read
    add_column(db, "media_meta", "video_codec", "TEXT")
}

fn user_apps(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS user_apps (
          user_id TEXT NOT NULL,
          app TEXT NOT NULL,
          enabled INTEGER NOT NULL DEFAULT 1,
          quota_bytes INTEGER,
          PRIMARY KEY (user_id, app)
        );
        ",
    )
}

fn connector(db: &Connection) -> rusqlite::Result<()> {
    // connector_tokens: what an AI app may do in each app of an account. Only SHA-256 hashes of the
    // tokens are kept. oauth_clients: apps that registered themselves (RFC 7591); oauth_codes: one-time
    // codes (PKCE).
    db.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS connector_tokens (
          id TEXT PRIMARY KEY,
          user_id TEXT NOT NULL,
          name TEXT NOT NULL,
          kind TEXT NOT NULL DEFAULT 'token',
          client_id TEXT,
          token_hash TEXT NOT NULL UNIQUE,
          prefix TEXT NOT NULL,
          refresh_hash TEXT UNIQUE,
          scopes TEXT NOT NULL,
          created_at TEXT NOT NULL DEFAULT (datetime('now')),
          last_used_at TEXT,
          expires_at TEXT,
          refresh_expires_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_connector_tokens_user ON connector_tokens(user_id);
        CREATE TABLE IF NOT EXISTS oauth_clients (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          redirect_uris TEXT NOT NULL,
          created_at TEXT NOT NULL DEFAULT (datetime('now')),
          last_used_at TEXT
        );
        CREATE TABLE IF NOT EXISTS oauth_codes (
          code_hash TEXT PRIMARY KEY,
          client_id TEXT NOT NULL,
          user_id TEXT NOT NULL,
          redirect_uri TEXT NOT NULL,
          challenge TEXT NOT NULL,
          scopes TEXT NOT NULL,
          expires_at INTEGER NOT NULL
        );
        ",
    )
}

fn activity_via(db: &Connection) -> rusqlite::Result<()> {
    // via: who made a change for the account ("AI connector “Claude”"); empty for the account's own pages
    add_column(db, "activity", "via", "TEXT")
}

fn drop_user_apps(db: &Connection) -> rusqlite::Result<()> {
    // per-account app access and per-app limits are gone: the account's storage is the only limit
    db.execute_batch("DROP TABLE IF EXISTS user_apps; DELETE FROM settings WHERE key = 'apps.defaults';")
}

fn retire_documents_budget(db: &Connection) -> rusqlite::Result<()> {
    // 11.0 removed e-Management and Purse with their data (their folders go in apps::retire). What
    // the log recorded of them goes too; the connectors' scopes for them are dropped as they are read.
    db.execute_batch(
        r"DELETE FROM activity WHERE action IN ('change.documents', 'change.budget', 'connector.documents', 'connector.budget');",
    )
}

fn device_sessions(db: &Connection) -> rusqlite::Result<()> {
    // A native app (the iPhone app) signs in once per device: a short-lived access token and a refresh
    // token, both random and stored only as SHA-256. `token_version` is the account's at sign-in, so
    // "sign out everywhere" and a password change end device sign-ins too. Times are Unix milliseconds.
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS device_sessions (
          id TEXT PRIMARY KEY,
          user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          platform TEXT,
          app_version TEXT,
          access_hash TEXT UNIQUE,
          access_expires_at INTEGER,
          refresh_hash TEXT UNIQUE NOT NULL,
          prev_refresh_hash TEXT,
          refresh_expires_at INTEGER NOT NULL,
          token_version INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL DEFAULT (datetime('now')),
          last_used_at TEXT,
          last_ip TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_device_sessions_user ON device_sessions(user_id);
        CREATE INDEX IF NOT EXISTS idx_device_sessions_prev ON device_sessions(prev_refresh_hash);
        ",
    )
}

fn creator_url(db: &Connection) -> rusqlite::Result<()> {
    // where the creator of a download lives on its site; NULL = never looked, '' = the site names none
    add_column(db, "media_meta", "creator_url", "TEXT")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_run_on_an_empty_database_and_again() {
        let c = Connection::open_in_memory().unwrap();
        let dir = std::env::temp_dir();
        let o = migrate(&c, &dir).unwrap();
        assert_eq!((o.from, o.to), (0, latest()));
        let again = migrate(&c, &dir).unwrap();
        assert_eq!((again.from, again.to), (latest(), latest()));
    }
}
