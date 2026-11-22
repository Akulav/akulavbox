// Wickwright's rules (apps/wickwright/public/js/engine/): fights, the map, rewards and whole descents,
// played by a simple bot over many seeds. No server, no page.
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const ENGINE = path.join(__dirname, '..', 'apps', 'wickwright', 'public', 'js');
const load = (p) => import(pathToFileURL(path.join(ENGINE, p)).href);

let combat, run, meta, map, cards, enemies, rng, events, trinkets;
test.before(async () => {
  [combat, run, meta, map, cards, enemies, rng, events, trinkets] = await Promise.all(['engine/combat.js', 'engine/run.js', 'engine/meta.js', 'engine/map.js', 'data/cards.js', 'data/enemies.js', 'rng.js', 'data/events.js', 'data/trinkets.js'].map(load));
});

test('the random source continues where its saved state left off', () => {
  const a = rng.makeRng(42);
  rng.next(a); rng.next(a);
  const copy = JSON.parse(JSON.stringify(a));
  assert.equal(rng.next(a), rng.next(copy));
});

test('every map is a connected descent to the boss, with no crossing paths', () => {
  for (let seed = 1; seed <= 40; seed++) {
    const m = map.generateMap(rng.makeRng(seed), 1 + (seed % 3));
    const nodes = Object.values(m.nodes);
    assert.ok(m.starts.length >= 2, 'at least two ways in');
    assert.equal(m.nodes.boss.type, 'boss');
    for (const n of nodes) {
      assert.ok(n.type, `stop ${n.id} has a type`);
      if (n.id !== 'boss') assert.ok(n.next.length > 0, `stop ${n.id} leads somewhere`);
      for (const id of n.next) assert.ok(m.nodes[id], `edge to ${id} exists`);
      if (n.row === 0) assert.equal(n.type, 'fight');
      if (n.row === map.ROWS - 1) assert.equal(n.type, 'hearth');
    }
    // no crossings: for edges a→b and c→d on the same row, (a-c) and (b-d) never have opposite signs
    const edges = nodes.filter((n) => n.id !== 'boss').flatMap((n) => n.next.filter((id) => id !== 'boss').map((id) => [n.row, n.lane, m.nodes[id].lane]));
    for (const [r1, a, b] of edges) for (const [r2, c, d] of edges) if (r1 === r2) assert.ok((a - c) * (b - d) >= 0, `crossing on row ${r1} (seed ${seed})`);
  }
});

test('damage: Blaze adds, Dimmed takes a quarter, Brittle adds half, Ward blocks', () => {
  assert.equal(combat.calcDamage({ blaze: 2 }, {}, 6), 8);
  assert.equal(combat.calcDamage({ dim: 1 }, {}, 8), 6);
  assert.equal(combat.calcDamage({}, { brittle: 1 }, 6), 9);
  const m = meta.newMeta();
  const r = run.newRun(m, { seed: 7 });
  combat.startCombat(r, ['tallow_ghoul'], 'fight');
  const c = r.combat;
  const foe = c.enemies[0];
  foe.block = 4;
  const hp = foe.hp;
  c.hand.unshift({ uid: 'test1', id: 'flick', up: false });
  c.flame = 3;
  assert.deepEqual(combat.playCard(r, 'test1', foe.uid), { ok: true });
  assert.equal(foe.hp, hp - 2, '6 damage, 4 blocked');
  assert.equal(c.flame, 2, 'costs 1 Flame');
  assert.ok(c.discard.some((x) => x.uid === 'test1'));
  assert.ok(c.fx.some((f) => f.t === 'hit' && f.who === foe.uid && f.blocked === 4));
});

test('the Tinderbox gives Embers, Scorch burns down, cards that Burn leave the fight', () => {
  const r = run.newRun(meta.newMeta(), { seed: 11 });
  combat.startCombat(r, ['gutter_eel'], 'fight');
  const c = r.combat;
  assert.equal(c.embers, 2);
  assert.equal(c.hand.length, 5);
  const foe = c.enemies[0];
  c.hand.push({ uid: 'q', id: 'quickwick', up: false }, { uid: 's', id: 'sear', up: false });
  c.flame = 3;
  combat.playCard(r, 's', foe.uid);
  assert.equal(foe.st.scorch, 3);
  combat.playCard(r, 'q');
  assert.ok(c.burnt.some((x) => x.uid === 'q'));
  const before = foe.hp;
  combat.endTurn(r);
  assert.ok(foe.dead || foe.hp <= before - 3, 'Scorch hurt at the start of its turn');
  if (!foe.dead) assert.equal(foe.st.scorch, 2);
  assert.equal(c.phase, 'player');
  assert.equal(c.turn, 2);
});

test('a playable card never fails, an unplayable one never plays', () => {
  const r = run.newRun(meta.newMeta(), { seed: 3 });
  combat.startCombat(r, ['lampmoth', 'lampmoth'], 'fight');
  const c = r.combat;
  c.hand.push({ uid: 'd', id: 'dread', up: false });
  assert.match(combat.playCard(r, 'd').error, /can’t be played/);
  c.flame = 0;
  const flick = c.hand.find((x) => x.id === 'flick');
  if (flick) assert.match(combat.playCard(r, flick.uid, c.enemies[0].uid).error, /Flame/);
});

test('every card and every enemy move works', () => {
  for (const id of Object.keys(cards.CARDS)) {
    for (const up of [false, true]) {
      const r = run.newRun(meta.newMeta(), { seed: 5 });
      combat.startCombat(r, ['melted_saint', 'choir_wick'], 'fight');
      const c = r.combat;
      c.flame = 9; c.embers = 4;
      c.burnt.push({ uid: 'b', id: 'flick', up: false });
      c.hand.push({ uid: 'x', id, up });
      const res = combat.playCard(r, 'x', c.enemies[0].uid);
      if (cards.CARDS[id].unplayable) assert.ok(res.error);
      else assert.deepEqual(res, { ok: true }, `${id}${up ? '+' : ''}: ${res.error}`);
    }
  }
  for (const [kind, def] of Object.entries(enemies.ENEMIES)) {
    for (const move of Object.keys(def.moves)) {
      const r = run.newRun(meta.newMeta(), { seed: 9 });
      combat.startCombat(r, [kind], def.boss ? 'boss' : def.elite ? 'elite' : 'fight');
      const e = r.combat.enemies[0];
      e.move = move;
      assert.ok(combat.intentOf(r, e).length > 0, `${kind}.${move} has an intent`);
      r.combat.player.hp = 999;
      combat.endTurn(r);
      assert.ok(!r.combat.over || r.combat.over === 'won', `${kind}.${move} ran`);
    }
  }
});

test('every trinket and tincture works', () => {
  for (const id of Object.keys(trinkets.TRINKETS)) {
    const r = run.newRun(meta.newMeta(), { seed: 13 });
    r.trinkets.push(id);
    combat.startCombat(r, ['gutter_eel', 'lampmoth'], 'fight');
    for (let i = 0; i < 3 && !r.combat.over; i++) {
      const card = r.combat.hand.find((h) => !combat.whyNot(r, h));
      if (card) combat.playCard(r, card.uid, r.combat.enemies.find((e) => !e.dead)?.uid);
      combat.endTurn(r);
    }
  }
  for (const id of Object.keys(trinkets.TINCTURES)) {
    const r = run.newRun(meta.newMeta(), { seed: 13 });
    r.tinctures[0] = id;
    combat.startCombat(r, ['gutter_eel'], 'fight');
    assert.deepEqual(combat.drinkTincture(r, 0, r.combat.enemies[0].uid), { ok: true }, id);
    assert.equal(r.tinctures[0], null);
  }
});

// a bot that plays whole descents: the first playable card on the weakest foe, random paths
function playDescent(seed, gloom = 0) {
  const m = meta.newMeta();
  m.gloomUnlocked = 5;
  const r = run.newRun(m, { seed, gloom });
  const pickR = rng.makeRng(seed * 7 + 1);
  for (let step = 0; step < 4000; step++) {
    // a save is plain JSON at every step
    const copy = JSON.parse(JSON.stringify(r));
    assert.equal(copy.screen, r.screen);
    if (r.queue.length) {
      const q = r.queue[0];
      const val = q.kind === 'pick' ? 0 : q.kind === 'remove' ? r.deck[0].uid : r.deck.find(cards.canUpgrade)?.uid;
      if (q.kind === 'temper' && !val) { r.queue.shift(); continue; }
      assert.deepEqual(run.resolveChoice(r, val), { ok: true });
      continue;
    }
    switch (r.screen) {
      case 'map': {
        const opts = map.reachable(r.map, r.pos);
        assert.ok(opts.length, 'there is always a way on');
        assert.ok(run.enterNode(r, m, rng.pick(pickR, opts)).ok);
        break;
      }
      case 'combat': {
        const c = r.combat;
        if (c.over) { run.finishCombat(r, m); break; }
        c.fx.length = 0;
        const card = c.hand.find((h) => !combat.whyNot(r, h));
        const foes = combat.aliveEnemies(c).sort((a, b) => a.hp - b.hp);
        if (card) assert.deepEqual(combat.playCard(r, card.uid, foes[0]?.uid), { ok: true });
        else combat.endTurn(r);
        break;
      }
      case 'reward':
        run.takeReward(r, 'card', 0);
        if (r.reward.trinket) run.takeReward(r, 'trinket');
        if (r.reward.bossTrinkets?.length) run.takeReward(r, 'bossTrinket', 0);
        if (r.reward.tincture) run.takeReward(r, 'tincture');
        run.leaveReward(r, m);
        break;
      case 'event': {
        const ev = run.eventOf(r);
        if (r.event.chosen === null) {
          const i = ev.choices.findIndex((ch) => !ch.need || ch.need(r, m));
          run.chooseEvent(r, m, i);
        } else run.leaveStop(r);
        break;
      }
      case 'hearth':
        if (!r.hearth.done) { if (run.rest(r).error) run.temper(r, r.deck.find(cards.canUpgrade)?.uid); } else run.leaveStop(r);
        if (!r.hearth?.done && r.screen === 'hearth') { r.hearth.done = { skipped: true }; }
        break;
      case 'shop':
        run.buy(r, 'cards', 0);
        run.leaveStop(r);
        break;
      case 'cache': run.leaveStop(r); break;
      case 'act': run.continueFromAct(r); break;
      case 'over': return { r, m };
      default: throw new Error(`unknown screen ${r.screen}`);
    }
  }
  throw new Error(`seed ${seed}: the descent never ended (screen ${r.screen}, act ${r.act}, floor ${r.floor})`);
}

test('whole descents end, and the progress is kept', () => {
  let deepest = 0;
  for (let seed = 1; seed <= 40; seed++) {
    const { r, m } = playDescent(seed, seed % 6);
    assert.ok(['fell', 'relit'].includes(r.result));
    assert.equal(m.runs, 1);
    assert.ok(m.chapters.includes('water'), 'the second chapter opens when a descent ends');
    assert.equal(m.history.length, 1);
    deepest = Math.max(deepest, r.act * 100 + r.floor);
  }
  assert.ok(deepest > 100, 'the bot gets past the first floors');
});

test('events: every one has a usable choice, and their outcomes apply', () => {
  for (const ev of events.EVENTS) {
    const m = meta.newMeta();
    const r = run.newRun(m, { seed: 21 });
    r.wax = 200;
    for (let i = 0; i < ev.choices.length; i++) {
      const copy = JSON.parse(JSON.stringify(r));
      copy.rng = r.rng;
      const fight = run.applyOps(copy, m, ev.choices[i].ops);
      if (fight) for (const k of fight) assert.ok(enemies.ENEMIES[k], `${ev.id}: ${k} exists`);
      assert.ok(copy.hp >= 1, `${ev.id} never kills`);
    }
  }
});

test('the story opens chapters at its moments, once each', () => {
  const m = meta.newMeta();
  assert.equal(meta.reach(m, 'first'), true);
  assert.equal(meta.reach(m, 'first'), false);
  assert.equal(meta.reach(m, 'boss:mothmother'), true);
  assert.deepEqual(m.chapters, ['guttering', 'moths']);
  assert.equal(meta.unread(m).length, 2);
  meta.markRead(m);
  assert.equal(meta.unread(m).length, 0);
  assert.equal(meta.latestChapter(m).id, 'moths');
  const loaded = meta.loadMeta({ runs: 3, memories: 'bad' });
  assert.equal(loaded.runs, 3);
  assert.deepEqual(loaded.memories, []);
});
