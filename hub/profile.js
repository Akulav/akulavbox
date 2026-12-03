import { api, session, saveSession, toLogin, icon, lockup, esc, formatBytes, parseDbDate, avatar, accountMenu, madeBy, toast, dialog } from './common.js';

// Profile (/profile): the AkulavBox account itself, for every app. Picture, username, password,
// recent sign-ins, the shared storage space and the theme. What only one app has stays in that app's
// own settings (Trove settings: link download cookies, the XXX section, the background).

const $ = (id) => document.getElementById(id);
let me = null; // GET /api/user/profile

async function attempt(fn, ok) {
  try { const r = await fn(); if (ok) toast(ok); return r ?? true; } catch (e) { toast(e.message, 'error'); return null; }
}
const weak = () => { try { return localStorage.getItem('akulavWeak') === '1'; } catch (e) { return false; } };
// the other open pages (account menus, the launcher) show the new picture or name
const announce = () => window.akbBus?.post('account');

function paintAccount() {
  $('avatar').innerHTML = avatar(me.username, me.profile_image);
  $('name').textContent = me.username;
  const d = parseDbDate(me.created_at);
  $('since').textContent = `${me.role === 'admin' ? 'Admin' : 'Account'}${d ? ` · since ${d.toLocaleDateString([], { year: 'numeric', month: 'long', day: 'numeric' })}` : ''}`;
  $('photo-remove').hidden = !me.profile_image;
  // this page's own menu: post() doesn't reach the page that sent it
  accountMenu($('account'), { username: me.username, role: me.role });
}

function paintSpace() {
  const s = me.space || { quota_bytes: me.quota_bytes, used_bytes: me.used_bytes, apps: [] };
  const pct = s.quota_bytes ? Math.min(100, (s.used_bytes / s.quota_bytes) * 100) : 0;
  const parts = (s.apps || []).filter((a) => a.bytes > 0 && s.quota_bytes);
  $('space').innerHTML = `
    <div class="sect-head"><h2>Storage</h2><span class="chip ${pct >= 90 ? 'chip-danger' : ''}">${Math.round(pct)}% used</span></div>
    <p><span class="big-num num">${formatBytes(s.used_bytes)}</span> <span class="muted">of ${formatBytes(s.quota_bytes)}</span></p>
    <div class="stack" role="img" aria-label="${Math.round(pct)}% of your storage used">${parts.map((a) => `<span style="width:${(a.bytes / s.quota_bytes) * 100}%;background:${esc(a.color)}" title="${esc(a.name)}: ${formatBytes(a.bytes)}"></span>`).join('')}</div>
    <p class="note" style="font-size:12.5px">One space for every app.${parts.length ? ' ' + parts.map((a) => `${esc(a.name)} ${formatBytes(a.bytes)}`).join(' · ') : ''}${me.trash_bytes ? ` · ${formatBytes(me.trash_bytes)} in Trove’s trash` : ''}</p>`;
}

// ---------- photo ----------
// Cropper ships in hub/lib/ and loads only when a photo is picked, checked against its hash like
// Trove's viewer libraries (apps/trove/public/lib/cdn.js)
const CROPPER = ['/hub/lib/cropper.min.js', 'sha384-jzwsV9ieM/KUDMeo+d8dc+jm0GEl7ywPNwg10alB5BodVuC/Kx9RpEnyrl2Om9zH'];
const CROPPER_CSS = ['/hub/lib/cropper.min.css', 'sha384-AMJcAgMUmNt1Zo4ranquGLeT5m7yOrVbtNsNk0oZohvxqKk6RRzXHqlEaS9gFXR7'];
let cropperLoad = null;
function loadCropper() {
  if (window.Cropper) return Promise.resolve(window.Cropper);
  cropperLoad ||= new Promise((resolve, reject) => {
    const l = document.createElement('link');
    l.rel = 'stylesheet'; l.href = CROPPER_CSS[0]; l.integrity = CROPPER_CSS[1];
    document.head.append(l);
    const s = document.createElement('script');
    s.src = CROPPER[0]; s.integrity = CROPPER[1];
    s.onload = () => resolve(window.Cropper);
    s.onerror = () => { cropperLoad = null; reject(new Error('Couldn’t load the photo editor.')); };
    document.head.append(s);
  });
  return cropperLoad;
}
let cropper = null;
function closeCrop() {
  cropper?.destroy(); cropper = null;
  $('crop').hidden = true;
  $('photo-file').value = '';
}
async function pickPhoto(e) {
  const file = e.target.files[0];
  if (!file) return;
  if (!file.type.startsWith('image/')) { toast('Pick an image.', 'error'); return closeCrop(); }
  const Cropper = await attempt(loadCropper);
  if (!Cropper) return closeCrop();
  const url = await new Promise((r) => { const fr = new FileReader(); fr.onload = () => r(fr.result); fr.readAsDataURL(file); });
  $('crop-img').src = url;
  $('crop').hidden = false;
  cropper = new Cropper($('crop-img'), { aspectRatio: 1, viewMode: 1, dragMode: 'move', background: false, guides: false, autoCropArea: 0.85 });
}
async function savePhoto() {
  if (!cropper) return;
  const dataUrl = cropper.getCroppedCanvas({ width: 320, height: 320, imageSmoothingQuality: 'high' }).toDataURL('image/jpeg', 0.88);
  if (!await attempt(() => api('/api/user/profile', { method: 'PATCH', body: { profile_image: dataUrl } }), 'Photo updated')) return;
  me.profile_image = dataUrl;
  closeCrop(); paintAccount(); announce();
}
async function removePhoto() {
  if (!await attempt(() => api('/api/user/profile', { method: 'PATCH', body: { profile_image: null } }), 'Photo removed')) return;
  me.profile_image = null;
  paintAccount(); announce();
}

// ---------- username and password ----------
async function changeUsername(e) {
  e.preventDefault();
  const f = e.target;
  const username = f.username.value.trim();
  if (!username) return;
  $('un-save').disabled = true;
  const r = await attempt(() => api('/api/user/username', { method: 'PATCH', body: { username, password: f.password.value } }), 'Username changed');
  $('un-save').disabled = false;
  if (!r) return;
  saveSession(r.token);
  me.username = r.username;
  f.reset();
  paintAccount(); announce();
}

// rough strength: length and variety, and a few obvious ones
const LEVELS = [null, ['Weak', 'rgb(var(--danger))'], ['Fair', 'rgb(var(--accent))'], ['Good', 'rgb(var(--ok))'], ['Strong', 'rgb(var(--ok))']];
function strength(p) {
  let score = 0;
  if (p.length >= 8) score++;
  if (p.length >= 12) score++;
  if (/[a-z]/.test(p) && /[A-Z]/.test(p)) score++;
  if (/\d/.test(p) && /[^A-Za-z0-9]/.test(p)) score++;
  if (/^(password|admin|qwerty|1234)/i.test(p) || p.length < 6) score = Math.min(score, 1);
  return Math.max(1, score);
}
function paintStrength() {
  const p = $('pw-new').value;
  $('pw-meter').hidden = !p;
  $('pw-strength').textContent = '';
  if (!p) return;
  const s = strength(p);
  const bar = $('pw-meter').firstElementChild;
  bar.style.width = `${s * 25}%`; bar.style.background = LEVELS[s][1];
  $('pw-strength').textContent = LEVELS[s][0];
}
async function changePassword(e) {
  e.preventDefault();
  const f = e.target;
  if (f.next.value.length < 8) return toast('Use at least 8 characters.', 'error');
  if (f.next.value !== f.repeat.value) return toast('The new passwords don’t match.', 'error');
  $('pw-save').disabled = true;
  const r = await attempt(() => api('/api/user/password', { method: 'PATCH', body: { currentPassword: f.current.value, newPassword: f.next.value } }), 'Password updated. Other devices were signed out.');
  $('pw-save').disabled = false;
  if (!r) return;
  // the old token was revoked; keep this browser signed in with the new one
  saveSession(r.token, { weak: strength(f.next.value) <= 1 });
  f.reset(); paintStrength(); paintWeak();
}
function paintWeak() {
  $('weak').innerHTML = weak() ? `<p class="alert" style="margin-bottom:16px">${icon('alert')}<span>Your password is weak or was set by an admin. Choose a new one below.</span></p>` : '';
}

// ---------- recent sign-ins ----------
let logins = [];
let allLogins = false;
// a readable name from the user agent: "Firefox on Windows"
function deviceOf(ua) {
  const s = String(ua || '');
  if (!s) return 'Signed in';
  const browser = /Edg\//.test(s) ? 'Edge' : /OPR\/|Opera/.test(s) ? 'Opera' : /Firefox\//.test(s) ? 'Firefox' : /Chrome\//.test(s) ? 'Chrome' : /Safari\//.test(s) ? 'Safari' : /curl|node|python/i.test(s) ? 'A script' : 'A browser';
  const os = /Android/.test(s) ? 'Android' : /iPhone|iPad|iPod/.test(s) ? 'iOS' : /Windows/.test(s) ? 'Windows' : /Mac OS X|Macintosh/.test(s) ? 'macOS' : /Linux/.test(s) ? 'Linux' : '';
  return os ? `${browser} on ${os}` : browser;
}
const when = (s) => { const d = parseDbDate(s); return d ? d.toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' }) : ''; };
function paintLogins() {
  const shown = allLogins ? logins : logins.slice(0, 6);
  $('logins').innerHTML = shown.map((l) => {
    const failed = /fail|locked/.test(l.action);
    return `<li class="${failed ? 'bad' : ''}">${icon(failed ? 'alert' : 'log-in')}<span class="grow">${failed ? 'Failed sign-in' : esc(deviceOf(l.detail))}</span><span class="side">${esc(when(l.at))}${l.ip ? `<br><span class="mono faint">${esc(l.ip)}</span>` : ''}</span></li>`;
  }).join('') || '<li class="muted">No sign-ins recorded yet.</li>';
  $('logins-all').hidden = allLogins || logins.length <= 6;
}
async function signOutOthers() {
  if (!await dialog({ title: 'Sign out everywhere else?', message: 'Every other browser and device has to sign in again, in every app. This one stays signed in.', confirm: 'Sign out others' })) return;
  $('signout-others').disabled = true;
  const r = await attempt(() => api('/api/user/signout-others', { method: 'POST' }), 'Every other browser and device was signed out.');
  $('signout-others').disabled = false;
  if (r?.token) saveSession(r.token);
}

// ---------- theme ----------
const THEMES = [['system', 'System', 'settings'], ['light', 'Light', 'sun'], ['dark', 'Dark', 'moon']];
const themeNow = () => window.akbTheme?.get() || (() => { try { return localStorage.getItem('akulavTheme') || 'system'; } catch (e) { return 'system'; } })();
function paintTheme() {
  const cur = themeNow();
  $('theme').innerHTML = THEMES.map(([id, label, ic]) => `<button type="button" role="radio" data-theme="${id}" aria-checked="${cur === id}" class="${cur === id ? 'on' : ''}">${icon(ic)}${label}</button>`).join('');
}

// ---------- start ----------
async function main() {
  const s = session();
  if (!s) return toLogin('/profile');
  $('lockup').innerHTML = lockup(30);
  try { me = await api('/api/user/profile'); } catch (e) {
    $('boot').textContent = e.message;
    return;
  }
  paintAccount(); paintSpace(); paintWeak(); paintTheme();
  $('boot').remove();
  $('page').hidden = false;
  $('footer').innerHTML = madeBy();

  $('photo-btn').innerHTML = `${icon('image')}Change photo`;
  $('photo-file').onchange = pickPhoto;
  $('photo-remove').onclick = removePhoto;
  $('crop-cancel').onclick = closeCrop;
  $('crop-save').onclick = savePhoto;
  $('crop').addEventListener('keydown', (e) => { if (e.key === 'Escape') closeCrop(); });
  $('un-form').onsubmit = changeUsername;
  $('pw-form').onsubmit = changePassword;
  $('pw-new').oninput = paintStrength;
  $('signout-others').innerHTML = `${icon('logout')}Sign out other devices`;
  $('signout-others').onclick = signOutOthers;
  $('logins-all').onclick = () => { allLogins = true; paintLogins(); };
  $('theme').onclick = (e) => {
    const b = e.target.closest('[data-theme]');
    if (!b) return;
    window.akbTheme?.set(b.dataset.theme);
    paintTheme();
  };
  addEventListener('akb-theme', paintTheme);
  // files stored or removed in another open app: the storage card follows
  window.akbBus?.on('storage', async () => { try { me = { ...me, ...(await api('/api/user/profile')) }; paintSpace(); } catch (e) { /* next time */ } });

  try { logins = await api('/api/user/activity'); } catch (e) { logins = []; }
  paintLogins();
}

main();
