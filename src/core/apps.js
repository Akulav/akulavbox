const db = require('./db');
const bus = require('./bus');

// ---------------------------------------------------------------------------
// The apps of an AkulavBox account. Every account can use every app; what limits
// it is its storage.
//
// Storage is ONE space per account, shared by every app that keeps files, like a
// Google account's: users.quota_bytes is the limit, and what Trove and e-Management
// hold all counts towards it (space(), room()).
//
// Each app registers hooks once it is loaded (apps/index.js):
//   usage(userId)      bytes stored for that account (null when it stores no files)
//   summary(userId)    a short line for the landing page and the Admin console
//   deleteUser(userId) remove everything of that account (called by delete-user)
//   totals()           { bytes, items } for the whole app
//   close()            on shutdown
// and, for the AI connector, connector: { tools: [...] } (src/core/connector/).
// ---------------------------------------------------------------------------

const { APPS } = require('./app-list');
const byId = new Map(APPS.map((a) => [a.id, a]));
const hooks = new Map(); // id -> { usage, summary, deleteUser, totals, close }
const failures = new Map(); // id -> message, for apps that couldn't start

const userRow = db.prepare('SELECT id, username, role, token_version FROM users WHERE id = ?');
/** An account by id (for apps that hold their own tokens) */
const boxUser = (id) => userRow.get(id) || null;

// the account's storage size; what Trove stores is its counter in trove.db (apps/trove/db.js)
const boxRow = db.prepare('SELECT u.quota_bytes, COALESCE(g.bytes, 0) AS used_bytes FROM users u LEFT JOIN trove.usage g ON g.user_id = u.id WHERE u.id = ?');

/** May this account use this app? Every account may use every app; the id must be a real one. */
const canUse = (userId, appId) => byId.has(appId) && !!userId && !!userRow.get(userId);

/** Delete-user: every app removes that account's data. Never throws (the account is already gone). */
function deleteUser(userId) {
  for (const a of APPS) usageCache.delete(`${userId}:${a.id}`);
  for (const [id, h] of hooks) {
    try { h.deleteUser?.(userId); } catch (e) { console.error(`[apps] ${id}: couldn’t remove the data of ${userId}: ${e.message}`); }
  }
  bus.emit('account.deleted', { userId });
}

// What the other apps hold changes rarely, but Trove asks on every upload chunk: their answers are
// kept for a minute. An app calls changed() after it stores or removes files, so its own checks
// (and the next look at the space) see the new number at once.
const USAGE_TTL = 60_000;
const usageCache = new Map(); // `${userId}:${appId}` -> { bytes, at }

function usage(userId, appId, { fresh = false } = {}) {
  if (appId === 'box') return boxRow.get(userId)?.used_bytes ?? 0;
  const key = `${userId}:${appId}`;
  const hit = usageCache.get(key);
  if (!fresh && hit && Date.now() - hit.at < USAGE_TTL) return hit.bytes;
  let bytes = null;
  try { bytes = hooks.get(appId)?.usage?.(userId) ?? null; } catch (e) { bytes = hit?.bytes ?? null; }
  if (usageCache.size > 5000) usageCache.clear();
  usageCache.set(key, { bytes, at: Date.now() });
  return bytes;
}

/**
 * An app stored or removed files of this account (or of every account when userId is null). Apps announce
 * it on the bus (storage.changed); this is what listens.
 */
function changed(userId, appId) {
  if (userId != null) { usageCache.delete(`${userId}:${appId}`); return; }
  for (const k of usageCache.keys()) if (!appId || k.endsWith(`:${appId}`)) usageCache.delete(k);
}

/**
 * The account's storage space, shared by every app:
 * { quota_bytes, used_bytes, free_bytes, by_app: { box, documents } }.
 * `fresh`: an app id whose usage is read now rather than from the cache (the one asking).
 */
function space(userId, { fresh } = {}) {
  const u = boxRow.get(userId);
  if (!u) return null;
  const by_app = {};
  let used = 0;
  for (const a of APPS) {
    if (!a.quota) continue;
    const b = a.core || hooks.has(a.id) ? usage(userId, a.id, { fresh: fresh === a.id }) || 0 : 0;
    by_app[a.id] = b;
    used += b;
  }
  return { quota_bytes: u.quota_bytes, used_bytes: used, free_bytes: Math.max(0, u.quota_bytes - used), by_app };
}

/** A space() for the pages: the totals, and each app's part with its name and colour */
const describeSpace = (s) => s && {
  quota_bytes: s.quota_bytes, used_bytes: s.used_bytes, free_bytes: s.free_bytes,
  apps: APPS.filter((a) => a.id in s.by_app).map((a) => ({ id: a.id, name: a.name, color: a.color, path: a.path, bytes: s.by_app[a.id] })),
};

/** Bytes this app may still store for the account: the free space of its one storage space */
function room(userId, appId) {
  const s = space(userId, { fresh: appId });
  return s ? Math.max(0, s.quota_bytes - s.used_bytes) : 0;
}

/** Will `extra` more bytes fit in this account's space? */
const hasRoom = (userId, appId, extra = 0) => room(userId, appId) >= extra;

function summary(userId, appId) {
  try { return hooks.get(appId)?.summary?.(userId) ?? null; } catch (e) { return null; }
}

/** What the landing page shows: every app, and what the account keeps in each */
const forUser = (user) => APPS.map((a) => ({
  id: a.id, name: a.name, path: a.path, tagline: a.tagline, short: a.short, color: a.color,
  enabled: true, available: a.core || running(a.id), problem: failures.get(a.id) || null,
  stores_files: !!a.quota, used_bytes: a.quota ? usage(user.id, a.id) : null,
  summary: summary(user.id, a.id),
}));

const register = (id, h) => { hooks.set(id, h); failures.delete(id); };
/** An app that couldn't start. Its data hooks (if it has them) still serve usage and delete-user. */
const failed = (id, message, dataHooks) => { failures.set(id, message); if (dataHooks) hooks.set(id, dataHooks); };
const running = (id) => !failures.has(id) && hooks.has(id);
const status = (id) => (byId.get(id)?.core || running(id) ? 'running' : failures.has(id) ? 'failed' : 'off');
function totals(id) { try { return hooks.get(id)?.totals?.() ?? null; } catch (e) { return null; } }
function close() { for (const h of hooks.values()) { try { h.close?.(); } catch (e) { /* shutting down */ } } }

/** The connector tools an app registered (hooks.connector.tools), for the AI connector */
const connectorOf = (id) => (running(id) || byId.get(id)?.core ? hooks.get(id)?.connector || null : null);

module.exports = { APPS, byId, boxUser, canUse, deleteUser, usage, changed, space, describeSpace, room, summary, hasRoom, forUser, register, failed, failures, status, totals, close, connectorOf };

// the apps announce storage changes on the bus (src/core/bus.js)
bus.on('storage.changed', ({ userId, app }) => changed(userId ?? null, app));
