// Preloaded into the server by scripts/bench.js (node -r): counts every file-system call and the
// bytes read and written, and answers 'stats' over the IPC channel with CPU, memory and those counts.
const fs = require('fs');

const io = { calls: 0, stats: 0, dirs: 0, opens: 0, readBytes: 0, writeBytes: 0 };
const count = (name, kind) => {
  for (const target of [fs, fs.promises]) {
    const orig = target[name];
    if (typeof orig !== 'function') continue;
    target[name] = function (...args) {
      io.calls++;
      if (kind) io[kind]++;
      const r = orig.apply(this, args);
      if (name === 'readFileSync' && r) io.readBytes += r.length;
      if (name === 'readSync' && typeof r === 'number') io.readBytes += r;
      if ((name === 'writeSync' || name === 'writeFileSync' || name === 'appendFileSync') && args[1]) io.writeBytes += typeof args[1] === 'string' ? Buffer.byteLength(args[1]) : (args[1].length || 0);
      if (target === fs.promises && r && typeof r.then === 'function' && name === 'readFile') r.then((b) => { io.readBytes += b.length; }, () => {});
      return r;
    };
  }
};
for (const n of ['statSync', 'lstatSync', 'stat', 'lstat', 'fstatSync', 'fstat']) count(n, 'stats');
for (const n of ['readdirSync', 'readdir', 'opendirSync', 'opendir']) count(n, 'dirs');
for (const n of ['openSync', 'open']) count(n, 'opens');
for (const n of ['readFileSync', 'readFile', 'readSync', 'read', 'writeSync', 'write', 'writeFileSync', 'writeFile', 'appendFileSync', 'appendFile', 'existsSync', 'accessSync', 'access', 'renameSync', 'rename', 'unlinkSync', 'unlink', 'mkdirSync', 'mkdir', 'copyFileSync', 'rmSync', 'rm']) count(n);

// streams (@fastify/static's sendFile, uploads): count the bytes that pass through
const { ReadStream, WriteStream } = fs;
const push = ReadStream.prototype.push;
ReadStream.prototype.push = function (chunk, ...rest) { if (chunk) io.readBytes += chunk.length; return push.call(this, chunk, ...rest); };
const wr = WriteStream.prototype._write;
WriteStream.prototype._write = function (chunk, ...rest) { if (chunk) io.writeBytes += chunk.length; return wr.call(this, chunk, ...rest); };

let peakRss = 0;
setInterval(() => { peakRss = Math.max(peakRss, process.memoryUsage.rss()); }, 50).unref();
process.on('message', (m) => {
  if (m === 'exit') process.exit(0);
  if (m !== 'stats') return;
  peakRss = Math.max(peakRss, process.memoryUsage.rss());
  process.send({ cpu: process.cpuUsage(), mem: process.memoryUsage(), peakRss, io: { ...io } });
});
