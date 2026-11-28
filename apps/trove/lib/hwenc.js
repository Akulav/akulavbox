const fs = require('fs');
const { execFile } = require('child_process');

// Hardware AV1 encoders. A GPU that can encode AV1 (NVIDIA RTX 40+, Intel Arc and Core Ultra, AMD
// RX 7000+) does it many times faster than the CPU encoders (SVT-AV1, libaom) and leaves the CPU free
// for the rest of the server. ffmpeg lists an encoder whenever it was built with it, whether or not
// this machine has the hardware, so each one is tried on a few frames before it is used; the first
// that works wins, and the CPU encoders stay the fallback.
//
// VIDEO_ENCODER picks one: auto (default), cpu (never the GPU), or an ffmpeg encoder name below.

const ENCODERS = {
  // constant quality, about what the CPU settings (-crf 34/35) give
  av1_nvenc: ['-c:v', 'av1_nvenc', '-preset', 'p5', '-rc', 'vbr', '-cq', '35', '-b:v', '0'],
  av1_qsv: ['-c:v', 'av1_qsv', '-preset', 'medium', '-global_quality', '35'],
  av1_amf: ['-c:v', 'av1_amf', '-quality', 'balanced', '-rc', 'cqp', '-qp_i', '35', '-qp_p', '35'],
  // Linux VA-API (Intel, AMD): frames are uploaded to the GPU's render node
  av1_vaapi: ['-vf', 'format=nv12,hwupload', '-c:v', 'av1_vaapi', '-rc_mode', 'CQP', '-global_quality', '35'],
};
const ORDER = ['av1_nvenc', 'av1_qsv', 'av1_amf', 'av1_vaapi'];
const RENDER_NODE = '/dev/dri/renderD128';

const command = (bin) => (/\.(c?js|mjs)$/i.test(bin) ? [process.execPath, [bin]] : [bin, []]);

/** The pixel format option: VA-API's frames are already on the GPU (hwupload), the rest take 4:2:0 */
const pixFmt = (name) => (name === 'av1_vaapi' ? [] : ['-pix_fmt', 'yuv420p']);

/** Extra input options an encoder needs (before -i) */
const inputArgs = (name) => (name === 'av1_vaapi' ? ['-vaapi_device', RENDER_NODE] : []);

/** The encoders `ffmpeg -encoders` lists that this machine might run, in order of preference */
function listed(encodersOut, { platform = process.platform, exists = fs.existsSync } = {}) {
  return ORDER.filter((n) => new RegExp(`\\b${n}\\b`).test(encodersOut || ''))
    .filter((n) => n !== 'av1_vaapi' || (platform === 'linux' && exists(RENDER_NODE)));
}

/** Encode a few frames of a test picture with `name`; resolves true when the hardware answered */
function works(ffmpeg, name, timeout = 20000) {
  const [cmd, pre] = command(ffmpeg);
  const args = [...pre, '-hide_banner', '-loglevel', 'error', ...inputArgs(name), '-f', 'lavfi', '-i', 'color=c=gray:s=320x240:r=30:d=0.2',
    '-frames:v', '5', ...ENCODERS[name], ...pixFmt(name), '-f', 'null', '-'];
  return new Promise((resolve) => execFile(cmd, args, { timeout, windowsHide: true }, (err) => resolve(!err)));
}

/**
 * The hardware encoder to use, or null for the CPU. `choice` is VIDEO_ENCODER. Never throws: a
 * driver that hangs or crashes only means the CPU encoder is used.
 */
async function pick(ffmpeg, encodersOut, choice = process.env.VIDEO_ENCODER || 'auto') {
  const want = String(choice).trim().toLowerCase();
  if (!ffmpeg || want === 'cpu' || want === 'off') return null;
  const names = want === 'auto' ? listed(encodersOut) : listed(encodersOut).filter((n) => n === want);
  for (const n of names) {
    try { if (await works(ffmpeg, n)) return n; } catch (e) { /* next one */ }
  }
  return null;
}

/** ffmpeg arguments for a hardware encoder: { input, output } */
const argsFor = (name) => ({ input: inputArgs(name), output: [...ENCODERS[name], ...pixFmt(name)] });

/** A readable name for the Admin console */
const LABELS = { av1_nvenc: 'NVIDIA NVENC', av1_qsv: 'Intel Quick Sync', av1_amf: 'AMD AMF', av1_vaapi: 'VA-API', libsvtav1: 'SVT-AV1 (CPU)', 'libaom-av1': 'libaom (CPU)' };
const label = (name) => LABELS[name] || name || null;

module.exports = { pick, listed, argsFor, label, ENCODERS, ORDER };
