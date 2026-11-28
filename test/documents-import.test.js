// e-Management backup import (apps/documents/src/backup.js): what an upload may write to disk
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const zlib = require('node:zlib');
const { Readable } = require('node:stream');
const backup = require('../apps/documents/src/backup');

test('import: an archive that unpacks past the account’s room is refused before it fills the disk', async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'akb-docs-import-'));
  try {
    // 20 MB of zeros packs into a few hundred bytes: a small upload with no Content-Length to check
    const body = Buffer.concat([Buffer.from('ANSC-BACKUP 1\n{"name":"db.json","size":20971520}\n'), Buffer.alloc(20 * 1024 * 1024)]);
    const packed = zlib.brotliCompressSync(body);
    assert.ok(packed.length < 64 * 1024);
    const store = { db: null, uploadDir: dir, dir };
    await assert.rejects(backup.importArchive(Readable.from([packed]), store, { maxBytes: 1024 * 1024 }), (e) => e.expose && /nu încape/.test(e.message));
    // the staging folder is cleaned up
    assert.deepStrictEqual(fs.readdirSync(dir), []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
