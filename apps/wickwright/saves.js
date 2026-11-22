'use strict';
// Wickwright's saves: two JSON files an account, in DATA_DIR/wickwright/<account id>/:
//   run.json   the descent in progress (map, deck, the fight as it stands), removed when it ends
//   meta.json  what carries across descents (story chapters, memories found, stats, Gloom unlocked)
// Each holds { rev, saved_at, data }. `rev` goes up by one on every write, and a write names the rev
// it was based on: a second tab or device that kept playing an older copy is told so (409) instead
// of silently overwriting the newer one. Files, so full backups take the folder as it is.
const fs = require('node:fs');
const path = require('node:path');
const config = require('../../src/core/config');

const ROOT = config.appDataDir('wickwright');
const KEYS = ['run', 'meta'];
const MAX_BYTES = 512 * 1024;

const validKey = (k) => KEYS.includes(k);
const dirOf = (userId) => {
  if (!/^[\w-]{1,64}$/.test(String(userId))) throw new Error('Unknown account.');
  return path.join(ROOT, String(userId));
};
const fileOf = (userId, key) => path.join(dirOf(userId), `${key}.json`);

/** { rev, saved_at, data } of one save, or null */
function read(userId, key) {
  let text;
  try { text = fs.readFileSync(fileOf(userId, key), 'utf-8'); } catch (e) { return null; }
  try {
    const s = JSON.parse(text);
    return s && typeof s === 'object' && Number.isInteger(s.rev) ? s : null;
  } catch (e) { return null; }
}

const sizeOf = (userId, key) => { try { return fs.statSync(fileOf(userId, key)).size; } catch (e) { return 0; } };

/** Write a save whole (a temporary file renamed over it: a crash never leaves half a save) */
function write(userId, key, rev, data) {
  const dir = dirOf(userId);
  fs.mkdirSync(dir, { recursive: true });
  const f = fileOf(userId, key);
  const tmp = `${f}.${process.pid}.tmp`;
  const text = JSON.stringify({ rev, saved_at: new Date().toISOString(), data });
  fs.writeFileSync(tmp, text);
  fs.renameSync(tmp, f);
  return Buffer.byteLength(text);
}

function remove(userId, key) { fs.rmSync(fileOf(userId, key), { force: true }); }

function dirSize(dir) {
  let bytes = 0;
  for (const n of fs.readdirSync(dir)) { try { bytes += fs.statSync(path.join(dir, n)).size; } catch (e) { /* removed meanwhile */ } }
  return bytes;
}

/** Bytes the account's saves take */
const usage = (userId) => { try { return dirSize(dirOf(userId)); } catch (e) { return 0; } };

function deleteUser(userId) { fs.rmSync(dirOf(userId), { recursive: true, force: true }); }

function totals() {
  let bytes = 0;
  let players = 0;
  let names = [];
  try { names = fs.readdirSync(ROOT, { withFileTypes: true }); } catch (e) { return { bytes: 0, items: 0, label: 'players' }; }
  for (const d of names) {
    if (!d.isDirectory()) continue;
    players++;
    try { bytes += dirSize(path.join(ROOT, d.name)); } catch (e) { /* removed meanwhile */ }
  }
  return { bytes, items: players, label: players === 1 ? 'player' : 'players' };
}

module.exports = { ROOT, KEYS, MAX_BYTES, validKey, read, sizeOf, write, remove, usage, deleteUser, totals };
