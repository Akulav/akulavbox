const db = require('../core/db');
const config = require('../core/config');
const store = require('../core/disk');
const apps = require('../core/apps');
const { verifyAdmin } = require('../core/auth');

// The Admin console (/admin): every account with its storage (one space shared by
// every app) and what it keeps in each app. Creating, deleting, passwords, roles and
// the storage size use the /api/admin/users routes (admin.js).

module.exports = async function (fastify) {
  fastify.get('/api/admin/console', { preHandler: verifyAdmin }, async () => {
    const users = db.prepare(`
      SELECT u.id, u.username, u.role, u.quota_bytes, COALESCE((SELECT bytes FROM trove.usage g WHERE g.user_id = u.id), 0) AS used_bytes, u.profile_image, u.created_at, u.last_login_at,
        (SELECT COUNT(*) FROM files f WHERE f.owner_id = u.id AND f.trashed_at IS NULL) AS file_count
      FROM users u ORDER BY u.role = 'admin' DESC, u.username COLLATE NOCASE
    `).all();
    const others = apps.APPS.filter((a) => !a.core);
    for (const u of users) {
      // the account's one storage space; u.used_bytes stays Trove's part
      u.space = apps.space(u.id);
      u.apps = {};
      for (const a of others) u.apps[a.id] = { used_bytes: apps.usage(u.id, a.id), summary: apps.summary(u.id, a.id) };
    }
    return {
      apps: apps.APPS.map((a) => ({
        id: a.id, name: a.name, path: a.path, color: a.color, tagline: a.tagline, core: !!a.core, quota: !!a.quota,
        status: apps.status(a.id), problem: apps.failures.get(a.id) || null,
        totals: a.core ? { bytes: users.reduce((s, u) => s + (u.used_bytes || 0), 0), items: users.reduce((s, u) => s + (u.file_count || 0), 0), label: 'files' } : apps.totals(a.id),
        folder: a.core ? config.boxDir : config.appDataDir(a.id),
      })),
      disk: store.diskSpace(),
      storage_dir: config.storageDir,
      version: config.version,
      users,
    };
  });
};
