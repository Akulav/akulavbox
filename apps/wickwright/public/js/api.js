// The two saves on the server (apps/wickwright/index.js). Writes name the version they continue, so a
// game played on in another tab or device is noticed (409) instead of overwritten.
const BASE = '/wickwright/api';
const HEADERS = { 'Content-Type': 'application/json', 'X-Requested-With': 'wickwright' };

export class SaveError extends Error {
  constructor(message, status, rev) { super(message); this.status = status; this.rev = rev; }
}

async function answer(res) {
  let body = null;
  try { body = await res.json(); } catch (e) { /* no body */ }
  if (res.status === 401) { location.href = `/login?next=${encodeURIComponent('/wickwright/')}`; throw new SaveError('Signed out', 401); }
  if (!res.ok) throw new SaveError(body?.error || `The server said ${res.status}.`, res.status, body?.rev);
  return body;
}

export async function loadState() {
  return answer(await fetch(`${BASE}/state`, { credentials: 'same-origin', cache: 'no-store' }));
}

export async function putSave(key, rev, data, { keepalive = false } = {}) {
  return answer(await fetch(`${BASE}/save/${key}`, { method: 'PUT', credentials: 'same-origin', headers: HEADERS, body: JSON.stringify({ rev, data }), keepalive }));
}

export async function deleteRun(rev) {
  return answer(await fetch(`${BASE}/save/run?rev=${rev}`, { method: 'DELETE', credentials: 'same-origin', headers: { 'X-Requested-With': 'wickwright' } }));
}
