require('./helpers');
const test = require('node:test');
const assert = require('node:assert/strict');
const db = require('../src/core/db');
const apps = require('../src/core/apps');

const user = (id, quota = 1000) => db.prepare("INSERT INTO users (id, username, password_hash, role, quota_bytes, created_at) VALUES (?, ?, 'x', 'user', ?, datetime('now'))").run(id, id, quota);

test('every account can use every app; unknown accounts and apps can’t', () => {
  user('a1');
  for (const a of apps.APPS) assert.equal(apps.canUse('a1', a.id), true);
  assert.equal(apps.canUse('nobody', 'box'), false);
  assert.equal(apps.canUse('a1', 'nope'), false);
  assert.equal(apps.canUse(null, 'tasks'), false);
});

test('hooks: usage, room left (the account’s space only), the launcher list, delete-user', () => {
  user('a5', 500);
  const deleted = [];
  apps.register('documents', { usage: () => 400, summary: () => '3 documente', deleteUser: (id) => deleted.push(id) });
  assert.equal(apps.usage('a5', 'documents'), 400);
  assert.equal(apps.hasRoom('a5', 'documents', 100), true);
  assert.equal(apps.hasRoom('a5', 'documents', 101), false);
  assert.equal(apps.hasRoom('a5', 'box', 101), false, 'Trove shares the same space');
  const list = apps.forUser({ id: 'a5' });
  assert.equal(list.length, apps.APPS.length);
  const docs = list.find((a) => a.id === 'documents');
  assert.ok(docs.available && docs.used_bytes === 400 && docs.summary === '3 documente' && !('limit_bytes' in docs));
  apps.deleteUser('a5');
  assert.deepEqual(deleted, ['a5']);
});

test('an app that failed keeps its data hooks but is not offered', () => {
  user('a6');
  apps.failed('tasks', 'no database', { usage: () => 7, deleteUser: () => {} });
  assert.equal(apps.status('tasks'), 'failed');
  assert.equal(apps.usage('a6', 'tasks'), 7);
  const broken = apps.forUser({ id: 'a6' }).find((a) => a.id === 'tasks');
  assert.equal(broken.available, false);
  assert.equal(broken.problem, 'no database');
});

test('a removed app (Koma Shelf, the games) is unknown', () => {
  user('a7');
  for (const id of ['manga', 'ironveil', 'wickwright']) assert.equal(apps.canUse('a7', id), false);
});

test('the old per-account app table is gone after the migrations', () => {
  assert.equal(db.prepare("SELECT COUNT(*) AS n FROM sqlite_master WHERE name = 'user_apps'").get().n, 0);
});
