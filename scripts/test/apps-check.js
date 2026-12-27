// The apps around AkulavBox in `npm run check`: one sign-in (the shared cookie), the launcher,
// the Admin console, Tick in its own folder, and the one storage space every account has.
// Called from scripts/check.js with its helpers; it runs against the same throwaway server.

const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const cookieFrom = (res) => (res.headers.getSetCookie?.() || []).map((c) => c.split(';')[0]).find((c) => c.startsWith('akb_session='));

module.exports = async function appsCheck({ api, ok, base, tmp, login, adminToken }) {
  const B = base();
  const get = (p, { cookie, headers = {}, redirect = 'manual', method = 'GET', body } = {}) =>
    fetch(B + p, { method, redirect, body, headers: { ...(cookie ? { Cookie: cookie } : {}), ...headers } });
  const json = async (r) => { try { return await r.json(); } catch (e) { return null; } };

  console.log('\nOne sign-in for every app');
  const setCookie = (login.headers.getSetCookie?.() || []).find((c) => c.startsWith('akb_session=')) || '';
  ok(/HttpOnly/i.test(setCookie) && /SameSite=Lax/i.test(setCookie) && /Path=\//.test(setCookie), 'signing in also sets the shared HttpOnly cookie', setCookie);
  const jar = cookieFrom(login);

  for (const [p, what] of [['/', 'the app launcher'], ['/login', 'the sign-in page'], ['/admin', 'the Admin console page'], ['/settings', 'the Server settings page'], ['/profile', 'the Profile page'], ['/connect', 'the AI connectors page'], ['/box/', 'Trove at /box/']]) {
    const r = await get(p);
    ok(r.status === 200 && /text\/html/.test(r.headers.get('content-type') || ''), `serves ${what}`, String(r.status));
  }
  // password managers (Bitwarden) and browsers look for these on the site's root
  const icons = [['/favicon.ico', /icon/], ['/favicon-32x32.png', /png/], ['/apple-touch-icon.png', /png/], ['/apple-touch-icon-precomposed.png', /png/], ['/icon-192.png', /png/], ['/favicon.svg', /svg/], ['/trove.ico', /icon/], ['/tasks/favicon.ico', /icon/]];
  const badIcons = [];
  for (const [p, type] of icons) { const r = await get(p); if (r.status !== 200 || !type.test(r.headers.get('content-type') || '')) badIcons.push(`${p} ${r.status}`); }
  ok(!badIcons.length, 'the site’s icons are served as images (Bitwarden finds them)', badIcons.join(', '));
  const rootHtml = await (await get('/')).text();
  ok(/<link rel="icon" href="\/favicon\.ico"/.test(rootHtml) && /apple-touch-icon/.test(rootHtml), 'the launcher links its PNG and ICO icons');
  // the hub's modules come from a versioned path, so a phone never mixes an old cached module with a new one
  const homeJs = /src="(\/hub\/~[\w-]+\/home\.js)"/.exec(rootHtml)?.[1];
  const homeRes = homeJs && await get(homeJs);
  ok(homeRes?.status === 200 && /immutable/.test(homeRes.headers.get('cache-control') || '') && /\/hub\/~[\w-]+\/hub\.css/.test(rootHtml), 'the launcher’s scripts and styles carry a revision and are cached for good', homeJs);
  ok((await get('/hub/~nope/../../package.json')).status === 404 && (await get('/hub/home.js')).status === 200, 'the versioned path can’t leave hub/, and the plain one still works');
  // every app's page is versioned the same way, and so are the absolute imports inside its scripts
  const trovePage = await (await get('/box/')).text();
  const troveApp = /src="(\/box\/~[\w-]+\/app\.js)"/.exec(trovePage)?.[1];
  const troveJs = troveApp && await get(troveApp, { headers: { 'Accept-Encoding': 'gzip' } });
  ok(troveJs?.status === 200 && /immutable/.test(troveJs.headers.get('cache-control') || '') && /"vue": "\/hub\/vendor\/~[\w-]+\/vue\.js"/.test(trovePage), 'Trove’s page: its modules and Vue versioned and cached for good', troveApp);
  const tasksHtml = await (await get('/tasks/', { cookie: jar })).text();
  const tasksApp = /src="(\/tasks\/~[\w-]+\/app\.js)"/.exec(tasksHtml)?.[1];
  const tasksJs = tasksApp && await (await get(tasksApp)).text();
  ok(tasksJs && /from '\/tasks\/~[\w-]+\/js\/store\.js'|from '\.\/js\/store\.js'/.test(tasksJs) && /from '\/hub\/[^']*vue\/ui\.js'/.test(tasksJs), 'Tick’s scripts are served with their imports intact', tasksApp);
  ok((await get(tasksApp.replace(/~[\w-]+/, '~old'))).headers.get('cache-control') === 'no-cache', 'an old revision still gets the current file, uncached');
  ok((await get('/box/~x/../../.env')).status === 404 && (await get('/hub/~x/%2e%2e/%2e%2e/.env')).status === 404, 'versioned paths stay inside their folders');
  // Trove's tables live in their own database (5.1)
  const { DatabaseSync: DS } = require('node:sqlite');
  const mainDb = new DS(path.join(tmp, 'akulavbox.db'), { readOnly: true });
  const inMain = mainDb.prepare("SELECT COUNT(*) AS n FROM sqlite_master WHERE type = 'table' AND name IN ('files', 'folders', 'albums', 'media_meta')").get().n;
  mainDb.close();
  ok(inMain === 0 && fs.existsSync(path.join(tmp, 'box', 'trove.db')), 'Trove keeps its tables in box/trove.db, not in akulavbox.db');
  const cat = await json(await get('/api/apps/catalog'));
  ok(cat?.name === 'AkulavBox' && cat.apps.map((a) => a.name).join() === 'Trove,Tick', 'the sign-in page reads the app names from the server', JSON.stringify(cat?.apps?.map((a) => a.name)));
  const vz = await get('/hub/vendor/vue.js', { headers: { 'Accept-Encoding': 'gzip' } });
  ok(vz.status === 200 && vz.headers.get('etag') && (await get('/hub/vendor/vue.js', { headers: { 'If-None-Match': vz.headers.get('etag') } })).status === 304, 'Vue is served with an ETag (a reload costs a 304)');
  ok((await get('/box')).headers.get('location') === '/box/', '/box goes to /box/');
  ok((await get('/somewhere-else')).status === 404, 'unknown pages get a 404 page');
  const tasksAnon = await get('/tasks/');
  ok(tasksAnon.status === 302 && tasksAnon.headers.get('location') === '/login?next=%2Ftasks%2F', 'signed-out visitors are sent to the shared sign-in page', `${tasksAnon.status} ${tasksAnon.headers.get('location')}`);
  ok((await get('/api/directory', { cookie: jar })).status === 401, 'AkulavBox’s API doesn’t accept the cookie (no CSRF there)');

  // header token ↔ cookie
  const sync = await fetch(`${B}/api/session`, { method: 'POST', headers: { Authorization: `Bearer ${adminToken}` } });
  ok(sync.status === 200 && cookieFrom(sync), 'the launcher turns the stored token into the cookie (sessions from before 4.0 carry over)');
  const resume = await get('/api/session/resume', { cookie: jar, method: 'POST' });
  const resumed = await json(resume);
  ok(resume.status === 200 && resumed?.token && resumed.username === 'admin', 'a page with only the cookie gets its token back');
  ok((await get('/api/session/resume', { cookie: jar, method: 'POST', headers: { Origin: 'https://evil.example' } })).status === 403, 'other sites can’t exchange the cookie for a token');

  // the shared account menu (hub/account.js): who is signed in, and the AkulavBox profile picture
  ok((await get('/api/session/me')).status === 401, 'the account menu needs the cookie');
  const meBefore = await json(await get('/api/session/me', { cookie: jar }));
  ok(meBefore?.username === 'admin' && meBefore.role === 'admin' && meBefore.avatar === null, 'the account menu learns who is signed in (no picture yet)');
  ok((await get('/api/session/avatar', { cookie: jar })).status === 404, 'no picture: 404');
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64');
  await api('/api/user/profile', { method: 'PATCH', body: { profile_image: `data:image/png;base64,${png.toString('base64')}` } });
  const meAfter = await json(await get('/api/session/me', { cookie: jar }));
  ok(/^\/api\/session\/avatar\?v=[0-9a-f]{12}$/.test(meAfter?.avatar || ''), 'with a profile picture, it gets a versioned URL', meAfter?.avatar);
  const pic = await get(meAfter.avatar, { cookie: jar });
  ok(pic.status === 200 && pic.headers.get('content-type') === 'image/png' && Buffer.from(await pic.arrayBuffer()).equals(png) && /immutable/.test(pic.headers.get('cache-control') || ''), 'every app shows the same picture (served as the image, cached until it changes)');
  ok((await get(meAfter.avatar)).status === 401, 'the picture needs the cookie too');
  await api('/api/user/profile', { method: 'PATCH', body: { profile_image: null } });
  ok((await json(await get('/api/session/me', { cookie: jar })))?.avatar === null, 'removing the picture removes it everywhere');
  for (const page of ['/hub/account.js', '/hub/account.css', '/hub/theme.js']) ok((await get(page)).status === 200, `serves ${page}`);
  const apps = await api('/api/apps');
  const expected = ['box', 'tasks'];
  ok(apps.status === 200 && apps.data.apps.length === 2 && expected.every((id) => apps.data.apps.some((a) => a.id === id && a.available)), 'the launcher lists both apps, each running', JSON.stringify(apps.data?.apps?.map((a) => [a.id, a.available, a.problem])));
  // Koma Shelf was removed in 6.0: its address is gone
  ok((await get('/manga/', { cookie: jar })).status === 404, 'Koma Shelf is gone (/manga/ is a 404)');
  ok((await get('/ironveil/', { cookie: jar })).status === 404 && (await get('/wickwright/', { cookie: jar })).status === 404, 'the games are gone (/ironveil/ and /wickwright/ are 404s)');
  // e-Management and Purse were removed in 11.0
  ok((await get('/docs/', { cookie: jar })).status === 404 && (await get('/budget/', { cookie: jar })).status === 404 && (await get('/docs/api/me', { cookie: jar })).status === 404, 'e-Management and Purse are gone (/docs/ and /budget/ are 404s)');

  // Tailwind is compiled ahead of time (build-css): pages link a stylesheet instead of the browser build
  console.log('\nPages and styles');
  const troveHtml = await (await get('/box/')).text();
  const troveTw = troveHtml.match(/href="(\/box\/~[\w-]+\/tailwind\.css)"/)?.[1];
  const tw = troveTw ? await get(troveTw) : null;
  const twText = tw ? await tw.text() : '';
  ok(tw?.status === 200 && !/tailwind\.js|text\/tailwindcss|cdn\.tailwindcss\.com/.test(troveHtml) && /immutable/.test(tw.headers.get('cache-control') || '') && /\.bg-surface\b/.test(twText),
    `Trove links its compiled stylesheet, cached for good (${Math.round(twText.length / 1024)} KB)`);
  const vueRes = await get('/hub/vendor/vue.js');
  ok(/javascript/.test(vueRes.headers.get('content-type') || ''), 'Vue is served as JavaScript');

  // --- Tasks ---
  console.log('\nTasks (/tasks)');
  const T = (p, { method = 'GET', body, cookie = jar, csrf = true } = {}) =>
    get(`/tasks/api${p}`, { cookie, method, body: body === undefined ? undefined : JSON.stringify(body), headers: { ...(body !== undefined ? { 'Content-Type': 'application/json' } : {}), ...(csrf ? { 'X-Requested-With': 'tasks' } : {}) } });
  const boot = await json(await T('/bootstrap'));
  ok(boot?.user?.username === 'admin' && Array.isArray(boot.tasks) && boot.prefs?.weekStart === 1, 'signed in through the shared cookie; it starts empty, with default preferences');
  ok((await T('/tasks', { method: 'POST', body: { title: 'x' }, csrf: false })).status === 403, 'changes without the CSRF header are refused');
  ok((await T('/tasks', { method: 'POST', body: { title: '   ' } })).status === 400, 'a task needs a title');
  const tlist = (await json(await T('/lists', { method: 'POST', body: { name: 'Check list', color: '#3b82f6', icon: 'briefcase' } })))?.list;
  ok(tlist?.id && tlist.name === 'Check list', 'make a list');
  ok((await T('/lists', { method: 'POST', body: { name: 'Bad', color: 'red' } })).status === 400, 'a list colour must be #rrggbb');
  const tnew = await T('/tasks', { method: 'POST', body: { title: 'Check task', listId: tlist.id, dueDate: '2026-11-20', dueTime: '09:30', priority: 3, tags: ['#Work', 'work', 'home'], checklist: [{ text: 'one' }, { text: 'two', done: true }], repeat: { every: 1, unit: 'week', weekdays: [1, 2, 3, 4, 5] } } });
  const ttask = (await json(tnew))?.task;
  ok(tnew.status === 201 && ttask.tags.join() === 'home,Work' && ttask.checklist.length === 2 && ttask.checklist[1].done && ttask.repeat.weekdays.length === 5, 'add a task with tags (no duplicates), a checklist and a repeat', JSON.stringify(ttask));
  ok(fs.existsSync(path.join(tmp, 'tasks', 'tasks.db')), 'its database lives in tasks/ of the data folder');
  ok((await T('/tasks', { method: 'POST', body: { title: 'x', listId: 999999 } })).status === 400, 'a task can’t go into a list that doesn’t exist');
  ok((await T('/tasks', { method: 'POST', body: { title: 'x', dueDate: '2026-13-40' } })).status === 400, 'a wrong date is refused');
  // ticking a repeating task makes the next one (Friday → Monday for weekdays), Undo takes it back
  const tdone = await json(await T(`/tasks/${ttask.id}`, { method: 'PATCH', body: { status: 'done', today: '2026-11-20' } }));
  ok(tdone?.task?.status === 'done' && tdone.task.completedAt && tdone.next?.dueDate === '2026-11-23' && tdone.next.status === 'todo' && tdone.next.checklist.every((i) => !i.done) && tdone.next.tags.length === 2, 'ticking a repeating task makes the next one, with its checklist unticked', JSON.stringify(tdone?.next));
  const tundo = await json(await T(`/tasks/${ttask.id}`, { method: 'PATCH', body: { status: 'todo', undoNext: tdone.next.id } }));
  const openNow = (await json(await T('/tasks'))).tasks;
  ok(tundo?.task?.status === 'todo' && !tundo.task.completedAt && !openNow.some((t) => t.id === tdone.next.id), 'Undo reopens it and takes the next one back');
  const second = (await json(await T('/tasks', { method: 'POST', body: { title: 'Second', listId: tlist.id } }))).task;
  await T('/tasks/reorder', { method: 'POST', body: { ids: [ttask.id, second.id] } });
  const order = (await json(await T('/tasks'))).tasks.filter((t) => t.listId === tlist.id).sort((a, b) => a.position - b.position).map((t) => t.id);
  ok(order.join() === `${ttask.id},${second.id}`, 'tasks keep the order they were dragged into');
  ok((await json(await T(`/tags/${encodeURIComponent('home')}`, { method: 'PATCH', body: { name: 'house' } })))?.changed === 1 && (await json(await T(`/tasks/${ttask.id}`))).task.tags.includes('house'), 'rename a tag on every task');
  ok((await json(await T('/prefs', { method: 'PATCH', body: { weekStart: 0, sort: 'due' } }))).prefs.sort === 'due' && (await T('/prefs', { method: 'PATCH', body: { sort: 'nope' } })).status === 400, 'save preferences (and refuse unknown ones)');
  // groups of lists
  const list2 = (await json(await T('/lists', { method: 'POST', body: { name: 'Second list' } }))).list;
  const madeGroup = await T('/groups', { method: 'POST', body: { name: 'Home', listIds: [tlist.id, list2.id] } });
  const tgroup = (await json(madeGroup))?.group;
  const groupsNow = async () => { const d = await json(await T('/lists')); return `${d.groups.map((g) => g.name).join()}|${d.lists.map((l) => l.groupId === tgroup.id).join()}`; };
  ok(madeGroup.status === 201 && tgroup?.name === 'Home' && (await groupsNow()) === 'Home|true,true' && (await json(await T('/bootstrap'))).groups?.length === 1, 'put two lists in a group');
  ok((await T('/groups', { method: 'POST', body: { name: ' ' } })).status === 400 && (await T(`/groups/${tgroup.id}`, { method: 'PATCH', body: { name: 'Lost', listIds: [999999] } })).status === 400 && (await groupsNow()) === 'Home|true,true', 'a group needs a name and lists that exist; a refused change changes nothing');
  await T(`/lists/${list2.id}`, { method: 'PATCH', body: { groupId: null } });
  ok((await groupsNow()) === 'Home|true,false' && (await T(`/lists/${list2.id}`, { method: 'PATCH', body: { groupId: 999999 } })).status === 400, 'move a list out of its group');
  const group2 = (await json(await T('/groups', { method: 'POST', body: { name: 'Work' } }))).group;
  await T('/groups/reorder', { method: 'POST', body: { ids: [group2.id, tgroup.id] } });
  ok((await groupsNow()) === 'Work,Home|true,false', 'groups keep the order they were dragged into');
  await T(`/groups/${group2.id}`, { method: 'DELETE' });
  ok((await T(`/groups/${tgroup.id}`, { method: 'DELETE' })).status === 200 && (await groupsNow()) === '|false,false' && (await json(await T(`/tasks/${ttask.id}`))).task.listId === tlist.id, 'deleting a group keeps its lists and their tasks');
  await T(`/lists/${list2.id}`, { method: 'DELETE' });
  await T(`/lists/${tlist.id}`, { method: 'DELETE' });
  const afterDel = (await json(await T('/tasks'))).tasks;
  ok(afterDel.filter((t) => [ttask.id, second.id].includes(t.id)).every((t) => t.listId === null), 'deleting a list keeps its tasks, in the Inbox');
  const other = (await json(await T('/tasks', { method: 'POST', body: { title: 'Mine only' } }))).task;
  const tdoneList = await json(await T('/tasks/done'));
  ok(tdoneList?.total >= 0 && Array.isArray(tdoneList.items), 'done tasks are listed page by page');
  const tpage = await get('/tasks/', { cookie: jar });
  const tpageText = await tpage.text();
  ok(tpage.status === 200 && /src="\/tasks\/~[\w-]+\/app\.js"/.test(tpageText) && (await get('/tasks/list/5', { cookie: jar })).status === 200, 'serves the page, also for its deep links');
  const tlinked = [...tpageText.matchAll(/(?:src|href)="(\/(?:tasks|hub)\/[^"]+)"/g)].map((m) => m[1]);
  const tmissing = [];
  for (const u of tlinked) if ((await get(u, { cookie: jar })).status !== 200) tmissing.push(u);
  ok(tlinked.length > 20 && !tmissing.length, `the page's ${tlinked.length} files are served`, tmissing.join(', '));
  const ttw = tpageText.match(/href="(\/tasks\/~[\w-]+\/tailwind\.css)"/)?.[1];
  const ttwText = ttw ? await (await get(ttw)).text() : '';
  ok(ttw && !/text\/tailwindcss/.test(tpageText) && /\.bg-surface\b/.test(ttwText) && /\.lg\\:/.test(ttwText), 'Tick links its compiled stylesheet, with the page’s classes');
  ok((await get('/tasks/index.html')).status !== 200, 'index.html is not served past the sign-in check');
  ok((await get('/tasks/api/nope', { cookie: jar })).status === 404, 'unknown API paths are a JSON 404');
  ok((await get('/tasks/')).status === 302, 'signed-out visitors go to the sign-in page');
  const tsummary = (await api('/api/apps')).data.apps.find((a) => a.id === 'tasks');
  ok(/open task/.test(tsummary?.summary || ''), 'the launcher says how many tasks are open', tsummary?.summary);

  // --- Admin console ---
  console.log('\nAdmin console');
  ok((await api('/api/admin/site-icon')).status === 404, 'the site icon check is gone');
  ok((await api('/api/admin/apps/defaults', { method: 'PUT', body: { tasks: { enabled: false } } })).status === 404, 'and so are per-app defaults');
  const mk = await api('/api/admin/users', { method: 'POST', body: { username: 'appuser', password: 'apppass123', apps: { tasks: { enabled: false } } } });
  ok(mk.status === 200, 'create an account (old per-app choices are ignored)');
  const ul = await fetch(`${B}/api/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'appuser', password: 'apppass123' }) });
  const ujar = cookieFrom(ul);
  const utoken = (await json(ul))?.token;
  const uapps = await json(await fetch(`${B}/api/apps`, { headers: { Authorization: `Bearer ${utoken}` } }));
  ok(uapps?.apps?.length === 2 && uapps.apps.every((a) => a.enabled), 'the launcher shows every app to every account');
  ok((await get('/tasks/api/bootstrap', { cookie: ujar })).status === 200, 'every app lets the account in');
  ok((await fetch(`${B}/api/admin/console`, { headers: { Authorization: `Bearer ${utoken}` } })).status === 403, 'the console API is for admins only');
  const con = await api('/api/admin/console');
  const row = con.data?.users?.find((u) => u.username === 'appuser');
  ok(con.status === 200 && row && 'tasks' in row.apps && !('enabled' in row.apps.tasks) && con.data.apps.length === 2 && !('defaults' in con.data), 'the console lists every account with what it keeps in each app', JSON.stringify(row?.apps));
  ok((await api(`/api/admin/users/${row.id}/apps/tasks`, { method: 'PATCH', body: { quota_bytes: 1000 } })).status === 404, 'per-app limits are gone');
  await api(`/api/admin/users/${row.id}/quota`, { method: 'PATCH', body: { quota: 5 * 1024 ** 3 } });

  // one storage space per account: Trove's files count in it, and a full space refuses more
  console.log('\nOne storage space per account');
  const tUpload = (id, size) => {
    const f = new FormData();
    for (const [k, v] of Object.entries({ upload_id: id, chunk_index: '0', total_chunks: '1', total_size: String(size), offset: '0' })) f.append(k, v);
    f.append('file', new Blob([crypto.randomBytes(size)]), `${id}.bin`);
    return fetch(`${B}/api/files/upload`, { method: 'POST', body: f, headers: { Authorization: `Bearer ${utoken}` } });
  };
  ok((await tUpload('spacecheck0', 3000)).status === 200, 'store a file in Trove');
  const sp = (await json(await fetch(`${B}/api/apps`, { headers: { Authorization: `Bearer ${utoken}` } })))?.space;
  ok(sp && sp.used_bytes === 3000 && sp.apps.some((a) => a.id === 'box' && a.name === 'Trove' && a.bytes === 3000) && !sp.apps.some((a) => a.id === 'tasks'), 'the launcher shows the space (Tick keeps no files)', JSON.stringify(sp));
  ok((await json(await fetch(`${B}/api/user/profile`, { headers: { Authorization: `Bearer ${utoken}` } })))?.used_bytes === 3000, 'Trove’s profile counts it');
  await api(`/api/admin/users/${row.id}/quota`, { method: 'PATCH', body: { quota: 3100 } });
  const tOver = await tUpload('spacecheck1', 500);
  ok(tOver.status === 400 && /quota/i.test((await json(tOver))?.error || ''), 'a file past the account’s storage is refused', String(tOver.status));
  const conRow = (await api('/api/admin/console')).data.users.find((u) => u.id === row.id);
  ok(conRow?.space?.used_bytes === 3000 && conRow.space.quota_bytes === 3100, 'the Admin console shows the account’s whole space', JSON.stringify(conRow?.space));
  await api(`/api/admin/users/${row.id}/quota`, { method: 'PATCH', body: { quota: 5 * 1024 ** 3 } });
  const utask = await T('/tasks', { method: 'POST', body: { title: 'Their task' }, cookie: ujar });
  ok(utask.status === 201 && !(await json(await T('/tasks'))).tasks.some((t) => t.title === 'Their task'), 'one account doesn’t see another’s tasks');

  ok((await api(`/api/admin/users/${row.id}/signout`, { method: 'POST' })).status === 200 && (await get('/tasks/api/bootstrap', { cookie: ujar })).status === 401, '“Sign out everywhere” ends the cookie too');
  const del = await api(`/api/admin/users/${row.id}`, { method: 'DELETE' });
  const { DatabaseSync } = require('node:sqlite');
  const uFiles = path.join(tmp, 'box', 'users', row.id);
  const tdb = new DatabaseSync(path.join(tmp, 'tasks', 'tasks.db'), { readOnly: true });
  const tleft = tdb.prepare('SELECT COUNT(*) AS n FROM tasks WHERE user_id = ?').get(row.id).n;
  tdb.close();
  ok(del.status === 200 && !fs.existsSync(uFiles) && tleft === 0, 'deleting an account removes its data in every app');
  return { jar, taskTitle: other?.title };
};
