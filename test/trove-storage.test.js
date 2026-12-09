// Trove's encrypted file streams (apps/trove/lib/storage.js): ranges decrypt from any offset,
// and a reader that stops early closes the file under it.
require('./helpers');
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const crypto = require('node:crypto');
const store = require('../apps/trove/lib/storage');

function storedFile(plain) {
  const file = { id: crypto.randomUUID(), owner_id: 'u-' + crypto.randomUUID(), is_encrypted: 1, iv_hex: crypto.randomBytes(16).toString('hex') };
  const p = store.diskPathOf(file);
  fs.mkdirSync(store.userDirOf(file.owner_id), { recursive: true });
  const c = store.ctrAt(file.iv_hex, 0);
  fs.writeFileSync(p, Buffer.concat([c.update(plain), c.final()]));
  return file;
}

// every read stream the code under test opens, so the test can see whether it was closed
function watchOpens() {
  const opened = [];
  const real = fs.createReadStream;
  fs.createReadStream = (...args) => { const s = real(...args); opened.push(s); return s; };
  return { opened, restore: () => { fs.createReadStream = real; } };
}

test('a range decrypts from an offset that is not on a block boundary', async () => {
  const plain = crypto.randomBytes(100000);
  const file = storedFile(plain);
  const chunks = [];
  for await (const c of store.readRange(file, 12345, 54321)) chunks.push(c);
  assert.ok(Buffer.concat(chunks).equals(plain.subarray(12345, 54322)));
});

test('stopping a stream early (a closed video) closes the file', async () => {
  const file = storedFile(crypto.randomBytes(4 * 1024 * 1024));
  const w = watchOpens();
  let s;
  try { s = store.readRange(file, 0, 4 * 1024 * 1024 - 1); } finally { w.restore(); }
  assert.strictEqual(w.opened.length, 1);
  await new Promise((ok) => s.once('data', ok));
  s.destroy();
  const raw = w.opened[0];
  // before the fix it never closed: wait a moment, not forever
  if (!raw.closed) await new Promise((ok) => { raw.once('close', ok); setTimeout(ok, 2000).unref(); });
  assert.ok(raw.closed, 'the file stayed open after its reader stopped');
});
