#!/usr/bin/env node
// Fast static checks of the pages and scripts (CI runs them before the end-to-end test; run them
// yourself with `npm run lint`; the Rust server has `cargo clippy` and `cargo fmt --check`):
//   - every script and browser file parses (scripts/, apps/*/public, hub/)
//   - Trove's and Tick's index.html keep the import map above the module preloads,
//     and every module has a <link rel="modulepreload">
//   - every page with Tailwind styles has its built stylesheet (cargo run --bin build-css)
//   - server/Cargo.toml, package.json, package-lock.json and CHANGELOG.md agree on the version
//   - server/Cargo.toml names the server as cargo run's default (npm start)
// No dependencies and no network.

const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync } = require('child_process');

const root = path.join(__dirname, '..');
const rel = (p) => path.relative(root, p).split(path.sep).join('/');
const problems = [];

function walk(dir, out = [], skip = null) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (skip && skip.test(p)) continue;
    if (e.isDirectory()) walk(p, out, skip);
    else if (e.name.endsWith('.js')) out.push(p);
  }
  return out;
}

// 1. syntax. Frontend files are ES modules in a CommonJS package: check a .mjs copy so
//    every Node version parses them as modules.
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'akulavbox-lint-'));
const check = (file, asModule) => {
  let target = file;
  if (asModule) { target = path.join(tmp, rel(file).replace(/[\\/]/g, '__') + '.mjs'); fs.copyFileSync(file, target); }
  try { execFileSync(process.execPath, ['--check', target], { stdio: 'pipe' }); }
  catch (e) { problems.push(`${rel(file)} doesn't parse:\n${String(e.stderr || e.message).split('\n').slice(0, 6).join('\n')}`); }
};
const backend = walk(path.join(root, 'scripts'));
const trovePage = path.join(root, 'apps', 'trove', 'public');
const frontend = walk(trovePage);
// browser modules of the launcher, the Admin console and Tick (hub/lib/ and hub/vendor/ hold
// third-party builds, served as they are: not ours to check)
const pages = [...walk(path.join(root, 'hub'), [], /[\\/]hub[\\/](lib|vendor)([\\/]|$)/), ...walk(path.join(root, 'apps', 'tasks', 'public'))];
for (const f of backend) check(f, false);
for (const f of [...frontend, ...pages]) check(f, true);

fs.rmSync(tmp, { recursive: true, force: true });

// 2. Trove's and Tick's index.html: the import map must come first, and every module needs a
//    preload (`base` is the URL the folder is served at)
function checkPreloads(dir, base, modules, { importMap = true } = {}) {
  const name = `${rel(dir)}/index.html`;
  const html = fs.readFileSync(path.join(dir, 'index.html'), 'utf-8');
  const mapAt = html.indexOf('<script type="importmap">');
  const firstPreload = html.indexOf('rel="modulepreload"');
  if (mapAt === -1) { if (importMap) problems.push(`${name} has no import map.`); }
  else if (!importMap) problems.push(`${name} must not have an import map (its page allows no inline script).`);
  else if (firstPreload !== -1 && firstPreload < mapAt) problems.push(`${name}: the import map must stay above every <link rel="modulepreload">.`);
  const preloaded = new Set([...html.matchAll(/rel="modulepreload" href="([^"]+)"/g)].map((m) => m[1]).filter((h) => h.startsWith(base)).map((h) => h.slice(base.length)));
  for (const f of modules) {
    const r = path.relative(dir, f).split(path.sep).join('/');
    if (!preloaded.has(r)) problems.push(`${rel(f)} has no <link rel="modulepreload" href="${base}${r}"> in ${name}.`);
  }
  // /hub/… lives in hub/ (Vue in hub/vendor/)
  for (const r of preloaded) {
    const file = base === '/' && r.startsWith('hub/') ? path.join(root, r) : path.join(dir, r);
    if (!fs.existsSync(file)) problems.push(`${name} preloads ${base}${r}, which doesn't exist.`);
  }
}
checkPreloads(trovePage, '/', frontend);
const tasks = path.join(root, 'apps', 'tasks', 'public');
checkPreloads(tasks, '/tasks/', walk(tasks));

// 2b. the files the pages need that are built or vendored, not written by hand
for (const [file, how] of [
  ['hub/vendor/vue.js', 'Vue’s browser build (vue.esm-browser.prod.js, see hub/vendor/README.md)'],
  ['apps/trove/public/tailwind.css', 'cargo run --release --bin build-css (in server/)'],
  ['apps/tasks/public/tailwind.css', 'cargo run --release --bin build-css (in server/)'],
]) if (!fs.existsSync(path.join(root, file))) problems.push(`${file} is missing: ${how}.`);

// 3. one version everywhere
const pkg = require(path.join(root, 'package.json'));
const cargoToml = fs.readFileSync(path.join(root, 'server', 'Cargo.toml'), 'utf-8');
const crate = /^version\s*=\s*"([^"]+)"/m.exec(cargoToml)?.[1];
// `npm start` is `cargo run`, which refuses to guess between the server and build-css
if (!/^default-run\s*=\s*"akulavbox"/m.test(cargoToml)) problems.push('server/Cargo.toml needs default-run = "akulavbox", or `npm start` (cargo run) cannot start the server.');
if (crate !== pkg.version) problems.push(`server/Cargo.toml says ${crate}, package.json says ${pkg.version}.`);
const lock = JSON.parse(fs.readFileSync(path.join(root, 'package-lock.json'), 'utf-8'));
if (lock.version !== pkg.version || lock.packages?.['']?.version !== pkg.version) problems.push(`package-lock.json says ${lock.version}, package.json says ${pkg.version}. Run: npm install --package-lock-only --ignore-scripts`);
const changelog = fs.readFileSync(path.join(root, 'CHANGELOG.md'), 'utf-8');
const top = /^## \[(\d+\.\d+\.\d+)\] - \d{4}-\d{2}-\d{2}/m.exec(changelog)?.[1];
if (top !== pkg.version) problems.push(`The newest CHANGELOG.md entry is ${top || 'missing'}, but package.json is ${pkg.version}.`);

const files = backend.length + frontend.length + pages.length;
if (problems.length) {
  console.error(`✗ ${problems.length} problem${problems.length === 1 ? '' : 's'} (${files} files checked):\n`);
  for (const p of problems) console.error(`- ${p}\n`);
  process.exit(1);
}
console.log(`✓ ${files} files parse, index.html preloads every module, version ${pkg.version} everywhere`);
