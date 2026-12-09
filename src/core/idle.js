// Memory a quiet server gives back. After IDLE_MS with no request in flight, 'server.idle' goes out on
// the bus and whoever keeps something only for speed lets go of it: SQLite's page caches
// (PRAGMA shrink_memory), e-Management's open databases (reopened on the next request). The timer is
// armed by requests ending, never by a clock: a server nobody uses wakes up for nothing.
const bus = require('./bus');

const IDLE_MS = Math.max(10e3, Number(process.env.IDLE_RELEASE_SECONDS || 120) * 1000);
let inFlight = 0;
let last = Date.now();
let timer = null;
let released = true;

function arm(ms = IDLE_MS) {
  if (timer || released) return;
  timer = setTimeout(check, ms);
  timer.unref();
}

function check() {
  timer = null;
  if (inFlight > 0) return; // the request still open re-arms when it closes
  const wait = last + IDLE_MS - Date.now();
  if (wait > 500) return arm(wait);
  released = true;
  bus.emit('server.idle');
}

/** Counts requests in flight: register before the apps, so every route is seen */
function hook(fastify) {
  fastify.addHook('onRequest', (request, reply, done) => {
    inFlight++;
    released = false;
    // 'close' comes once for every response: finished, failed or cut off by the browser
    reply.raw.once('close', () => { inFlight--; last = Date.now(); arm(); });
    done();
  });
}

module.exports = { hook, IDLE_MS };
