import { api, session, toLogin, icon, lockup, esc, formatBytes, relative, accountMenu, madeBy, toast, dialog } from './common.js';

// Server settings (/settings), AkulavBox's and not any one app's: Dashboard (the server, the link
// downloader, accounts), Storage (the disk and the storage check), Backup & restore, and Activity (the
// log of everything every app and AI connector did). Accounts themselves are managed in /admin.

const $ = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TABS = ['dashboard', 'storage', 'backups', 'activity'];
let me = null;
let sys = null;
let users = [];
const loaded = new Set();

async function attempt(fn, ok) {
  try { const r = await fn(); if (ok) toast(ok); return r ?? true; } catch (e) { toast(e.message, 'error'); return null; }
}
const ago = (s) => relative(s) || '';
const when = (iso) => (iso ? new Date(iso).toLocaleString([], { weekday: 'short', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' }) : '');
const plural = (n, one, many = one + 's') => `${Number(n).toLocaleString()} ${n === 1 ? one : many}`;
const ic = (name, size = 15) => icon(name).replace('class="i ', `style="width:${size}px;height:${size}px" class="i `);

// ---------- tabs (#dashboard, #storage, #backups, #activity) ----------
function show(tab) {
  if (!TABS.includes(tab)) tab = 'dashboard';
  for (const b of document.querySelectorAll('[data-tab]')) b.setAttribute('aria-selected', String(b.dataset.tab === tab));
  for (const p of document.querySelectorAll('[data-panel]')) p.hidden = p.dataset.panel !== tab;
  if (!loaded.has(tab)) { loaded.add(tab); ({ backups: loadBackups, activity: loadActivity })[tab]?.(); }
}

// ---------- the server ----------
async function loadSystem(fresh) {
  $('refresh').disabled = true;
  try {
    [sys, users] = await Promise.all([api(`/api/admin/system${fresh ? '?fresh=1' : ''}`), api('/api/admin/users')]);
    renderSummary(); renderDashboard(); renderStorage(); fillUserFilter();
  } catch (e) { toast(e.message, 'error'); } finally { $('refresh').disabled = false; }
}

function renderSummary() {
  const used = users.reduce((s, u) => s + (u.used_bytes || 0), 0);
  const quota = users.reduce((s, u) => s + (u.quota_bytes || 0), 0);
  $('summary').textContent = `${plural(users.length, 'account')}, ${formatBytes(used)} stored of ${formatBytes(quota)} allocated`;
}

const uptime = (s) => { const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60); return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${m}m`; };

function renderDashboard() {
  const s = sys;
  const stats = [
    ['sparkles', 'Version', `v${s.version}`], ['clock', 'Uptime', uptime(s.uptime_s)], ['box', 'Files', s.totals.files.toLocaleString()],
    ['users', 'Accounts', String(s.totals.users)], ['trash', 'In trash', formatBytes(s.totals.trash_bytes)], ['activity', 'Memory', formatBytes(s.memory_rss)],
    ['terminal', 'Node.js', s.node], ['image', 'Thumbnails', s.thumbnails], ['database', 'Database schema', `#${s.schema}`], ['server', 'System', s.platform],
  ];
  const dl = s.downloader;
  $('dashboard').innerHTML = `
    <section class="panel sect">
      <div class="sect-head"><h2>${ic('server', 18)} Server</h2></div>
      <dl class="kv">${stats.map(([i, k, v]) => `<div><dt>${icon(i)}${esc(k)}</dt><dd title="${esc(v)}">${esc(v)}</dd></div>`).join('')}</dl>
      <p class="note" style="margin-top:14px">Measured ${esc(ago(s.measured_at))}. The trash keeps items ${s.trash_days} days.</p>
    </section>
    ${memoryHtml(s)}
    ${dl && dl.enabled ? `<section class="panel sect">
      <div class="sect-head"><h2>${ic('download', 18)} Link downloader</h2>
        <span class="chip ${dl.available ? 'chip-ok' : dl.installing ? 'chip-accent' : 'chip-danger'}">${dl.available ? 'Ready' : dl.installing ? 'Installing' : 'Not available'}</span></div>
      <p class="muted" style="font-size:13px">Trove’s downloads from links. yt-dlp ${esc(dl.ytdlp || '—')} · ffmpeg ${esc(dl.ffmpeg || '—')}${dl.av1 ? ` · AV1 conversion on${dl.encoder ? ` (${esc(dl.encoder)})` : ''}` : ''}</p>
      ${dl.installing ? `<p style="font-size:13px;margin-top:6px;color:rgb(var(--accent))">${ic('loader', 13)} ${esc(dl.step || 'Working…')}</p>` : dl.error ? `<p style="font-size:13px;margin-top:6px;color:rgb(var(--danger))">${esc(dl.error)}</p>` : ''}
      <div class="inline" style="margin-top:12px">
        <button class="btn btn-sm" data-tool="update" ${dl.installing ? 'disabled' : ''}>${icon('rotate')}Update yt-dlp</button>
        <button class="btn btn-sm" data-tool="install" ${dl.installing ? 'disabled' : ''}>${icon('download')}Reinstall tools</button>
      </div>
    </section>` : ''}
    <section class="panel sect setting">
      <div style="flex:1;min-width:220px"><h2 style="font-size:17px">Accounts</h2>
        <small>${plural(users.length, 'account')}. Create accounts, reset passwords, and change roles and storage in the Admin console.</small></div>
      <a href="/admin" class="btn btn-primary">${icon('shield')}Open the Admin console</a>
    </section>`;
}

const JOB_LABEL = { queued: 'queued', probing: 'starting', downloading: 'downloading', encode_wait: 'waiting for the encoder', converting: 'converting', processing: 'saving' };

/** Where the server's memory goes, and the downloader's tools (processes of their own) */
function memoryHtml(s) {
  const m = s.memory;
  if (!m) return '';
  const w = s.work || { jobs: {}, processes: [] };
  const other = Math.max(0, m.rss - m.heap_total - m.buffers);
  const parts = [['JavaScript', m.heap_total, '#5b9dff'], ['Buffers (files being worked on)', m.buffers, '#E8A33D'], ['Libraries and allocator', other, '#868d9c']];
  const toolsRss = w.processes.reduce((n, p) => n + (p.rss || 0), 0);
  const jobs = Object.entries(w.jobs).filter(([, n]) => n > 0);
  return `<section class="panel sect">
    <div class="sect-head"><h2>${ic('activity', 18)} Memory and background work</h2></div>
    <p><span class="big-num num">${formatBytes(m.rss)}</span> <span class="muted">used by AkulavBox${toolsRss ? `, plus ${formatBytes(toolsRss)} by its tools` : ''}</span></p>
    <div class="stack" role="img" aria-label="Memory: ${formatBytes(m.rss)}">${parts.map(([, b, c]) => `<span style="width:${m.rss ? (b / m.rss) * 100 : 0}%;background:${c}"></span>`).join('')}</div>
    <ul class="parts">${parts.map(([label, b, c]) => `<li><span class="dot" style="background:${c}"></span><span>${esc(label)}</span><span class="num muted">${formatBytes(b)}</span></li>`).join('')}</ul>
    <hr class="divider">
    ${jobs.length || w.processes.length ? `<ul class="list">
      ${jobs.length ? `<li>${icon('download')}<span class="grow">Downloads: ${esc(jobs.map(([k, n]) => `${n} ${JOB_LABEL[k] || k}`).join(', '))}</span></li>` : ''}
      ${w.processes.map((p) => `<li>${icon('terminal')}<span class="grow mono" style="font-size:12.5px">${esc(p.name)} <span class="faint">pid ${p.pid}</span></span><span class="side num">${p.rss ? formatBytes(p.rss) : ''}</span></li>`).join('')}
    </ul>` : '<p class="muted" style="font-size:13px">Nothing is running in the background.</p>'}
    <p class="note">Downloads, AV1 conversions and video checks run at low priority; the CPU encoder uses ${w.encode_threads} thread${w.encode_threads === 1 ? '' : 's'} (ENCODE_THREADS).${/linux/i.test(s.platform) ? ' On Linux, memory freed after a burst of work (photos, uploads) can stay counted here; setting MALLOC_ARENA_MAX=2 for the server lets more of it go back.' : ''}</p>
  </section>`;
}

// the tools install in the background on the server: re-check until they finish
async function toolAction(action) {
  if (!await attempt(() => api('/api/downloads/tools', { method: 'POST', body: { action } }), action === 'update' ? 'Updating yt-dlp…' : 'Reinstalling the download tools…')) return;
  await sleep(1500);
  for (;;) { await loadSystem(true); if (!sys?.downloader?.installing) break; await sleep(3000); }
}

// ---------- storage ----------
const PARTS = {
  files: ['Files', 'Everyone’s encrypted files', '#E8A33D'],
  thumbnails: ['Thumbnails', 'Photo previews cache', '#5fb3a1'],
  database: ['Database', 'Accounts and what every app keeps', '#5b9dff'],
  uploads_in_progress: ['Uploads in progress', 'Unfinished uploads, cleared after 24 h', '#d0806b'],
  backups: ['Backups', 'Scheduled backups, snapshots before upgrades, data replaced by a restore', '#868d9c'],
};
const check = { report: null, busy: false, details: false };

function renderStorage() {
  const s = sys;
  let disk = '<p class="muted">This system doesn’t report free disk space.</p>';
  if (s.disk) {
    const pct = (b) => (s.disk.total ? Math.min(100, (b / s.disk.total) * 100) : 0);
    const other = Math.max(0, s.disk.used - s.app_bytes);
    const freePct = s.disk.total ? Math.round((s.disk.free / s.disk.total) * 100) : 0;
    const total = s.app_bytes || 1;
    const parts = Object.entries(s.parts).map(([k, p]) => ({ k, p, share: (p.bytes / total) * 100 })).sort((a, b) => b.p.bytes - a.p.bytes);
    disk = `
      <div class="setting" style="align-items:flex-end">
        <div><p class="big-num num">${formatBytes(s.disk.free)}</p><p class="muted" style="font-size:13px;margin-top:6px">free of ${formatBytes(s.disk.total)} · <span class="chip ${freePct < 10 ? 'chip-danger' : freePct < 20 ? 'chip-accent' : 'chip-ok'}">${freePct}% free</span></p></div>
        <div class="muted" style="font-size:12.5px;text-align:right">AkulavBox ${formatBytes(s.app_bytes)}<br>Other ${formatBytes(other)}</div>
      </div>
      <div class="stack" role="img" aria-label="Disk: ${formatBytes(s.disk.free)} free"><span style="width:${pct(s.app_bytes)}%;background:rgb(var(--accent))"></span><span style="width:${pct(other)}%;background:rgb(var(--faint) / .6)"></span></div>
      ${freePct < 10 ? `<p class="alert" style="margin-top:12px">${icon('alert')}<span>The disk is almost full. Uploads stop when less than ${formatBytes(s.reserve_bytes)} is left.</span></p>` : ''}
      ${s.overcommitted > 0 ? `<p class="note" style="font-size:13px">Storage limits promise ${formatBytes(s.overcommitted)} more than the disk has free. That’s fine until people actually fill their space.</p>` : ''}
      <ul class="parts">${parts.map(({ k, p, share }) => {
        const [label, hint, color] = PARTS[k] || [k, '', '#868d9c'];
        return `<li><span class="dot" style="background:${color}"></span><div style="min-width:0"><b style="font-weight:550">${esc(label)}</b>
          <div class="meter" style="margin-top:5px"><span style="width:${Math.max(p.bytes ? 1.5 : 0, share)}%;background:${color}"></span></div>
          <small>${esc(hint)}${k !== 'database' && p.files ? ` · ${plural(p.files, 'file')}` : ''}</small></div><span class="num muted">${formatBytes(p.bytes)}</span></li>`;
      }).join('')}</ul>`;
  }
  $('storage').innerHTML = `
    <section class="panel sect">
      <div class="sect-head"><h2>${ic('hdd', 18)} Server disk</h2><span class="mono faint" style="font-size:12px;overflow-wrap:anywhere">${esc(s.storage_dir)}</span></div>
      ${disk}
    </section>
    <section class="panel sect" id="check">${checkHtml()}</section>`;
}

function checkHtml() {
  const r = check.report;
  const head = `<div class="sect-head"><h2>${ic('activity', 18)} Storage check</h2>
    <button class="btn btn-sm" data-check="run" ${check.busy ? 'disabled' : ''}>${icon(check.busy ? 'loader' : 'search', check.busy ? 'spin' : '')}${r ? 'Check again' : 'Check now'}</button></div>`;
  if (!r) return `${head}<p class="muted" style="font-size:13px">Compares the files on disk with the database. If “Files” above is much bigger than what accounts use, some files may belong to nothing: left over from crashes, older versions or deleted accounts. Nothing changes until you clean up.</p>`;
  const line = (bad, html) => `<li class="${bad ? 'bad' : 'good'}">${icon(bad ? 'alert' : 'check')}<span class="grow">${html}</span></li>`;
  const issues = r.orphans.length || r.missing.length || r.usage.length;
  return `${head}
    <dl class="kv" style="grid-template-columns:repeat(2,minmax(0,1fr))">
      <div><dt>On disk</dt><dd>${formatBytes(r.disk_bytes)} <span class="muted" style="font-weight:400">· ${plural(r.disk_files, 'file')}</span></dd></div>
      <div><dt>In the database</dt><dd>${formatBytes(r.db_bytes)} <span class="muted" style="font-weight:400">· ${plural(r.db_files, 'file')}</span></dd></div>
    </dl>
    <ul class="list" style="margin-top:12px">
      ${line(r.orphans.length, r.orphans.length ? `<b>${plural(r.orphans.length, 'file')}</b> (${formatBytes(r.orphan_bytes)}) ${r.orphans.length === 1 ? 'belongs' : 'belong'} to nothing. ${r.recoverable ? `${r.recoverable} can still be opened and will be put back in a “Recovered files” folder; the rest are encrypted without a key record and will be deleted.` : 'They’re encrypted without a key record, so they can’t be opened and will be deleted.'} <button class="btn btn-sm" data-check="details">${check.details ? 'Hide' : 'Details'}</button>` : 'Every file on disk belongs to an account.')}
      ${line(r.missing.length, r.missing.length ? `<b>${plural(r.missing.length, 'file')}</b> listed but missing on disk (${esc(r.missing.slice(0, 3).map((m) => m.filename).join(', '))}${r.missing.length > 3 ? '…' : ''}). They’ll be repaired if possible, otherwise removed from the lists.` : 'Every listed file is on disk.')}
      ${line(r.usage.length, r.usage.length ? `Storage used is off for ${esc(r.usage.map((u) => `${u.username} (${formatBytes(u.recorded)} → ${formatBytes(u.actual)})`).join(', '))}.` : 'Storage used is right for every account.')}
    </ul>
    ${check.details && r.orphans.length ? `<ul class="list mono" style="max-height:200px;overflow-y:auto;font-size:12px;border:1px solid rgb(var(--line));border-radius:10px;padding:0 12px">${r.orphans.slice(0, 200).map((o) => `<li><span class="grow">${esc(o.username || o.owner || '—')}/${esc(o.name)}</span><span class="side">${esc(o.reason)} · ${formatBytes(o.bytes)}</span></li>`).join('')}</ul>` : ''}
    ${issues ? `<div class="inline" style="margin-top:14px"><button class="btn btn-primary btn-sm" data-check="clean" ${check.busy ? 'disabled' : ''}>${icon('sparkles')}Clean up${r.orphan_bytes ? ` and free ${formatBytes(r.orphan_bytes)}` : ''}</button></div>` : ''}`;
}
const renderCheck = () => { if ($('check')) $('check').innerHTML = checkHtml(); };

async function runCheck() {
  check.busy = true; renderCheck();
  try { check.report = await api('/api/admin/storage-check'); } catch (e) { toast(e.message, 'error'); }
  check.busy = false; renderCheck();
}
async function cleanUp() {
  const r = check.report;
  const message = [r.orphans.length - r.recoverable > 0 && `${r.orphans.length - r.recoverable} unreadable file(s) are deleted for good.`, r.recoverable && `${r.recoverable} readable file(s) go to “Recovered files”.`,
    r.missing.length && `${r.missing.length} missing file(s) are repaired or removed from lists.`, r.usage.length && 'Storage used is recalculated.'].filter(Boolean).join(' ');
  if (!await dialog({ title: 'Clean up storage?', message: esc(message), confirm: 'Clean up', danger: true })) return;
  check.busy = true; renderCheck();
  const done = await attempt(() => api('/api/admin/storage-check/clean', { method: 'POST', body: {} }));
  check.busy = false;
  if (done) {
    toast([done.freed_bytes && `Freed ${formatBytes(done.freed_bytes)}`, done.recovered && `recovered ${done.recovered}`, (done.repaired + done.removed_rows) && `fixed ${done.repaired + done.removed_rows} listing(s)`, done.usage_fixed && `corrected ${done.usage_fixed} account(s)`].filter(Boolean).join(', ') || 'Nothing needed fixing');
    await loadSystem(true);
    await runCheck();
  } else renderCheck();
}

// ---------- backup & restore ----------
const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
let bk = null; // GET /api/admin/backup
let uploading = null; // { sent, size } while a restore file is being sent
let scheduleFilled = false;

function backupsSkeleton() {
  $('backups').innerHTML = `
    <p class="alert" id="bk-restored" hidden style="margin-bottom:16px"></p>
    <section class="panel sect">
      <div class="sect-head"><h2>${ic('download', 18)} Download a backup</h2><span class="muted" id="bk-estimate" style="font-size:13px"></span></div>
      <p class="lead">Everything in one encrypted file: accounts, passwords and what every app keeps (files, albums, playlists, documents, budgets, tasks).</p>
      <form class="inline" id="bk-export">
        <input class="input" type="password" name="passphrase" placeholder="Passphrase (8+ characters)" autocomplete="new-password" minlength="8" required aria-label="Backup passphrase">
        <button class="btn">${icon('download')}Download backup</button>
      </form>
      <p class="note">Keep the passphrase safe: without it the backup can’t be opened. Stored files are already encrypted, so they’re copied as they are; the database is compressed. It restores on any AkulavBox server, even one with a different MASTER_KEY.</p>
    </section>
    <section class="panel sect" id="bk-schedule-wrap" hidden>
      <div class="sect-head"><h2>${ic('clock', 18)} Scheduled backups</h2><span class="chip" id="bk-on"></span></div>
      <div id="bk-status"></div>
      <form id="bk-schedule" style="margin-top:12px">
        <label class="inline" style="font-size:13.5px;margin-bottom:12px"><input type="checkbox" name="enabled"> Back up automatically</label>
        <div class="form-row">
          <div><label class="label" for="sc-every">Every</label><select id="sc-every" name="every" class="input"><option value="daily">Day</option><option value="weekly">Week</option></select></div>
          <div id="sc-day-wrap"><label class="label" for="sc-day">On</label><select id="sc-day" name="weekday" class="input">${WEEKDAYS.map((d, i) => `<option value="${i}">${d}</option>`).join('')}</select></div>
          <div><label class="label" for="sc-hour">At</label><select id="sc-hour" name="hour" class="input">${Array.from({ length: 24 }, (_, h) => `<option value="${h}">${String(h).padStart(2, '0')}:00</option>`).join('')}</select></div>
          <div><label class="label" for="sc-keep">Keep</label><input id="sc-keep" name="keep" type="number" min="1" max="100" class="input" title="How many backups to keep; older ones are deleted"></div>
        </div>
        <div style="margin-top:10px"><label class="label" for="sc-dir">Folder on the server</label><input id="sc-dir" name="dir" class="input mono" autocomplete="off"></div>
        <div style="margin-top:10px"><label class="label" for="sc-pass">Passphrase</label><input id="sc-pass" name="passphrase" type="password" class="input" autocomplete="new-password">
          <p class="note" id="sc-pass-bad" hidden style="color:rgb(var(--danger))">The saved passphrase came from a server with another MASTER_KEY and can’t be read. Enter it again.</p></div>
        <div class="inline" style="margin-top:14px">
          <button class="btn btn-primary btn-sm" id="sc-save">${icon('check')}Save schedule</button>
          <button type="button" class="btn btn-sm" id="sc-run">${icon('play')}Back up now</button>
        </div>
        <p class="note">A folder on another drive (or a mounted network share) protects against a failing disk; the default is inside the storage folder. Missed times (the server was off) run once at the next start. They open like any backup, with this passphrase.</p>
      </form>
    </section>
    <section class="panel sect">
      <div class="sect-head"><h2>${ic('upload', 18)} Restore</h2></div>
      <div id="bk-restore"></div>
    </section>`;
}

async function loadBackups() {
  if (!$('bk-export')) backupsSkeleton();
  try { bk = await api('/api/admin/backup'); } catch (e) { toast(e.message, 'error'); return; }
  renderBackups();
  // a backup or a check that is running (started here, elsewhere or before a reload): keep it current
  clearTimeout(bkTimer);
  if (bk.schedule?.running || bk.import.running || bk.import.staging) bkTimer = setTimeout(loadBackups, 2000);
}
let bkTimer = null;

function renderBackups() {
  const r = bk.restored;
  $('bk-restored').hidden = !r;
  if (r) { $('bk-restored').className = 'alert'; $('bk-restored').innerHTML = `${icon('check')}<span>Restored the backup from ${esc(ago(r.created_at))}. The data it replaced is in <span class="mono">${esc(r.previous)}</span>.</span>`; }
  $('bk-estimate').textContent = bk.estimate ? `about ${formatBytes(bk.estimate.bytes)}` : '';
  renderSchedule();
  renderRestore();
}

function renderSchedule() {
  const sc = bk.schedule;
  $('bk-schedule-wrap').hidden = !sc;
  if (!sc) return;
  const on = $('bk-on');
  on.textContent = sc.enabled ? 'On' : 'Off';
  on.className = `chip ${sc.enabled ? 'chip-ok' : ''}`;
  const pct = sc.total ? Math.min(100, (sc.done / sc.total) * 100) : 0;
  const items = [];
  if (sc.running) items.push(`<li>${icon('loader', 'spin')}<span class="grow">Backing up… ${Math.round(pct)}%<div class="meter" style="margin-top:6px"><span style="width:${pct}%"></span></div></span></li>`);
  if (sc.enabled && sc.next_at && !sc.running) items.push(`<li>${icon('clock')}<span class="grow">Next: ${esc(when(sc.next_at))} <span class="faint">(${esc(sc.timezone)})</span></span></li>`);
  if (sc.last && !sc.last.ok) items.push(`<li class="bad" role="alert">${icon('alert')}<span class="grow">The backup ${esc(ago(sc.last.at))} failed: ${esc(sc.last.error)}</span></li>`);
  if (sc.last_ok) items.push(`<li class="good">${icon('check')}<span class="grow">Last backup ${esc(ago(sc.last_ok.at))}, ${formatBytes(sc.last_ok.bytes)}: <span class="mono" style="font-size:12px">${esc(sc.last_ok.file)}</span></span></li>`);
  else if (sc.enabled) items.push(`<li>${icon('info')}<span class="grow muted">No scheduled backup has run yet.</span></li>`);
  $('bk-status').innerHTML = items.length ? `<ul class="list">${items.join('')}</ul>` : '';

  const f = $('bk-schedule');
  // the form keeps what the admin is typing; only a first load (or a save) fills it
  if (!scheduleFilled) {
    scheduleFilled = true;
    f.enabled.checked = !!sc.enabled; f.every.value = sc.every; f.weekday.value = String(sc.weekday); f.hour.value = String(sc.hour); f.keep.value = sc.keep; f.dir.value = sc.dir || ''; f.passphrase.value = '';
  }
  f.dir.placeholder = sc.default_dir || '';
  f.passphrase.disabled = !!sc.passphrase_from_env;
  f.passphrase.placeholder = sc.passphrase_from_env ? 'Set by BACKUP_PASSPHRASE in .env' : sc.has_passphrase ? 'Saved. Type to change it' : 'Needed to open the backups (8+ characters)';
  $('sc-pass-bad').hidden = !sc.passphrase_unreadable;
  $('sc-day-wrap').hidden = f.every.value !== 'weekly';
  $('sc-run').disabled = !!sc.running || !sc.has_passphrase;
  $('sc-run').title = sc.has_passphrase ? 'Make a backup into the folder now' : 'Save a passphrase first';
}

// The restore box has four states; it's redrawn only when the state changes, so a picked file stays picked
let restoreMode = '';
function renderRestore() {
  const im = bk.import;
  const mode = im.pending ? 'pending' : im.running || uploading ? 'busy' : im.staging ? 'staging' : 'form';
  const box = $('bk-restore');
  if (mode === 'busy') {
    const pct = uploading ? (uploading.size ? (uploading.sent / uploading.size) * 100 : 0) : (im.total ? (im.done / im.total) * 100 : 0);
    box.innerHTML = `<p style="font-size:13px" class="inline">${icon('loader', 'spin')}${esc(uploading ? 'Uploading' : im.step || 'Checking')} ${Math.round(pct)}%</p><div class="meter" style="margin-top:8px"><span style="width:${pct}%"></span></div>`;
  } else if (mode !== restoreMode || mode === 'form') {
    if (mode === 'pending') {
      const p = im.pending;
      box.innerHTML = `<p style="font-size:13.5px">Ready to restore the backup from ${esc(ago(p.created_at))}: ${plural(p.users, 'account')}, ${plural(p.files || 0, 'file')}. It replaces <b>everything</b> on this server when AkulavBox restarts. Anything changed before then is lost.</p>
        ${p.failed ? `<p class="alert" style="margin-top:10px">${icon('alert')}<span>The restart ${esc(ago(p.failed.at))} couldn’t apply it, so this server still runs on its old data. ${esc(p.failed.error)}</span></p>` : ''}
        <div class="inline" style="margin-top:12px"><button class="btn btn-primary btn-sm" data-bk="restart">${icon('rotate')}Restart now</button><button class="btn btn-sm" data-bk="cancel">Cancel restore</button></div>
        <p class="note">“Restart now” stops the server. It starts again on its own under systemd, pm2, Docker or a similar service manager; otherwise start it again yourself.</p>`;
    } else if (mode === 'staging') {
      box.innerHTML = `<p class="inline" style="font-size:13px">${icon('loader', 'spin')}A backup is being unpacked from the command line. <button class="btn btn-sm" data-bk="poll">Refresh</button></p>`;
    } else if (mode !== restoreMode) {
      box.innerHTML = `<form id="bk-import" class="form-grid" style="max-width:none">
          <input type="file" name="file" accept=".akbx" class="input" style="height:auto;padding:6px 8px" aria-label="Backup file" required>
          <div class="inline"><input class="input" type="password" name="passphrase" placeholder="The backup’s passphrase" autocomplete="off" required aria-label="Passphrase of the backup"><button class="btn">${icon('upload')}Restore</button></div>
          <p class="alert" id="bk-error" hidden></p>
          <p class="note">Very large backups: copy the file to the server and run <span class="mono">node scripts/backup.js import &lt;file&gt;</span> instead.</p>
        </form>`;
    }
    if (mode === 'form') { const err = $('bk-error'); err.hidden = !im.error; if (im.error) err.innerHTML = `${icon('alert')}<span>${esc(im.error)}</span>`; }
  }
  restoreMode = mode;
}

function exportBackup(e) {
  e.preventDefault();
  const pass = e.target.passphrase.value;
  if (pass.length < 8) return toast('Use a passphrase of at least 8 characters.', 'error');
  // a real form post, so the browser streams the (possibly huge) file straight to disk
  const f = document.createElement('form');
  f.method = 'POST'; f.action = '/api/admin/backup/export'; f.style.display = 'none';
  for (const [k, v] of Object.entries({ token: session().token, passphrase: pass })) { const i = document.createElement('input'); i.type = 'hidden'; i.name = k; i.value = v; f.append(i); }
  document.body.append(f); f.submit(); f.remove();
  e.target.passphrase.value = '';
  toast('Preparing the backup. The download starts in a moment.');
}

async function saveSchedule(e) {
  e.preventDefault();
  const f = e.target;
  const body = { enabled: f.enabled.checked, every: f.every.value, weekday: Number(f.weekday.value), hour: Number(f.hour.value), keep: Number(f.keep.value), dir: f.dir.value.trim() };
  if (f.passphrase.value) body.passphrase = f.passphrase.value;
  $('sc-save').disabled = true;
  const s = await attempt(() => api('/api/admin/backup/schedule', { method: 'PUT', body }), body.enabled ? 'Scheduled backups are on' : 'Schedule saved');
  $('sc-save').disabled = false;
  if (s) { bk.schedule = s; scheduleFilled = false; renderSchedule(); }
}

let schedulePolling = false;
async function pollSchedule() {
  if (schedulePolling) return;
  schedulePolling = true;
  try { for (;;) { await loadBackups(); if (!bk?.schedule?.running) break; await sleep(2000); } } finally { schedulePolling = false; }
}
async function runNow() {
  if (!await attempt(() => api('/api/admin/backup/schedule/run', { method: 'POST' }))) return;
  await sleep(400);
  await pollSchedule();
  const last = bk?.schedule?.last;
  if (last?.ok) toast(`Backup saved (${formatBytes(last.bytes)})`);
  else if (last?.error) toast(last.error, 'error');
}

/** A random id. crypto.randomUUID only exists on https and localhost; a server opened by its LAN address is neither */
function randomId() {
  if (crypto.randomUUID) return crypto.randomUUID();
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (x) => x.toString(16).padStart(2, '0')).join('');
}
const local = {
  get: (k) => { try { return localStorage.getItem(k); } catch (e) { return null; } },
  set: (k, v) => { try { v == null ? localStorage.removeItem(k) : localStorage.setItem(k, v); } catch (e) { /* private mode */ } },
};
// The same file picked again (after a dropped connection, a reload or a failed check) keeps its upload
// id, so only the missing part is sent
const uploadKey = (f) => `akb-restore-upload:${f.name}:${f.size}:${f.lastModified}`;
const online = () => (navigator.onLine ? Promise.resolve() : new Promise((r) => addEventListener('online', r, { once: true })));

async function uploadBackup(file, id) {
  let chunk = 16 * 1024 * 1024, fails = 0, off = 0;
  try { off = Math.min((await api(`/api/admin/backup/upload?id=${encodeURIComponent(id)}`)).size || 0, file.size); } catch (e) { /* from the start */ }
  const progress = (n) => { uploading.sent = n; renderRestore(); };
  progress(off);
  while (off < file.size) {
    let status = 0, data = {};
    try {
      const res = await fetch(`/api/admin/backup/upload?id=${encodeURIComponent(id)}&offset=${off}`, { method: 'PUT', headers: { Authorization: `Bearer ${session()?.token}`, 'Content-Type': 'application/octet-stream' }, body: file.slice(off, off + chunk) });
      status = res.status; data = await res.json().catch(() => ({}));
    } catch (e) { /* network: retried below */ }
    if (status === 200) { off = data.size; progress(off); fails = 0; continue; }
    if (status === 409 && Number.isFinite(data.size)) { off = data.size; progress(off); continue; } // the server has less than we thought
    // a proxy with a small request limit (nginx allows 1 MB unless told otherwise): smaller pieces
    if (status === 413 && chunk > 256 * 1024) { chunk = Math.max(256 * 1024, chunk / 4); continue; }
    if (status === 413) throw new Error('A proxy in front of AkulavBox refuses the upload (413). Raise its request size limit (nginx: client_max_body_size) or copy the file to the server and use node scripts/backup.js import.');
    if (status === 401) throw new Error('Your session expired. Sign in again; the upload carries on where it stopped.');
    if ((status >= 400 && status < 500) || status === 507) throw new Error(data.error || `Upload failed (${status})`);
    if (++fails > 8) throw new Error(data.error || (status ? `Upload failed (${status})` : 'Lost the connection to the server. Try again; the upload carries on where it stopped.'));
    await online();
    await sleep(Math.min(30000, 1000 * 2 ** fails));
  }
}

async function pollImport() {
  for (;;) {
    await loadBackups();
    if (!bk || (!bk.import.running && !bk.import.staging)) break;
    await sleep(1500);
  }
  if (bk?.import.pending && !bk.import.pending.failed) toast('Backup checked. Restart to restore it.');
  else if (bk?.import.error) toast(bk.import.error, 'error');
}

async function importBackup(e) {
  e.preventDefault();
  const file = e.target.file.files[0];
  const passphrase = e.target.passphrase.value;
  if (!file || !passphrase) return;
  if (!await dialog({ title: 'Restore this backup?', danger: true, confirm: 'Upload and check',
    message: 'After it is uploaded and checked, AkulavBox replaces <b>all</b> accounts and data on this server with the backup’s at the next restart. The current data is moved to data/backups/.' })) return;
  const key = uploadKey(file);
  const id = local.get(key) || randomId();
  local.set(key, id);
  uploading = { sent: 0, size: file.size };
  bk.import.error = null;
  try {
    await uploadBackup(file, id);
    uploading = null;
    await api('/api/admin/backup/import', { method: 'POST', body: { id, passphrase } });
    await pollImport();
    // checked: the server dropped its copy, so a later restore of this file uploads again
    if (bk.import.pending) local.set(key, null);
  } catch (err) {
    uploading = null;
    bk.import.error = err.message;
    restoreMode = '';
    renderRestore();
    toast(err.message, 'error');
  }
}

async function cancelImport() {
  await attempt(() => api('/api/admin/backup/import', { method: 'DELETE' }), 'Restore cancelled');
  await loadBackups();
}

async function restartServer() {
  if (!await dialog({ title: 'Restart AkulavBox now?', confirm: 'Restart', danger: true, message: 'Everyone is disconnected for a moment. If no service manager restarts it, start the server again by hand.' })) return;
  if (!await attempt(() => api('/api/admin/restart', { method: 'POST' }))) return;
  toast('Restarting… this page reloads when AkulavBox is back.');
  // wait for the old process to go, then for a new one to answer (a big restore takes a while)
  await sleep(1500);
  for (let i = 0; i < 120; i++) {
    try { if ((await fetch('/api/health', { cache: 'no-store' })).ok) break; } catch (e) { /* still down */ }
    await sleep(1000);
  }
  location.reload();
}

// ---------- activity ----------
const ACTIONS = {
  'auth.login': ['Signed in', 'log-in'],
  'auth.login_failed': ['Sign-in failed', 'alert', 'danger'],
  'auth.locked': ['Sign-ins blocked', 'lock', 'danger'],
  'account.password_changed': ['Changed their password', 'key'],
  'account.password_change_failed': ['Password change refused', 'alert', 'danger'],
  'account.username_changed': ['Changed their username', 'pencil'],
  'account.signed_out_others': ['Signed out their other devices', 'logout'],
  'account.connector_created': ['Made an AI connector', 'plug'],
  'account.connector_changed': ['Changed an AI connector', 'plug'],
  'account.connector_revoked': ['Revoked an AI connector', 'plug'],
  'account.connector_authorized': ['Connected an AI app', 'plug'],
  'admin.user_created': ['Created account', 'user-plus'],
  'admin.user_deleted': ['Deleted account', 'trash', 'danger'],
  'admin.user_password_reset': ['Reset password of', 'key'],
  'admin.user_quota': ['Changed storage limit of', 'hdd'],
  'admin.user_role': ['Changed role of', 'shield'],
  'admin.user_renamed': ['Renamed', 'pencil'],
  'admin.user_signed_out': ['Signed out everywhere:', 'logout'],
  'share.created': ['Shared a public link to', 'link'],
  'share.removed': ['Stopped sharing', 'link'],
  'backup.exported': ['Downloaded a backup', 'download'],
  'backup.scheduled': ['Scheduled backup saved', 'database'],
  'backup.scheduled_failed': ['Scheduled backup failed', 'alert', 'danger'],
  'backup.schedule_changed': ['Changed the backup schedule', 'clock'],
  'backup.import_staged': ['Checked a backup to restore', 'upload'],
  'backup.import_failed': ['Backup import failed', 'alert', 'danger'],
  'backup.import_cancelled': ['Cancelled a restore', 'x'],
  'backup.restored': ['Restored a backup', 'database'],
  'backup.restore_failed': ['Restore couldn’t be applied', 'alert', 'danger'],
  'admin.storage_cleaned': ['Cleaned up storage', 'sparkles'],
  'admin.server_restart': ['Restarted the server', 'rotate'],
  // older entries, from before per-account apps and updates from GitHub were removed
  'admin.user_app': ['Changed app access of', 'grid'],
  'admin.app_defaults': ['Changed the app defaults', 'grid'],
  'admin.update_installed': ['Installed an update', 'download'],
  'admin.update_failed': ['Update failed', 'alert', 'danger'],
  'admin.update_rolled_back': ['Rolled back the update', 'rotate'],
};
const KINDS = [['', 'Everything'], ['change', 'Changes in apps'], ['ai', 'AI connectors'], ['signin', 'Sign-ins'], ['failed', 'Failures'], ['account', 'Accounts'], ['share', 'Sharing'], ['backup', 'Backups'], ['server', 'Server']];
const VERBS = { Added: 'plus', Deleted: 'trash', Changed: 'pencil', Trash: 'trash', Upload: 'upload', Move: 'arrow', Restore: 'rotate' };
// change.<app> and connector.<app>: the target is "App: Verb what", shown as it is
function meta(a) {
  if (ACTIONS[a.action]) return ACTIONS[a.action];
  if (a.action.startsWith('connector.')) { const failed = /\(failed\)$/.test(a.target || ''); return [failed ? 'AI tool failed:' : 'AI tool', 'plug', failed ? 'danger' : '']; }
  if (a.action.startsWith('change.')) return ['', VERBS[String(a.target || '').split(': ')[1]?.split(' ')[0]] || 'pencil'];
  return [a.action, 'info'];
}
const log = { items: [], next: null, busy: false, keep: 180 };

function activitySkeleton() {
  $('activity').innerHTML = `<section class="panel">
    <div class="card-head">
      <h2 class="inline">${ic('activity', 17)} Activity</h2>
      <select class="input" id="act-kind" style="width:auto;height:36px" aria-label="What to show">${KINDS.map(([v, l]) => `<option value="${v}">${l}</option>`).join('')}</select>
      <select class="input" id="act-user" style="width:auto;max-width:170px;height:36px" aria-label="Account"><option value="">All accounts</option></select>
      <input class="input search" id="act-q" type="search" placeholder="Name, file or IP" aria-label="Search activity" style="height:36px">
      <button class="icon-btn" id="act-refresh" title="Refresh" aria-label="Refresh activity">${icon('rotate')}</button>
    </div>
    <ul class="list" id="act-list" style="padding:0 18px"></ul>
    <div class="card-head" style="border-bottom:0;border-top:1px solid rgb(var(--line))"><span class="faint" style="flex:1;font-size:12px" id="act-keep"></span><button class="btn btn-sm" id="act-more" hidden>Show older</button></div>
  </section>`;
  fillUserFilter();
  $('act-kind').onchange = () => loadActivity();
  $('act-user').onchange = () => loadActivity();
  let t = null;
  $('act-q').oninput = () => { clearTimeout(t); t = setTimeout(() => loadActivity(), 300); };
  $('act-refresh').onclick = () => loadActivity();
  $('act-more').onclick = () => loadActivity(true);
}

function fillUserFilter() {
  const sel = $('act-user');
  if (!sel) return;
  const cur = sel.value;
  sel.innerHTML = `<option value="">All accounts</option>${users.map((u) => `<option value="${esc(u.id)}">${esc(u.username)}</option>`).join('')}`;
  sel.value = cur;
}

async function loadActivity(more = false) {
  if (!$('act-list')) activitySkeleton();
  log.busy = true; $('act-refresh').disabled = true;
  const p = new URLSearchParams({ limit: '60' });
  for (const [k, id] of [['kind', 'act-kind'], ['user', 'act-user'], ['q', 'act-q']]) { const v = $(id).value.trim(); if (v) p.set(k, v); }
  if (more && log.next) p.set('before', String(log.next));
  try {
    const r = await api(`/api/admin/activity?${p}`);
    log.items = more ? [...log.items, ...r.items] : r.items;
    log.next = r.next; log.keep = r.keep_days || log.keep;
  } catch (e) { toast(e.message, 'error'); }
  log.busy = false; $('act-refresh').disabled = false;
  const filtered = p.has('kind') || p.has('user') || p.has('q');
  $('act-list').innerHTML = log.items.map((a) => {
    const [label, ico, tone] = meta(a);
    return `<li class="${tone === 'danger' ? 'bad' : ''}">${icon(ico)}<div class="grow">
        <p><b style="font-weight:600">${esc(a.username || 'AkulavBox')}</b> ${esc(label)}${a.target ? ` <b style="font-weight:550">${esc(a.target)}</b>` : ''}</p>
        ${a.detail || a.via ? `<p class="muted" style="font-size:12px" title="${esc(a.detail || '')}">${a.via ? `<span class="badge">${icon('plug')}${esc(a.via)}</span>` : ''}${esc(a.detail || '')}</p>` : ''}
      </div><div class="side"><p title="${esc(new Date(a.at).toLocaleString())}">${esc(ago(a.at))}</p>${a.ip ? `<p class="mono faint" style="font-size:11px">${esc(a.ip)}</p>` : ''}</div></li>`;
  }).join('') || `<li class="empty" style="display:block">Nothing recorded${filtered ? ' that matches' : ' yet'}.</li>`;
  $('act-keep').textContent = `Kept for ${log.keep} days.`;
  $('act-more').hidden = !log.next;
}

// ---------- start ----------
async function main() {
  const s = session();
  if (!s) return toLogin('/settings');
  if (s.role !== 'admin') { location.replace('/'); return; }
  me = s;
  $('lockup').innerHTML = lockup(30);
  $('chip').innerHTML = `${icon('server')}Server`;
  accountMenu($('account'), me);
  $('refresh').innerHTML = `${icon('rotate')}Refresh`;
  try { await loadSystem(false); } catch (e) { /* toasted */ }
  if (!sys) { $('boot').textContent = 'Couldn’t load the server settings.'; return; }
  $('boot').remove();
  $('page').hidden = false;
  $('footer').innerHTML = madeBy(sys.version);

  for (const b of document.querySelectorAll('[data-tab]')) b.onclick = () => { history.replaceState(null, '', `#${b.dataset.tab}`); show(b.dataset.tab); };
  addEventListener('hashchange', () => show(location.hash.slice(1)));
  $('refresh').onclick = async () => {
    await loadSystem(true);
    if (loaded.has('backups')) await loadBackups();
    if (loaded.has('activity')) await loadActivity();
    toast('Refreshed');
  };

  $('dashboard').addEventListener('click', (e) => { const b = e.target.closest('[data-tool]'); if (b) toolAction(b.dataset.tool); });
  $('storage').addEventListener('click', (e) => {
    const b = e.target.closest('[data-check]');
    if (!b || b.disabled) return;
    if (b.dataset.check === 'run') runCheck();
    else if (b.dataset.check === 'clean') cleanUp();
    else { check.details = !check.details; renderCheck(); }
  });
  backupsSkeleton();
  $('bk-export').onsubmit = exportBackup;
  $('bk-schedule').onsubmit = saveSchedule;
  $('sc-every').onchange = () => { $('sc-day-wrap').hidden = $('sc-every').value !== 'weekly'; };
  $('sc-run').onclick = runNow;
  $('backups').addEventListener('submit', (e) => { if (e.target.id === 'bk-import') importBackup(e); });
  $('backups').addEventListener('click', (e) => {
    const b = e.target.closest('[data-bk]');
    if (!b) return;
    ({ restart: restartServer, cancel: cancelImport, poll: pollImport })[b.dataset.bk]();
  });

  // old links (#/admin/storage from Trove) and the tab in the address
  show(location.hash.replace(/^#\/?(admin\/)?/, ''));
}

main();
