// The server `npm run check` and `npm run bench` start: the Rust build (server/), release if it was
// built, else debug. AKB_SERVER names another binary. Run `cargo build --release` in server/ first.
const fs = require('fs');
const path = require('path');

const root = path.join(__dirname, '..', '..');
const exe = process.platform === 'win32' ? 'akulavbox.exe' : 'akulavbox';

function serverBinary() {
  if (process.env.AKB_SERVER) return process.env.AKB_SERVER;
  for (const profile of ['release', 'debug']) {
    const p = path.join(root, 'server', 'target', profile, exe);
    if (fs.existsSync(p)) return p;
  }
  throw new Error('No server build found: run `cargo build --release` in server/ (or set AKB_SERVER).');
}

/** Start the server with these environment variables (stdout and stderr piped) */
function startServer(env) {
  return require('child_process').spawn(serverBinary(), [], { cwd: root, env, stdio: ['ignore', 'pipe', 'pipe'] });
}

module.exports = { serverBinary, startServer };
