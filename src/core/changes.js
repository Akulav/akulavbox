const crypto = require('crypto');
const activity = require('./activity');
const session = require('./session');
const { APPS } = require('./app-list');

// ---------------------------------------------------------------------------
// The change log: every successful change in every app (anything that isn't a
// GET), recorded in the activity log as `change.<app>`, with who made it and
// whether it came from the page or from an AI connector. It hooks the server's
// responses, so a new route is covered without remembering to log it.
//
// AI connector tools call the apps' routes in the process (connector/tools.js).
// Each of those requests carries a one-time id that only the server knows, so
// "via connector" can't be claimed by a request from outside.
// ---------------------------------------------------------------------------

const VIA = new Map(); // one-time id → label, for requests the connector makes
const VIA_HEADER = 'x-akb-via';

/** A header value marking an in-process request as made by `label`; forgotten after a minute */
function viaToken(label) {
  const id = crypto.randomBytes(16).toString('hex');
  VIA.set(id, label);
  setTimeout(() => VIA.delete(id), 60e3).unref();
  return id;
}
const viaOf = (request) => VIA.get(String(request.headers[VIA_HEADER] || '')) || null;

// Which app a path belongs to. Trove's API is /api/…, minus the account's own routes (logged where they are).
const PREFIXES = APPS.filter((a) => !a.core).map((a) => [a.path, a.id]);
const ACCOUNT = /^\/api\/(login|logout|session|admin|user|connector|oauth|zip|files\/dims)(\/|$)/;
const SKIP = [/^\/budget\/rates\/refresh/]; // refreshes a cache, changes nothing of the account's
function appOf(url) {
  for (const [p, id] of PREFIXES) if (url.startsWith(p)) return id;
  if (url.startsWith('/api/') && !ACCOUNT.test(url)) return 'box';
  return null;
}

const ID = /^(\d+|[0-9a-f-]{16,}|[A-Za-z0-9_-]{20,})$/;
const COMMANDS = new Set(['trash', 'restore', 'delete', 'move', 'remove', 'upload', 'clear', 'trim', 'bulk', 'order', 'migrate', 'prune', 'refresh', 'from-videos', 'av1', 'tools', 'path', 'cover', 'favorite', 'notes', 'title', 'name', 'share', 'content']);
const VERB = { POST: 'Added', PUT: 'Changed', PATCH: 'Changed', DELETE: 'Deleted' };
const cap = (s, n) => (s.length > n ? `${s.slice(0, n - 1)}…` : s);
const nameIn = (b) => {
  if (!b || typeof b !== 'object' || Buffer.isBuffer(b)) return '';
  const v = [b.title, b.name, b.filename, b.username, b.label].find((x) => typeof x === 'string' && x.trim());
  return v ? cap(v.trim().replace(/\s+/g, ' '), 80) : '';
};

/** "Changed files #12 › name “a.txt”" from a request */
function describe(request, app) {
  const a = APPS.find((x) => x.id === app);
  const pathOnly = request.url.split('?')[0];
  const parts = pathOnly.slice(app === 'box' ? 1 : a.path.length).split('/').filter(Boolean).filter((s) => s !== 'api');
  let verb = VERB[request.method] || request.method;
  const last = parts[parts.length - 1];
  if (request.method === 'POST' && COMMANDS.has(last)) { verb = last[0].toUpperCase() + last.slice(1).replace(/-/g, ' '); parts.pop(); }
  const what = parts.map((s) => (ID.test(s) ? `#${s.slice(0, 12)}` : decodeURIComponent(s))).join(' › ');
  const name = nameIn(request.body);
  return { target: `${a.name}: ${verb} ${what}${name ? ` “${name}”` : ''}`.trim(), detail: `${request.method} ${cap(pathOnly, 300)}` };
}

/** Register the onResponse hook on the server */
function hook(fastify) {
  fastify.addHook('onResponse', async (request, reply) => {
    if (request.method === 'GET' || request.method === 'HEAD' || request.method === 'OPTIONS') return;
    if (reply.statusCode >= 400) return;
    const url = request.url;
    const app = appOf(url);
    if (!app || SKIP.some((r) => r.test(url))) return;
    try {
      const user = request.user || session.userOf(request)?.user;
      if (!user) return;
      const via = viaOf(request);
      const { target, detail } = describe(request, app);
      activity.log(via ? null : request, `change.${app}`, { user: { id: user.id, username: user.username }, target, detail, via });
    } catch (e) { /* never break a response over the log */ }
  });
}

module.exports = { hook, viaToken, VIA_HEADER, appOf, describe };
