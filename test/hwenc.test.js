// Hardware AV1 encoder choice (apps/trove/lib/hwenc.js)
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const hwenc = require('../apps/trove/lib/hwenc');

const ENCODERS = ` V....D av1_nvenc   NVIDIA NVENC av1 encoder
 V....D av1_qsv     AV1 (Intel Quick Sync Video acceleration)
 V....D av1_amf     AMD AMF AV1 encoder
 V....D av1_vaapi   AV1 (VAAPI)
 V....D libsvtav1   SVT-AV1`;

test('listed: hardware encoders in order of preference; VA-API only on Linux with a render node', () => {
  assert.deepStrictEqual(hwenc.listed(ENCODERS, { platform: 'win32', exists: () => true }), ['av1_nvenc', 'av1_qsv', 'av1_amf']);
  assert.deepStrictEqual(hwenc.listed(ENCODERS, { platform: 'linux', exists: () => true }), ['av1_nvenc', 'av1_qsv', 'av1_amf', 'av1_vaapi']);
  assert.deepStrictEqual(hwenc.listed(ENCODERS, { platform: 'linux', exists: () => false }), ['av1_nvenc', 'av1_qsv', 'av1_amf']);
  assert.deepStrictEqual(hwenc.listed(' V....D libsvtav1 SVT-AV1'), []);
  assert.deepStrictEqual(hwenc.listed(''), []);
});

test('pick: the first listed encoder that really encodes wins; cpu turns the GPU off', async () => {
  // an ffmpeg stand-in on a machine with only an Intel GPU: every other hardware encoder fails
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'akb-hwenc-'));
  const fake = path.join(dir, 'ffmpeg.js');
  fs.writeFileSync(fake, "process.exit(process.argv.includes('av1_qsv') ? 0 : 1);\n");
  try {
    assert.strictEqual(await hwenc.pick(fake, ENCODERS, 'auto'), 'av1_qsv');
    assert.strictEqual(await hwenc.pick(fake, ENCODERS, 'cpu'), null);
    assert.strictEqual(await hwenc.pick(fake, ENCODERS, 'av1_nvenc'), null);
    assert.strictEqual(await hwenc.pick(fake, ENCODERS, 'AV1_QSV'), 'av1_qsv');
    assert.strictEqual(await hwenc.pick(null, ENCODERS, 'auto'), null);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('argsFor: VA-API uploads frames and names its device; the others take 4:2:0', () => {
  const v = hwenc.argsFor('av1_vaapi');
  assert.deepStrictEqual(v.input, ['-vaapi_device', '/dev/dri/renderD128']);
  assert.ok(!v.output.includes('-pix_fmt'));
  const n = hwenc.argsFor('av1_nvenc');
  assert.deepStrictEqual(n.input, []);
  assert.deepStrictEqual(n.output.slice(-2), ['-pix_fmt', 'yuv420p']);
  assert.strictEqual(hwenc.label('av1_nvenc'), 'NVIDIA NVENC');
});
