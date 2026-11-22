'use strict';
// Wickwright (/wickwright): Akulav's deckbuilding roguelike. Maren, the last wickwright of Lowmere,
// descends through the Undercroft to relight the guttering Wick: card fights over a branching map,
// trinkets, tinctures, and a story told across descents.
//
// The whole game runs in the page (public/js/: the rules in engine/, the look in gfx/ and ui/, every
// picture and particle drawn in code). The server signs the player in and keeps two saves for the
// account (saves.js): the descent in progress and what carries across descents.
const path = require('node:path');
const apps = require('../../src/core/apps');
const assets = require('../../src/core/assets');
const session = require('../../src/core/session');
const bus = require('../../src/core/bus');
const saves = require('./saves');

const PUBLIC = path.join(__dirname, 'public');

// only this server's own scripts; the game draws with canvas and inline SVG (data: and blob: images)
const CSP = [
  "default-src 'self'", "script-src 'self'", "style-src 'self' 'unsafe-inline'", "img-src 'self' data: blob:",
  "font-src 'self'", "connect-src 'self'", "object-src 'none'", "base-uri 'self'", "form-action 'self'", "frame-ancestors 'self'",
].join('; ');

/** The meta save's numbers, read defensively (it is written by the page) */
function profile(userId) {
  const m = saves.read(userId, 'meta')?.data || null;
  const n = (v) => (Number.isFinite(v) && v >= 0 ? Math.floor(v) : 0);
  const run = saves.read(userId, 'run')?.data || null;
  return {
    played: !!m,
    descents: n(m?.runs),
    relit: n(m?.wins),
    deepest_act: n(m?.best?.act),
    deepest_floor: n(m?.best?.floor),
    chapter: n(m?.chapter),
    memories_found: Array.isArray(m?.memories) ? m.memories.length : 0,
    gloom_unlocked: n(m?.gloomUnlocked),
    foes_snuffed: n(m?.slain),
    run_in_progress: !!run,
    run: run ? { act: n(run.act), floor: n(run.floor), hp: n(run.hp), max_hp: n(run.maxHp), deck_size: Array.isArray(run.deck) ? run.deck.length : 0, gloom: n(run.gloom) } : null,
  };
}

const hooks = {
  usage: (userId) => saves.usage(userId),
  summary: (userId) => {
    const p = profile(userId);
    if (!p.played) return 'No descents yet';
    if (p.relit) return `Wick relit ${p.relit}× · ${p.descents} descent${p.descents === 1 ? '' : 's'}`;
    return `Deepest: act ${p.deepest_act || 1} · ${p.descents} descent${p.descents === 1 ? '' : 's'}`;
  },
  totals: () => saves.totals(),
  deleteUser: (userId) => saves.deleteUser(userId),
  connector: require('./connector'),
};

const fail = (status, message, extra) => Object.assign(new Error(message), { statusCode: status, extra });

module.exports = async function wickwright(app) {
  apps.register('wickwright', hooks);

  // the account, from the shared sign-in cookie
  app.addHook('onRequest', async (req, reply) => {
    req.user = null;
    req.noAccess = false;
    const s = session.userOf(req, reply);
    if (!s) return;
    if (apps.access(s.user.id, 'wickwright').enabled) req.user = { id: s.user.id, username: s.user.username };
    else req.noAccess = true;
  });
  app.addHook('onSend', async (req, reply) => {
    reply.header('Content-Security-Policy', CSP).header('X-Content-Type-Options', 'nosniff').header('Cross-Origin-Resource-Policy', 'same-origin');
  });

  // ---------- the page ----------
  app.get('/', async (req, reply) => {
    if (req.noAccess) {
      return reply.code(403).type('text/html; charset=utf-8').header('Cache-Control', 'no-store')
        .send('<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Wickwright</title><body style="font-family:system-ui,sans-serif;background:#0b0a10;color:#ece4dc;display:grid;place-items:center;min-height:100vh;margin:0;padding:16px"><div style="max-width:480px"><h1 style="font-size:22px">Wickwright isn’t turned on for your account</h1><p style="color:#a59a94">Ask the admin of this server to turn it on.</p><p><a style="color:#f06283" href="/">Back to all apps</a></p></div>');
    }
    if (!req.user) return reply.redirect(session.loginUrl('/wickwright/'));
    return assets.sendPage(req, reply, path.join(PUBLIC, 'index.html'));
  });

  // icons and the install manifest (scripts and styles are versioned through src/core/assets.js)
  app.register(require('@fastify/static'), {
    root: PUBLIC, prefix: '/', decorateReply: false, index: false, maxAge: 0,
    allowedPath: (p) => !p.endsWith('.html') && !p.endsWith('package.json'),
  });

  // ---------- the saves ----------
  app.register(async (api) => {
    api.addHook('onRequest', async (req, reply) => {
      if (req.noAccess) return reply.code(403).send({ error: 'Wickwright isn’t turned on for your account.' });
      if (!req.user) return reply.code(401).send({ error: 'Not signed in' });
      reply.header('Cache-Control', 'no-store');
      if (['GET', 'HEAD'].includes(req.method)) return;
      // cross-site pages can't set this header, and can't send it cross-origin without CORS
      if (req.headers['x-requested-with'] !== 'wickwright' || !session.sameOrigin(req)) return reply.code(403).send({ error: 'Missing CSRF header' });
    });
    api.setErrorHandler((err, req, reply) => {
      const status = err.statusCode || err.status || 500;
      if (status >= 500) req.log.error(err);
      reply.code(status).send({ error: status >= 500 ? 'Something went wrong on our side' : err.message, ...(err.extra || {}) });
    });
    api.setNotFoundHandler((req, reply) => reply.code(404).send({ error: 'Not found' }));

    // both saves, for the page to start from
    api.get('/state', async (req) => {
      const run = saves.read(req.user.id, 'run');
      const meta = saves.read(req.user.id, 'meta');
      return { run: run?.data ?? null, run_rev: run?.rev ?? 0, meta: meta?.data ?? null, meta_rev: meta?.rev ?? 0 };
    });

    // { rev: the rev this copy was based on (0 for none), data: { … } }
    api.put('/save/:key', { bodyLimit: saves.MAX_BYTES + 4096 }, async (req) => {
      const { key } = req.params;
      if (!saves.validKey(key)) throw fail(400, 'That isn’t a save name.');
      const body = req.body;
      if (!body || typeof body !== 'object' || !Number.isInteger(body.rev) || body.rev < 0) throw fail(400, 'A save names the version it continues.');
      if (!body.data || typeof body.data !== 'object' || Array.isArray(body.data)) throw fail(400, 'A save is a JSON object.');
      const bytes = Buffer.byteLength(JSON.stringify(body.data));
      if (bytes > saves.MAX_BYTES) throw fail(413, 'That save is too large.');
      const cur = saves.read(req.user.id, key);
      const curRev = cur?.rev ?? 0;
      if (body.rev !== curRev) throw fail(409, 'This game moved on in another tab or device.', { rev: curRev });
      const before = saves.sizeOf(req.user.id, key);
      if (bytes - before > apps.room(req.user.id, 'wickwright')) throw fail(413, 'Your storage is full: the game can’t be saved. Free some space in your apps.');
      saves.write(req.user.id, key, curRev + 1, body.data);
      bus.emit('storage.changed', { userId: req.user.id, app: 'wickwright' });
      return { ok: true, rev: curRev + 1 };
    });

    // the descent ended (or was abandoned): ?rev= the copy it ends, as for a write
    api.delete('/save/run', async (req) => {
      const rev = Number(req.query.rev);
      const cur = saves.read(req.user.id, 'run');
      if (cur && Number.isInteger(rev) && rev !== cur.rev) throw fail(409, 'This game moved on in another tab or device.', { rev: cur.rev });
      saves.remove(req.user.id, 'run');
      bus.emit('storage.changed', { userId: req.user.id, app: 'wickwright' });
      return { ok: true };
    });

    // the progress in plain words (the AI connector, the launcher)
    api.get('/profile', async (req) => profile(req.user.id));
  }, { prefix: '/api' });
};

module.exports.profile = profile;
