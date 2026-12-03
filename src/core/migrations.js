const fs = require('fs');
const path = require('path');
const { addColumn, runSteps } = require('./sqlite');

// ---------------------------------------------------------------------------
// AkulavBox's schema steps (the accounts database), run with core/sqlite.js
// runSteps and counted with SQLite's `PRAGMA user_version`.
//
// Databases made by versions before 2.0 have user_version = 0 but already
// contain most tables, so every step is idempotent: tables use IF NOT EXISTS
// and columns are only added when missing. Append new steps at the end and
// never edit a step that has shipped.
// ---------------------------------------------------------------------------

const MIGRATIONS = [
  {
    name: 'baseline (everything created by 1.x)',
    up(db) {
      db.exec(`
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
      `);
      // columns that 1.x added one release at a time
      addColumn(db, 'files', 'created_at', 'TEXT');
      addColumn(db, 'folders', 'system_key', 'TEXT');
      addColumn(db, 'collections', 'notes', "TEXT DEFAULT ''");
      addColumn(db, 'collections', 'is_favorite', 'INTEGER DEFAULT 0');
      addColumn(db, 'albums', 'notes', "TEXT DEFAULT ''");
      addColumn(db, 'albums', 'is_favorite', 'INTEGER DEFAULT 0');
      addColumn(db, 'media_meta', 'width', 'INTEGER');
      addColumn(db, 'media_meta', 'height', 'INTEGER');
      db.exec(`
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
      `);
    },
  },
  {
    name: 'indexes for every hot lookup (1.x scanned whole tables)',
    up(db) {
      db.exec(`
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
      `);
    },
  },
  {
    name: 'account security & bookkeeping (token version, created / last login)',
    up(db) {
      // Bumping token_version signs out every session of that user (password change, deletion)
      addColumn(db, 'users', 'token_version', 'INTEGER DEFAULT 0');
      addColumn(db, 'users', 'created_at', 'TEXT');
      addColumn(db, 'users', 'last_login_at', 'TEXT');
    },
  },
  {
    name: 'trash for files and folders',
    up(db) {
      // trashed_at: when it went to the trash. trash_root: for items that went along
      // with a trashed folder, that folder's id (they come back when it is restored).
      addColumn(db, 'files', 'trashed_at', 'TEXT');
      addColumn(db, 'files', 'trash_root', 'TEXT');
      addColumn(db, 'folders', 'trashed_at', 'TEXT');
      addColumn(db, 'folders', 'trash_root', 'TEXT');
      db.exec(`
        CREATE INDEX IF NOT EXISTS idx_files_trash ON files(owner_id, trashed_at);
        CREATE INDEX IF NOT EXISTS idx_files_trash_root ON files(trash_root);
        CREATE INDEX IF NOT EXISTS idx_folders_trash ON folders(owner_id, trashed_at);
        CREATE INDEX IF NOT EXISTS idx_folders_trash_root ON folders(trash_root);
      `);
    },
  },
  {
    name: 'stable order for album photos and playlist songs',
    up(db) {
      addColumn(db, 'album_images', 'added_at', 'TEXT');
      addColumn(db, 'playlist_songs', 'position', 'INTEGER');
      // keep today's order: albums by insertion, playlists by when songs were added
      db.exec(`
        UPDATE playlist_songs SET position = (
          SELECT COUNT(*) FROM playlist_songs p2
          WHERE p2.playlist_id = playlist_songs.playlist_id
            AND (p2.added_at < playlist_songs.added_at OR (p2.added_at = playlist_songs.added_at AND p2.rowid < playlist_songs.rowid))
        ) WHERE position IS NULL;
        CREATE INDEX IF NOT EXISTS idx_playlist_songs_order ON playlist_songs(playlist_id, position);
      `);
    },
  },
  {
    name: 'chat read markers (unread counts survive reloads)',
    up(db) {
      db.exec(`
        CREATE TABLE IF NOT EXISTS chat_reads (
          user_id TEXT NOT NULL,
          friend_id TEXT NOT NULL,
          last_read_at TEXT NOT NULL,
          PRIMARY KEY (user_id, friend_id)
        );
      `);
      // everything that already exists counts as read
      db.exec(`
        INSERT OR IGNORE INTO chat_reads (user_id, friend_id, last_read_at)
        SELECT receiver_id, sender_id, MAX(created_at) FROM messages GROUP BY receiver_id, sender_id;
      `);
    },
  },
  {
    name: 'video collections, link downloads, where media came from',
    up(db) {
      db.exec(`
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
      `);
      // source_id ("Youtube:abc123") lets a second paste of the same link find the copy you already have
      addColumn(db, 'media_meta', 'source_url', 'TEXT');
      addColumn(db, 'media_meta', 'source_id', 'TEXT');
      db.exec('CREATE INDEX IF NOT EXISTS idx_media_meta_source ON media_meta(owner_id, source_id)');
    },
  },
  {
    name: 'opt-in XXX section',
    up(db) {
      // off by default: the section, its folder and its search hits stay hidden until the user turns it on
      addColumn(db, 'users', 'show_xxx', 'INTEGER DEFAULT 0');
    },
  },
  {
    name: 'server settings and activity log',
    up(db) {
      // settings: server-wide options set from Admin (JSON values), e.g. the backup schedule.
      // activity: who did what and from where. username is copied so rows stay readable.
      db.exec(`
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
      `);
    },
  },
  {
    name: 'remove chat, friends and calls',
    up(db) {
      const has = (t) => !!db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?").get(t);
      // chat attachments still on disk counted towards the sender's quota
      if (has('messages')) {
        db.exec(`UPDATE users SET used_bytes = MAX(0, used_bytes - COALESCE((SELECT SUM(m.file_size) FROM messages m
          WHERE m.sender_id = users.id AND m.type = 'file' AND m.file_path IS NOT NULL), 0))`);
      }
      db.exec(`
        DROP TRIGGER IF EXISTS keep_1000_messages;
        DROP TABLE IF EXISTS chat_reads;
        DROP TABLE IF EXISTS messages;
        DROP TABLE IF EXISTS friends;
      `);
    },
  },
  {
    name: 'faster download queue lookups',
    up(db) {
      // the queue looks jobs up by status every few seconds while anything is running
      db.exec('CREATE INDEX IF NOT EXISTS idx_downloads_status ON downloads(status)');
    },
  },
  {
    name: 'video codec (format badge, convert to AV1)',
    up(db) {
      // ffprobe's codec_name of the first video stream ("av1", "h264", …); '' when it couldn't be read
      addColumn(db, 'media_meta', 'video_codec', 'TEXT');
    },
  },
  {
    name: 'one account for every app: per-user app access and quotas',
    up(db) {
      // No row means the app's defaults (Admin console → Defaults). quota_bytes NULL: the default quota.
      db.exec(`
        CREATE TABLE IF NOT EXISTS user_apps (
          user_id TEXT NOT NULL,
          app TEXT NOT NULL,
          enabled INTEGER NOT NULL DEFAULT 1,
          quota_bytes INTEGER,
          PRIMARY KEY (user_id, app)
        );
      `);
    },
  },
  {
    name: 'AI connectors: access tokens and OAuth sign-ins for AI apps',
    up(db) {
      // connector_tokens: what an AI app (Claude, …) may do in each app of an account. Only SHA-256
      // hashes of the tokens are kept. scopes is JSON { box: 'read' | 'write', documents: …, … };
      // kind 'token' is made by hand in /connect, 'oauth' by an app that signed in through /oauth.
      // oauth_clients: apps that registered themselves (RFC 7591); oauth_codes: one-time codes (PKCE).
      db.exec(`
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
      `);
    },
  },
  {
    name: 'change log: what an AI connector did',
    up(db) {
      // via: who made a change for the account ("AI connector “Claude”"); empty for the account's own pages
      addColumn(db, 'activity', 'via', 'TEXT');
    },
  },
  {
    name: 'every account can use every app',
    up(db) {
      // per-account app access and per-app limits are gone: the account's storage is the only limit
      db.exec("DROP TABLE IF EXISTS user_apps; DELETE FROM settings WHERE key = 'apps.defaults';");
    },
  },
];

const LATEST = MIGRATIONS.length;

/**
 * Bring the database up to date. Existing databases are snapshotted to
 * data/backups before the first pending step, so an upgrade can always be undone.
 */
function migrate(db, { backupsDir, version, log = console.log } = {}) {
  // an existing database is snapshotted first, so an upgrade can always be undone
  const snapshot = (current) => {
    const hasData = !!db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'users'").get();
    if (!hasData || !backupsDir) return null;
    fs.mkdirSync(backupsDir, { recursive: true });
    const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
    const file = path.join(backupsDir, `akulavbox-schema${current}-before-v${version || 'next'}-${stamp}.db`);
    db.exec(`VACUUM INTO '${file.replace(/'/g, "''")}'`);
    log(`[db] Backed up the database to ${file}`);
    return file;
  };
  try {
    const r = runSteps(db, MIGRATIONS, {
      before: snapshot,
      describe: (n, step) => `Database migration ${n} (${step.name})`,
      onStep: (n, step) => log(`[db] Migration ${n}/${LATEST}: ${step.name}`),
    });
    return { from: r.from, to: r.to, backup: r.extra || null };
  } catch (e) {
    throw new Error(`${e.message}${e.extra ? `\nYour data is safe in ${e.extra}` : ''}`);
  }
}

module.exports = { migrate, LATEST };
