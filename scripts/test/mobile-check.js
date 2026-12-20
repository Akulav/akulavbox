// The native-app API in `npm run check`: server discovery, device sign-ins (token, refresh with
// rotation and reuse detection, revoke, the device list), the changes feed with its cursor, the status
// long poll, raw and resumable uploads, ranges, and the connector's devices tool. Called from
// scripts/check.js against its throwaway server.

const crypto = require('crypto');

module.exports = async function mobileCheck({ api, ok, base }) {
  const B = base();
  console.log('\nNative apps (iPhone)');
  const req = async (p, { method = 'GET', token, body, headers = {}, raw = false } = {}) => {
    const h = { ...headers };
    if (token) h.Authorization = `Bearer ${token}`;
    let payload = body;
    if (body && !(body instanceof Uint8Array) && typeof body !== 'string') { h['Content-Type'] = 'application/json'; payload = JSON.stringify(body); }
    const res = await fetch(B + p, { method, headers: h, body: payload });
    if (raw) return res;
    const text = await res.text();
    let data; try { data = JSON.parse(text); } catch (e) { data = text; }
    return { status: res.status, data, headers: res.headers };
  };

  const info = await req('/api/server');
  ok(info.status === 200 && info.data.api === 1 && info.data.name === 'AkulavBox' && /^[0-9a-f]{24}$/.test(info.data.instance)
    && info.data.capabilities.sync && info.data.capabilities.resumable_upload && info.data.auth.token_endpoint === '/api/auth/token', 'server info: name, version, API level, capabilities', JSON.stringify(info.data).slice(0, 200));
  const wk = await req('/.well-known/akulavbox');
  ok(wk.status === 200 && wk.data.instance === info.data.instance, 'the same at /.well-known/akulavbox, with a stable instance id');

  ok((await req('/api/auth/token', { method: 'POST', body: { username: 'admin', password: 'nope', device_name: 'x' } })).status === 401, 'device sign-in: a wrong password is refused');
  const signed = await req('/api/auth/token', { method: 'POST', body: { username: 'admin', password: 'admin', device_name: 'Check iPhone', platform: 'iOS 18', app_version: '1.0' } });
  const t = signed.data || {};
  ok(signed.status === 200 && /^akbm_/.test(t.access_token || '') && /^akbd_/.test(t.refresh_token || '') && t.expires_in === 3600 && t.device?.name === 'Check iPhone' && t.user?.username === 'admin'
    && signed.headers.get('cache-control') === 'no-store', 'device sign-in: an access and a refresh token, never cached', JSON.stringify(t).slice(0, 160));
  let access = t.access_token;
  let refresh = t.refresh_token;

  const prof = await req('/api/user/profile', { token: access });
  ok(prof.status === 200 && prof.data.username === 'admin' && !prof.headers.get('x-refresh-token'), 'the access token works on the API (no sliding JWT for devices)');
  ok((await req('/api/user/profile', { token: 'akbm_wrong' })).status === 401, 'a wrong device token is refused');
  const devs = await req('/api/devices', { token: access });
  const me = devs.data?.devices?.find((d) => d.id === t.device.id);
  ok(devs.status === 200 && me?.current === true && me.platform === 'iOS 18', 'the device list marks the current device');
  ok((await req(`/api/devices/${t.device.id}`, { method: 'PATCH', token: access, body: { name: 'Renamed iPhone' } })).status === 200
    && (await req('/api/devices', { token: access })).data.devices.some((d) => d.name === 'Renamed iPhone'), 'rename a device');

  // refresh: a new pair, the old refresh token stops working, and using it again signs the device out
  const r1 = await req('/api/auth/refresh', { method: 'POST', body: { refresh_token: refresh } });
  ok(r1.status === 200 && r1.data.refresh_token !== refresh && r1.data.access_token !== access && r1.data.device.id === t.device.id, 'refresh: a new access and refresh token for the same device');
  ok((await req('/api/user/profile', { token: access })).status === 401, 'the replaced access token stops working');
  const oldRefresh = refresh;
  access = r1.data.access_token; refresh = r1.data.refresh_token;
  ok((await req('/api/user/profile', { token: access })).status === 200, 'the new access token works');
  const reused = await req('/api/auth/refresh', { method: 'POST', body: { refresh_token: oldRefresh } });
  ok(reused.status === 401 && reused.data.code === 'invalid_grant', 'an old refresh token is refused…');
  ok((await req('/api/user/profile', { token: access })).status === 401 && (await req('/api/auth/refresh', { method: 'POST', body: { refresh_token: refresh } })).status === 401, '…and signs the device out (it was copied)');

  // a fresh device for the rest
  const sign = async (name) => (await req('/api/auth/token', { method: 'POST', body: { username: 'admin', password: 'admin', device_name: name } })).data;
  let d = await sign('Check iPad');
  access = d.access_token;
  ok((await req('/tasks/api/bootstrap', { token: access, raw: true })).status === 401, 'device tokens don’t sign in to Tick by themselves (cookie only)');
  const cookieRes = await req('/api/session', { method: 'POST', token: access, raw: true });
  const cookie = (cookieRes.headers.getSetCookie() || []).map((c) => c.split(';')[0]).find((c) => c.startsWith('akb_session='));
  ok(cookieRes.status === 200 && cookie && !cookie.includes('akbm_') && (await fetch(`${B}/tasks/api/bootstrap`, { headers: { Cookie: cookie } })).status === 200, 'a device can open Tick in a web view (POST /api/session gives it a session cookie)');

  // the changes feed
  const full = await req('/api/sync/changes', { token: access });
  ok(full.status === 200 && /^[0-9a-f]{12}\.\d+\.[01]$/.test(full.data.cursor) && full.data.reset === false && Array.isArray(full.data.files) && full.data.folders.length > 0, 'changes without a cursor: everything, and a cursor', JSON.stringify(full.data).slice(0, 160));
  let cursor = full.data.cursor;
  const quiet = await req(`/api/sync/changes?cursor=${cursor}`, { token: access });
  ok(quiet.status === 200 && quiet.data.files.length === 0 && quiet.data.folders.length === 0 && quiet.data.cursor === cursor, 'nothing changed: an empty answer with the same cursor');
  const folder = await req('/api/folders', { method: 'POST', token: access, body: { name: 'Synced folder' } });
  const content = crypto.randomBytes(100 * 1024 + 3);

  // raw upload, resumed halfway
  const uid = crypto.randomUUID();
  const half = 40 * 1024;
  const q = (o, last) => `?offset=${o}&total_size=${content.length}&name=raw.bin&folder_id=${folder.data.id}${last ? '&last=1' : ''}`;
  const p1 = await req(`/api/files/upload/${uid}${q(0, false)}`, { method: 'PUT', token: access, body: content.subarray(0, half), headers: { 'Content-Type': 'application/octet-stream' } });
  const st = await req(`/api/files/upload/${uid}`, { token: access });
  ok(p1.status === 200 && st.data.received === half, 'resumable upload: the server says how much arrived', JSON.stringify(st.data));
  const p2 = await req(`/api/files/upload/${uid}${q(half, true)}`, { method: 'PUT', token: access, body: content.subarray(half), headers: { 'Content-Type': 'application/octet-stream' } });
  ok(p2.status === 200 && p2.data.fileId, 'raw upload: the rest from there, the last chunk files it', JSON.stringify(p2.data));
  const fileId = p2.data.fileId;
  const view = await req(`/api/files/${fileId}/view`, { token: access, raw: true });
  ok(Buffer.from(await view.arrayBuffer()).equals(content), 'the uploaded file reads back exactly');
  const range = await req(`/api/files/${fileId}/view`, { token: access, raw: true, headers: { Range: 'bytes=100-199' } });
  ok(range.status === 206 && Buffer.from(await range.arrayBuffer()).equals(content.subarray(100, 200)), 'downloads take ranges (resumable)');
  const one = await req(`/api/files/upload/${crypto.randomUUID()}?name=one.txt`, { method: 'PUT', token: access, body: new TextEncoder().encode('hello'), headers: { 'Content-Type': 'text/plain' } });
  ok(one.status === 200 && one.data.fileId, 'raw upload in one piece (no offset: the whole file)');
  ok((await req(`/api/files/upload/${crypto.randomUUID()}?name=x&offset=10`, { method: 'PUT', token: access, body: new Uint8Array(5) })).status === 409, 'a chunk past what arrived is refused');
  const fi = await req(`/api/files/${fileId}`, { token: access });
  ok(fi.status === 200 && fi.data.file.filename === 'raw.bin' && fi.data.file.size_bytes === content.length, 'GET /api/files/:id: one file’s details');
  ok((await req('/api/files/not-mine', { token: access })).status === 404, '…404 for one that isn’t mine');

  const ch = await req(`/api/sync/changes?cursor=${cursor}`, { token: access });
  ok(ch.data.folders.some((f) => f.id === folder.data.id) && ch.data.files.some((f) => f.id === fileId && f.folder_id === folder.data.id && f.version), 'changes since the cursor: the new folder and files', JSON.stringify(ch.data).slice(0, 200));
  cursor = ch.data.cursor;
  await req(`/api/files/${one.data.fileId}`, { method: 'DELETE', token: access });
  await req(`/api/files/${fileId}/name`, { method: 'PATCH', token: access, body: { name: 'renamed.bin' } });
  const ch2 = await req(`/api/sync/changes?cursor=${cursor}`, { token: access });
  ok(ch2.data.deleted.files.includes(one.data.fileId) && ch2.data.files.some((f) => f.id === fileId && f.filename === 'renamed.bin'), 'a trashed file comes as deleted, a renamed one with its new name');
  const paged = await req('/api/sync/changes?limit=1', { token: access });
  ok(paged.data.more === true && paged.data.files.length + paged.data.folders.length === 1, 'changes come in pages (`more`)');
  const bad = await req('/api/sync/changes?cursor=ffffffffffff.3.0', { token: access });
  ok(bad.data.reset === true && bad.data.folders.length > 0, 'a cursor from another server or epoch: reset, and everything again');

  // the status long poll
  const s0 = await req('/api/sync/status', { token: access });
  ok(s0.status === 200 && s0.data.state && s0.data.storage && 'open' in s0.data.tasks && 'active' in s0.data.downloads, 'status: storage, downloads, tasks and a state', JSON.stringify(s0.data));
  const t0 = Date.now();
  const same = await req(`/api/sync/status?state=${s0.data.state}&wait=1`, { token: access });
  ok(same.data.changed === false && Date.now() - t0 >= 900, 'status with its state and wait: waits, then says nothing changed');
  const t1 = Date.now();
  const waiting = req(`/api/sync/status?state=${s0.data.state}&wait=20`, { token: access });
  setTimeout(() => { req('/api/folders', { method: 'POST', token: access, body: { name: 'Wake up' } }); }, 300);
  const woke = await waiting;
  ok(woke.data.changed === true && woke.data.state !== s0.data.state && Date.now() - t1 < 10000, 'a change wakes the waiting status call at once', `${Date.now() - t1} ms`);

  // sign out everywhere from a device keeps that device
  const other = await sign('Check Mac');
  const out = await req('/api/user/signout-others', { method: 'POST', token: access });
  ok(out.status === 200 && (await req('/api/user/profile', { token: access })).status === 200, 'sign out everywhere from a device: that device stays signed in…');
  ok((await req('/api/user/profile', { token: other.access_token })).status === 401 && (await req('/api/auth/refresh', { method: 'POST', body: { refresh_token: other.refresh_token } })).status === 401, '…every other device is signed out');
  // the admin's token from before was a JWT: the check continues with a fresh one
  const fresh = await api('/api/login', { method: 'POST', body: { username: 'admin', password: 'admin' }, auth: false });

  // the connector's devices tool
  const made = await req('/api/connector/tokens', { method: 'POST', token: fresh.data.token, body: { name: 'Devices', scopes: { box: 'read' }, days: 1 } });
  const tool = await req('/api/connector/tools/akulavbox_devices', { method: 'POST', token: made.data.token, body: {} });
  ok(tool.status === 200 && tool.data.result?.devices?.some((x) => x.id === d.device.id), 'connector: akulavbox_devices lists the signed-in devices', JSON.stringify(tool.data).slice(0, 160));

  // sign out: revoke with the refresh token, or delete from the list
  const rev = await req('/api/auth/revoke', { method: 'POST', body: { refresh_token: d.refresh_token } });
  ok(rev.status === 200 && (await req('/api/user/profile', { token: access })).status === 401, 'revoke: the device is signed out');
  d = await sign('Lost phone');
  ok((await req(`/api/devices/${d.device.id}`, { method: 'DELETE', token: fresh.data.token })).status === 200 && (await req('/api/user/profile', { token: d.access_token })).status === 401, 'sign out a lost phone from the list');
  return fresh.data.token;
};
