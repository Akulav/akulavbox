#!/usr/bin/env node
// Resource benchmark. Boots a throwaway server (like `npm run check`: temporary storage, random
// port, test keys; data/ is never touched), loads every app's page and assets the way a browser
// with an empty cache does, plus the API calls each page makes, and reports what the server
// process spent: start time, CPU time and memory (from Admin → System, which reads them from the OS).
// It runs twice on the same data folder: "cold" (a new data folder: migrations) and "warm" (a restart,
// which is what a running server mostly sees).
//
//   node scripts/bench.js                         one cold and one warm run, printed
//   node scripts/bench.js --rounds 40             more page loads per run (default 25)
//   node scripts/bench.js --json out.json         also write the numbers
//   node scripts/bench.js --server <binary>       measure another build (to compare versions)
//
// Build the server first: `cargo build --release` in server/.

const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');

const arg = (name, def) => { const i = process.argv.indexOf(name); return i === -1 ? def : process.argv[i + 1]; };
if (arg('--server', null)) process.env.AKB_SERVER = path.resolve(arg('--server'));
const { startServer } = require('./test/server');

const ROUNDS = Number(arg('--rounds', 25));
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'akulavbox-bench-'));
const port = 5100 + Math.floor(Math.random() * 800);
const base = `http://127.0.0.1:${port}`;
const env = {
  ...process.env,
  STORAGE_DIR: tmp, PORT: String(port), HOST: '127.0.0.1', LOG_LEVEL: 'error',
  MASTER_KEY: crypto.randomBytes(16).toString('hex'), JWT_SECRET: crypto.randomBytes(32).toString('hex'),
  DISK_RESERVE_MB: '0', AUTO_INSTALL_TOOLS: '0', CREATOR_LOOKUP_SECONDS: '0',
  YTDLP_PATH: path.join(__dirname, 'test', 'fake-yt-dlp.js'), FFMPEG_PATH: path.join(__dirname, 'test', 'fake-ffmpeg.js'),
};

const PAGES = ['/', '/box/', '/tasks/', '/admin', '/connect'];
const APIS = [
  ['/api/apps', 'bearer'], ['/api/user/profile', 'bearer'], ['/api/directory', 'bearer'], ['/api/library/photos', 'bearer'],
  ['/api/session/me', 'cookie'], ['/tasks/api/bootstrap', 'cookie'],
];

const assetsOf = (html) => {
  const out = new Set();
  for (const m of html.matchAll(/(?:src|href)="(\/[^"]+\.(?:js|css|mjs))"/g)) out.add(m[1]);
  for (const m of html.matchAll(/"(\/[^"]+~[\w-]+\/[^"]+\.js)"/g)) out.add(m[1]);
  return [...out];
};
const mb = (n) => +(n / 1048576).toFixed(1);

/** One server's life: start, sign in, the workload, a few idle seconds, a clean exit */
async function run() {
  const t0 = process.hrtime.bigint();
  const server = startServer(env);
  let log = '';
  server.stdout.on('data', (d) => { log += d; });
  server.stderr.on('data', (d) => { log += d; });
  const kill = () => { try { server.kill(); } catch (e) { /* gone */ } };
  process.on('exit', kill);

  let up = false;
  for (let i = 0; i < 400 && !up; i++) {
    try { up = (await fetch(`${base}/api/health`)).ok; } catch (e) { await new Promise((r) => setTimeout(r, 25)); }
  }
  if (!up) { console.error(log); throw new Error('The server did not start.'); }
  const bootMs = Number(process.hrtime.bigint() - t0) / 1e6;

  const login = await fetch(`${base}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: 'admin' }) });
  const { token } = await login.json();
  const cookie = (login.headers.getSetCookie() || []).map((c) => c.split(';')[0]).find((c) => c.startsWith('akb_session='));
  // what the process has spent, as the OS counts it
  const stats = async () => {
    const s = await (await fetch(`${base}/api/admin/system`, { headers: { Authorization: `Bearer ${token}` } })).json();
    return { rss: s.memory_rss, cpuMs: s.cpu_ms };
  };
  const boot = await stats();
  const H = { 'Accept-Encoding': 'gzip, br' };

  let requests = 0, bytes = 0;
  const get = async (p, headers) => { const r = await fetch(base + p, { headers: { ...H, ...headers } }); const b = await r.arrayBuffer(); requests++; bytes += b.byteLength; return { r, b }; };
  const tw = process.hrtime.bigint();
  for (let round = 0; round < ROUNDS; round++) {
    for (const p of PAGES) {
      const { b } = await get(p, { Cookie: cookie });
      // a browser fetches a page's assets in parallel
      await Promise.all(assetsOf(Buffer.from(b).toString()).map((a) => get(a)));
    }
    for (const [p, how] of APIS) await get(p, how === 'bearer' ? { Authorization: `Bearer ${token}` } : { Cookie: cookie });
  }
  const workMs = Number(process.hrtime.bigint() - tw) / 1e6;
  const afterWork = await stats();
  // idle for a moment: timers, background jobs, memory given back
  await new Promise((r) => setTimeout(r, 3000));
  const end = await stats();
  kill();
  await new Promise((r) => { server.once('exit', r); setTimeout(r, 3000); });
  process.off('exit', kill);

  return {
    boot: { ms: Math.round(bootMs), cpuMs: boot.cpuMs, rssMB: mb(boot.rss) },
    workload: { rounds: ROUNDS, requests, MB: mb(bytes), ms: Math.round(workMs), cpuMs: afterWork.cpuMs - boot.cpuMs, rssMB: mb(afterWork.rss) },
    idle: { rssMB: mb(end.rss), cpuMs: end.cpuMs },
  };
}

async function main() {
  const result = { cold: await run(), warm: await run() };
  console.log(JSON.stringify(result, null, 2));
  const out = arg('--json', null);
  if (out) fs.writeFileSync(out, JSON.stringify(result, null, 2));
  try { fs.rmSync(tmp, { recursive: true, force: true }); } catch (e) { /* Windows may hold it a moment */ }
}

main().catch((e) => { console.error(e); process.exit(1); });
