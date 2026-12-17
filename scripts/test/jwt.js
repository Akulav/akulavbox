// A JSON Web Token signed like the server's sessions (HS256), or unsigned ('none', to check that the
// server refuses it). Node's own crypto only: the checks need no npm packages.
const crypto = require('crypto');

const part = (v) => Buffer.from(JSON.stringify(v)).toString('base64url');

function sign(payload, secret, { algorithm = 'HS256' } = {}) {
  const body = `${part({ alg: algorithm, typ: 'JWT' })}.${part({ iat: Math.floor(Date.now() / 1000), ...payload })}`;
  if (algorithm === 'none') return `${body}.`;
  return `${body}.${crypto.createHmac('sha256', secret).update(body).digest('base64url')}`;
}

module.exports = { sign };
