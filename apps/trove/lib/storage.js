const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const db = require('../../../src/core/db');
const config = require('../../../src/core/config');
const thumbs = require('./thumbs');
const { usage } = require('../db');

/** Bytes Trove stores for an account (the counter in trove.db's usage table) */
const usedBy = (userId) => usage.get(db, userId);
/** Change that counter by delta bytes (never below 0) */
const addUsage = (userId, delta) => usage.add(db, userId, delta);
const stream = require('stream');
const { pipeline } = require('stream/promises');

// ---------------------------------------------------------------------------
// On-disk layout and encryption (unchanged since 1.0, so old files keep working):
//   data/users/<owner>/<fileId>.enc     AES-256-CTR, IV in files.iv_hex
//   data/users/<owner>/<fileId>.plain   while the file has a public link
// ---------------------------------------------------------------------------

const MASTER_KEY = Buffer.from(process.env.MASTER_KEY || '', 'utf-8');

/**
 * One path segment from the database. Ids are UUIDs, but a restored backup's database
 * is not to be trusted with paths: "../x" or "a/b" must never reach outside data/users.
 */
const segment = (s) => {
  const v = String(s ?? '');
  return v && v !== '.' && v !== '..' && !/[\\/\u0000]/.test(v) ? v : '_invalid_';
};
const userDirOf = (userId) => path.join(config.usersDir, segment(userId));
const diskPathOf = (file) => path.join(userDirOf(file.owner_id), `${segment(file.id)}.${file.is_encrypted ? 'enc' : 'plain'}`);

/**
 * AES-256-CTR positioned at any byte offset: the counter jumps to the offset's
 * block and the keystream is advanced past the bytes before it. Lets chunked
 * uploads encrypt each chunk in place and lets range requests decrypt from anywhere.
 */
function ctrAt(ivHex, offset = 0) {
  const block = BigInt(Math.floor(offset / 16));
  const counter = ((BigInt('0x' + ivHex) + block) % (1n << 128n)).toString(16).padStart(32, '0');
  const c = crypto.createCipheriv('aes-256-ctr', MASTER_KEY, Buffer.from(counter, 'hex'));
  const skip = offset % 16;
  if (skip) c.update(Buffer.alloc(skip));
  return c;
}

/** Readable stream of the plain bytes start..end (inclusive) of a stored file */
function readRange(file, start, end) {
  const filePath = diskPathOf(file);
  const raw = fs.createReadStream(filePath, { start, end });
  if (!file.is_encrypted) return raw;
  // stream.pipeline, not .pipe(): when the reader stops early (a browser closing a video, which
  // aborts its Range request) the decipher is destroyed, and only pipeline closes the file under it.
  // With .pipe() every opened video left a file handle and its buffers open for good.
  return stream.pipeline(raw, ctrAt(file.iv_hex, start), () => {});
}

/** Readable stream of a whole stored file (decrypted) */
function readAll(file) {
  const p = diskPathOf(file);
  const size = fs.existsSync(p) ? fs.statSync(p).size : 0;
  if (!size) return null;
  return readRange(file, 0, size - 1);
}

// Disk space: src/core/disk.js (shared by every app)
const { diskSpace, hasRoomFor, dirSize } = require('../../../src/core/disk');

// ---------------------------------------------------------------------------
// Permanent deletion (the trash calls this when it is emptied)
// ---------------------------------------------------------------------------
// Foreign keys aren't enforced, so every reference is cleaned up by hand. Prepared once:
// emptying a big trash runs these for thousands of files. Plain `?` placeholders only:
// Node 22's node:sqlite can't bind numbered ones (?1) at all (npm run lint checks this).
const PURGE = [
  'DELETE FROM files WHERE id = ?',
  'DELETE FROM album_images WHERE file_id = ?',
  'DELETE FROM playlist_songs WHERE file_id = ?',
  'DELETE FROM song_covers WHERE file_id = ? OR cover_file_id = ?',
  'UPDATE albums SET cover_file_id = NULL WHERE cover_file_id = ?',
  'UPDATE collections SET cover_file_id = NULL WHERE cover_file_id = ?',
  'UPDATE playlists SET cover_file_id = NULL WHERE cover_file_id = ?',
  'DELETE FROM media_collection_items WHERE file_id = ?',
  'UPDATE media_collections SET cover_file_id = NULL WHERE cover_file_id = ?',
  'DELETE FROM media_meta WHERE file_id = ?',
  'UPDATE media_meta SET thumb_file_id = NULL WHERE thumb_file_id = ?',
].map(sql => ({ st: db.prepare(sql), n: sql.split('?').length - 1 }));

function purgeFile(file) {
  // one transaction: a crash halfway must not leave references to a deleted row or a wrong quota
  db.tx(() => {
    for (const { st, n } of PURGE) st.run(...Array(n).fill(file.id));
    addUsage(file.owner_id, -file.size_bytes);
  });
  // the data goes once the row is gone (a leftover file is an orphan the storage check removes)
  try { fs.unlinkSync(diskPathOf(file)); } catch (e) { /* already gone */ }
  thumbs.purge(file.owner_id, file.id);
}

/**
 * Encrypt a file that is already on this server (e.g. a finished link download)
 * into someone's storage. Checks quota and free disk first. Returns the new file row.
 */
async function storeFile({ ownerId, folderId, srcPath, filename, mime }) {
  const size = fs.statSync(srcPath).size;
  // the account's one storage space, shared with its other apps
  if (!require('../../../src/core/apps').hasRoom(ownerId, 'box', size)) throw Object.assign(new Error('Storage quota exceeded'), { code: 'QUOTA' });
  if (!hasRoomFor(size)) throw Object.assign(new Error('The server’s disk is full'), { code: 'DISK' });
  const id = crypto.randomUUID();
  const iv = crypto.randomBytes(16).toString('hex');
  fs.mkdirSync(userDirOf(ownerId), { recursive: true });
  const dest = path.join(userDirOf(ownerId), `${id}.enc`);
  await pipeline(fs.createReadStream(srcPath), ctrAt(iv, 0), fs.createWriteStream(dest));
  db.tx(() => {
    db.prepare(`INSERT INTO files (id, owner_id, folder_id, filename, size_bytes, mime_type, is_encrypted, iv_hex, created_at)
      VALUES (?, ?, ?, ?, ?, ?, 1, ?, datetime('now'))`).run(id, ownerId, folderId, filename, size, mime, iv);
    addUsage(ownerId, size);
  });
  return db.prepare('SELECT * FROM files WHERE id = ?').get(id);
}

/**
 * Swap a stored file's contents for a file on this server, keeping its id (and so
 * its albums, collections, details and share link). A fresh IV is used: a CTR IV
 * is never reused with new content. Shared files stay plain. Readers see the old
 * or the new file, never half of one. Returns the updated row.
 */
async function replaceFile(file, srcPath, { filename, mime } = {}) {
  const size = fs.statSync(srcPath).size;
  const delta = size - file.size_bytes;
  if (delta > 0 && !require('../../../src/core/apps').hasRoom(file.owner_id, 'box', delta)) throw Object.assign(new Error('Storage quota exceeded'), { code: 'QUOTA' });
  if (!hasRoomFor(size)) throw Object.assign(new Error('The server’s disk is full'), { code: 'DISK' });
  const dest = diskPathOf(file);
  const tmp = `${dest}.${crypto.randomBytes(6).toString('hex')}.tmp`;
  const iv = file.is_encrypted ? crypto.randomBytes(16).toString('hex') : file.iv_hex;
  try {
    if (file.is_encrypted) await pipeline(fs.createReadStream(srcPath), ctrAt(iv, 0), fs.createWriteStream(tmp));
    else await pipeline(fs.createReadStream(srcPath), fs.createWriteStream(tmp));
    fs.renameSync(tmp, dest);
  } catch (e) {
    try { fs.unlinkSync(tmp); } catch (err) { /* never written */ }
    throw e;
  }
  db.tx(() => {
    db.prepare('UPDATE files SET size_bytes = ?, iv_hex = ?, filename = COALESCE(?, filename), mime_type = COALESCE(?, mime_type) WHERE id = ?')
      .run(size, iv, filename || null, mime || null, file.id);
    addUsage(file.owner_id, delta);
  });
  thumbs.purge(file.owner_id, file.id);
  return db.prepare('SELECT * FROM files WHERE id = ?').get(file.id);
}

// ---------------------------------------------------------------------------
// Zip downloads
// ---------------------------------------------------------------------------
const STORED_EXT = /\.(jpe?g|png|gif|webp|avif|heic|heif|mp4|m4v|mov|webm|mkv|avi|mp3|m4a|aac|ogg|opus|flac|zip|7z|rar|gz|xz|bz2|epub|docx|xlsx|pptx|pdf)$/i;

/** Append files to an archive, de-duplicating names ("a.jpg", "a (2).jpg") */
function appendToZip(archive, entries) {
  const used = new Set();
  for (let { file, name } of entries) {
    const stream = readAll(file);
    // a folder called ".." must not become a path that climbs out of wherever the zip is unpacked
    name = name.split('/').map(s => (s === '.' || s === '..' ? '_' : s)).join('/');
    let n = name, i = 2;
    while (used.has(n.toLowerCase())) {
      const dot = name.lastIndexOf('.'), slash = name.lastIndexOf('/');
      n = dot > slash + 1 ? `${name.slice(0, dot)} (${i})${name.slice(dot)}` : `${name} (${i})`;
      i++;
    }
    used.add(n.toLowerCase());
    // already-compressed media is stored as-is: same size, far less CPU
    const opts = { name: n, store: STORED_EXT.test(n) };
    if (stream) archive.append(stream, opts);
    else if (fs.existsSync(diskPathOf(file))) archive.append(Buffer.alloc(0), opts);
  }
}

module.exports = { usedBy, addUsage, MASTER_KEY, segment, userDirOf, diskPathOf, ctrAt, readRange, readAll, diskSpace, hasRoomFor, dirSize, purgeFile, appendToZip, storeFile, replaceFile };
