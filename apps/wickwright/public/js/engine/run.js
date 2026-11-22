// A descent, from the first stop to the Wick: the map, the stops, rewards, the Peddler, Hearths,
// events and the acts. Plain data again (saved whole after every step). `run.screen` says what the
// player is looking at; `run.queue` holds choices still to make (pick a card, remove one, temper one).
import { makeRng, int, next, pick, shuffle, weighted, chance } from '../rng.js';
import { CARDS, STARTER_DECK, byRarity, canUpgrade } from '../data/cards.js';
import { ENCOUNTERS, ENEMIES } from '../data/enemies.js';
import { TRINKETS, TINCTURES, trinketsOf } from '../data/trinkets.js';
import { EVENTS } from '../data/events.js';
import { generateMap, reachable, ROWS } from './map.js';
import { startCombat, makeCard } from './combat.js';
import { reach, remember, endDescent } from './meta.js';

export const START_HP = 70;
export const START_WAX = 99;

export function newRun(meta, { seed = (Math.random() * 2 ** 32) >>> 0, gloom = 0 } = {}) {
  const rng = makeRng(seed);
  const run = {
    v: 1, seed, gloom: Math.max(0, Math.min(gloom, meta.gloomUnlocked || 0)), act: 1, floor: 0,
    hp: START_HP, maxHp: START_HP, wax: START_WAX, deck: [], trinkets: ['tinderbox'], tinctures: [null, null, null],
    map: null, pos: null, visited: [], screen: 'map', combat: null, reward: null, event: null, shop: null, queue: [], note: null,
    rng, nextUid: 1, stats: { slain: 0, played: 0, dealt: 0, floors: 0, fights: 0, elites: 0, bosses: 0 },
    flags: {}, seenEvents: [], fightsInAct: 0, removeCost: 75, startedAt: new Date().toISOString(), found: [], killedBy: null,
  };
  run.map = generateMap(rng, 1);
  run.deck = STARTER_DECK.map((id) => makeCard(run, id));
  if (run.gloom >= 3) run.deck.push(makeCard(run, 'dread'));
  return run;
}

// ---------- helpers ----------
const ownedTrinket = (run, id) => run.trinkets.includes(id);
export const hpOf = (run) => (run.combat && !run.combat.over ? run.combat.player.hp : run.hp);

function gainTrinket(run, id) {
  if (!TRINKETS[id] || ownedTrinket(run, id)) return false;
  run.trinkets.push(id);
  TRINKETS[id].pickup?.(run);
  return true;
}

function randomTrinket(run, tier) {
  const pool = trinketsOf(tier).filter((id) => !ownedTrinket(run, id));
  return pool.length ? pick(run.rng, pool) : null;
}

function rollTier(run) {
  return weighted(run.rng, [['common', 50], ['uncommon', 35], ['rare', 15]]);
}

function gainTincture(run, id) {
  const slot = run.tinctures.indexOf(null);
  if (slot < 0 || !TINCTURES[id]) return false;
  run.tinctures[slot] = id;
  return true;
}
const randomTincture = (run) => pick(run.rng, Object.keys(TINCTURES));

/** Card choices for a reward: n different cards; elites and bosses lean rare */
export function cardChoices(run, kind = 'fight', n = 3) {
  const weights = kind === 'boss' ? [['rare', 1]] : kind === 'elite' ? [['common', 45], ['uncommon', 40], ['rare', 15]] : [['common', 60], ['uncommon', 33], ['rare', 7]];
  const out = [];
  for (let tries = 0; out.length < n && tries < 50; tries++) {
    const rarity = weighted(run.rng, weights);
    const id = pick(run.rng, byRarity(rarity));
    if (out.some((c) => c.id === id)) continue;
    out.push({ id, up: run.act > 1 && chance(run.rng, run.act === 2 ? 0.12 : 0.25) });
  }
  return out;
}

const extraChoices = (run) => run.trinkets.reduce((s, id) => s + (TRINKETS[id]?.choices || 0), 0);

// ---------- the map ----------

export function canEnter(run, id) {
  return run.screen === 'map' && !run.queue.length && reachable(run.map, run.pos).includes(id);
}

export function enterNode(run, meta, id) {
  if (!canEnter(run, id)) return { error: 'You can’t go there from here.' };
  const node = run.map.nodes[id];
  run.pos = id;
  run.visited.push(id);
  run.floor = node.row + 1;
  run.stats.floors++;
  run.note = null;
  switch (node.type) {
    case 'fight': return beginFight(run, 'fight');
    case 'elite': return beginFight(run, 'elite');
    case 'boss': return beginFight(run, 'boss', meta);
    case 'event': return beginEvent(run, meta);
    case 'hearth': run.screen = 'hearth'; run.hearth = { done: null }; return { ok: true };
    case 'shop': run.screen = 'shop'; run.shop = makeShop(run); return { ok: true };
    case 'cache': return openCache(run);
    default: return { error: 'Nothing is there.' };
  }
}

function beginFight(run, kind, meta = null, foes = null) {
  const table = ENCOUNTERS[run.act];
  if (!foes) {
    const pool = kind === 'boss' ? table.boss : kind === 'elite' ? table.elite : run.fightsInAct < 3 ? table.easy : table.normal;
    // not the same fight as last time
    const options = pool.filter((f) => f.join() !== run.flags.lastFight) || pool;
    foes = pick(run.rng, options.length ? options : pool);
  }
  run.flags.lastFight = foes.join();
  if (kind === 'fight') run.fightsInAct++;
  startCombat(run, foes, kind);
  run.screen = 'combat';
  if (kind === 'boss' && meta) reach(meta, `meet:${foes[0]}`);
  return { ok: true, fight: kind };
}

// ---------- fights end ----------

/** Call once the fight is over (combat.over is 'won' or 'lost') */
export function finishCombat(run, meta) {
  const c = run.combat;
  if (!c?.over) return { error: 'The fight isn’t over.' };
  run.hp = Math.max(0, c.player.hp);
  if (c.over === 'lost') {
    const killer = c.enemies.find((e) => !e.dead) || c.enemies[c.enemies.length - 1];
    run.killedBy = killer ? ENEMIES[killer.kind].name : null;
    run.combat = null;
    return endRun(run, meta, 'fell');
  }
  const kind = c.kind;
  run.combat = null;
  for (const id of run.trinkets) TRINKETS[id]?.combatEnd?.(run);
  run.stats.fights++;
  if (kind === 'elite') run.stats.elites++;
  const waxPlus = run.trinkets.reduce((s, id) => s + (TRINKETS[id]?.waxPlus || 0), 0);
  const wax = (kind === 'boss' ? int(run.rng, 90, 110) : kind === 'elite' ? int(run.rng, 28, 36) : int(run.rng, 12, 19)) + waxPlus;
  const reward = { kind, wax, cards: cardChoices(run, kind, 3 + extraChoices(run)), trinket: null, tincture: null, bossTrinkets: null, taken: {} };
  if (kind === 'elite') reward.trinket = randomTrinket(run, rollTier(run)) || randomTrinket(run, 'common');
  if (kind === 'boss') {
    const pool = shuffle(run.rng, trinketsOf('boss').filter((id) => !ownedTrinket(run, id)));
    reward.bossTrinkets = pool.slice(0, 3);
    run.stats.bosses++;
    const boss = c.foes[0];
    meta.bossKills[boss] = (meta.bossKills[boss] || 0) + 1;
    reach(meta, `boss:${boss}`);
    const mem = { mothmother: 'mothmother', waxen_prior: 'prior', the_dimmer: 'dimmer' }[boss];
    if (mem && remember(meta, mem)) run.found.push(mem);
  }
  if (kind !== 'boss' && run.tinctures.includes(null) && chance(run.rng, kind === 'elite' ? 0.6 : 0.4)) reward.tincture = randomTincture(run);
  run.reward = reward;
  run.screen = 'reward';
  return { ok: true };
}

export function takeReward(run, what, index = 0) {
  const r = run.reward;
  if (run.screen !== 'reward' || !r) return { error: 'Nothing to take.' };
  if (r.taken[what]) return { error: 'Already taken.' };
  if (what === 'wax') { run.wax += r.wax; r.taken.wax = true; }
  else if (what === 'card') {
    const card = r.cards[index];
    if (!card) return { error: 'No such card.' };
    run.deck.push(makeCard(run, card.id, card.up));
    r.taken.card = true;
  } else if (what === 'skipCard') r.taken.card = true;
  else if (what === 'trinket' && r.trinket) { gainTrinket(run, r.trinket); r.taken.trinket = true; }
  else if (what === 'bossTrinket' && r.bossTrinkets?.[index]) { gainTrinket(run, r.bossTrinkets[index]); r.taken.bossTrinket = true; }
  else if (what === 'tincture' && r.tincture) {
    if (!gainTincture(run, r.tincture)) return { error: 'Your tincture belt is full.' };
    r.taken.tincture = true;
  } else return { error: 'Nothing to take.' };
  return { ok: true };
}

/** Leave the reward screen (what wasn't taken is left behind) */
export function leaveReward(run, meta) {
  const r = run.reward;
  if (run.screen !== 'reward' || !r) return { error: 'Nothing to leave.' };
  if (!r.taken.wax) run.wax += r.wax; // wax is never worth leaving
  run.reward = null;
  if (r.kind === 'boss') return nextAct(run, meta);
  run.screen = 'map';
  return { ok: true };
}

function nextAct(run, meta) {
  if (run.act >= 3) return endRun(run, meta, 'relit');
  run.act++;
  run.map = generateMap(run.rng, run.act);
  run.pos = null;
  run.visited = [];
  run.floor = 0;
  run.fightsInAct = 0;
  // the stairs down: catch your breath
  run.hp = Math.min(run.maxHp, run.hp + Math.round((run.maxHp - run.hp) * 0.6));
  run.screen = 'act';
  return { ok: true, act: run.act };
}

export function continueFromAct(run) {
  if (run.screen !== 'act') return { error: 'Not now.' };
  run.screen = 'map';
  return { ok: true };
}

function endRun(run, meta, result) {
  run.result = result;
  run.screen = 'over';
  endDescent(meta, run, result);
  return { ok: true, over: result };
}

/** Give up the descent (from the menu) */
export function abandon(run, meta) {
  run.combat = null;
  run.killedBy = 'giving up';
  return endRun(run, meta, 'fell');
}

// ---------- the cache ----------

function openCache(run) {
  const tier = weighted(run.rng, [['common', 45], ['uncommon', 40], ['rare', 15]]);
  const id = randomTrinket(run, tier) || randomTrinket(run, 'common') || randomTrinket(run, 'uncommon');
  const wax = int(run.rng, 25, 45);
  if (id) gainTrinket(run, id);
  run.wax += wax;
  run.screen = 'cache';
  run.cache = { trinket: id, wax };
  return { ok: true };
}

export function leaveStop(run) {
  if (!['cache', 'hearth', 'shop', 'event'].includes(run.screen)) return { error: 'Not now.' };
  if (run.screen === 'hearth' && !run.hearth?.done) return { error: 'Rest or temper first.' };
  if (run.queue.length) return { error: 'Make your choice first.' };
  run.screen = 'map';
  run.cache = run.hearth = run.shop = run.event = null;
  return { ok: true };
}

// ---------- the hearth ----------

export function restHeal(run) {
  const pct = run.gloom >= 4 ? 0.2 : 0.3;
  return Math.round(run.maxHp * pct) + run.trinkets.reduce((s, id) => s + (TRINKETS[id]?.restPlus || 0), 0);
}

export function rest(run) {
  if (run.screen !== 'hearth' || run.hearth.done) return { error: 'Not now.' };
  if (run.trinkets.some((id) => TRINKETS[id]?.noRest)) return { error: 'The Waxen Halo won’t let you rest.' };
  const before = run.hp;
  run.hp = Math.min(run.maxHp, run.hp + restHeal(run));
  run.hearth.done = { rest: run.hp - before };
  return { ok: true };
}

export function temper(run, uid) {
  if (run.screen !== 'hearth' || run.hearth.done) return { error: 'Not now.' };
  const card = run.deck.find((c) => c.uid === uid);
  if (!card || !canUpgrade(card)) return { error: 'That card can’t be tempered.' };
  card.up = true;
  run.hearth.done = { temper: card.id };
  return { ok: true };
}

// ---------- the Peddler ----------

const price = (run, base) => Math.round(base * (0.9 + next(run.rng) * 0.2));

function makeShop(run) {
  const cards = [];
  for (const rarity of ['common', 'common', 'uncommon', 'uncommon', 'rare']) {
    const options = byRarity(rarity).filter((id) => !cards.some((c) => c.id === id));
    const id = pick(run.rng, options);
    cards.push({ id, up: false, price: price(run, { common: 50, uncommon: 75, rare: 150 }[rarity]), sold: false });
  }
  const trinkets = [];
  for (const tier of ['common', 'uncommon', 'rare']) {
    const id = randomTrinket(run, tier);
    if (id && !trinkets.some((t) => t.id === id)) trinkets.push({ id, price: price(run, { common: 150, uncommon: 210, rare: 280 }[tier]), sold: false });
  }
  const tinctures = shuffle(run.rng, Object.keys(TINCTURES)).slice(0, 3).map((id) => ({ id, price: price(run, 60), sold: false }));
  return { cards, trinkets, tinctures, removed: false };
}

export function buy(run, what, index) {
  const s = run.shop;
  if (run.screen !== 'shop' || !s) return { error: 'The Peddler has gone.' };
  const item = s[what]?.[index];
  if (!item || item.sold) return { error: 'That’s sold.' };
  if (run.wax < item.price) return { error: 'Not enough wax.' };
  if (what === 'tinctures' && !run.tinctures.includes(null)) return { error: 'Your tincture belt is full.' };
  run.wax -= item.price;
  item.sold = true;
  if (what === 'cards') run.deck.push(makeCard(run, item.id, item.up));
  else if (what === 'trinkets') gainTrinket(run, item.id);
  else gainTincture(run, item.id);
  return { ok: true };
}

export function shopRemove(run) {
  const s = run.shop;
  if (run.screen !== 'shop' || !s || s.removed) return { error: 'Not now.' };
  if (run.wax < run.removeCost) return { error: 'Not enough wax.' };
  run.queue.push({ kind: 'remove', paid: run.removeCost, from: 'shop' });
  return { ok: true };
}

// ---------- choices still to make (run.queue) ----------

export function resolveChoice(run, value) {
  const q = run.queue[0];
  if (!q) return { error: 'Nothing to choose.' };
  if (q.kind === 'pick') {
    if (value !== null) {
      const card = q.cards[value];
      if (!card) return { error: 'No such card.' };
      run.deck.push(makeCard(run, card.id, card.up));
    }
  } else if (q.kind === 'remove') {
    if (value === null) { if (q.from === 'shop') { run.queue.shift(); return { ok: true }; } return { error: 'Choose a card to let go.' }; }
    const i = run.deck.findIndex((c) => c.uid === value);
    if (i < 0) return { error: 'No such card.' };
    run.deck.splice(i, 1);
    if (q.from === 'shop') { run.wax -= q.paid; run.removeCost += 25; run.shop.removed = true; }
  } else if (q.kind === 'temper') {
    const card = run.deck.find((c) => c.uid === value);
    if (!card || !canUpgrade(card)) return { error: 'That card can’t be tempered.' };
    card.up = true;
  }
  run.queue.shift();
  return { ok: true };
}

// ---------- events ----------

function beginEvent(run, meta) {
  const options = EVENTS.filter((e) => e.acts.includes(run.act) && !run.seenEvents.includes(e.id) && (!e.need || e.need(run, meta)));
  // a small chance the "?" is a fight after all
  if (!options.length || chance(run.rng, 0.12)) return beginFight(run, 'fight');
  const ev = pick(run.rng, options);
  run.seenEvents.push(ev.id);
  run.event = { id: ev.id, chosen: null };
  run.screen = 'event';
  return { ok: true };
}

export const eventOf = (run) => EVENTS.find((e) => e.id === run.event?.id) || null;

export function chooseEvent(run, meta, index) {
  const ev = eventOf(run);
  if (run.screen !== 'event' || !ev || run.event.chosen !== null) return { error: 'Not now.' };
  const choice = ev.choices[index];
  if (!choice) return { error: 'No such choice.' };
  if (choice.need && !choice.need(run, meta)) return { error: 'You can’t do that.' };
  run.event.chosen = index;
  const fight = applyOps(run, meta, choice.ops);
  if (fight) { run.event = null; return beginFight(run, 'fight', null, fight); }
  return { ok: true };
}

/** The outcomes of an event choice; returns the foes of an ambush, if any */
export function applyOps(run, meta, ops) {
  let fight = null;
  for (const op of ops) {
    if (op.hp !== undefined) run.hp = Math.max(1, Math.min(run.maxHp, run.hp + op.hp));
    if (op.heal !== undefined) run.hp = Math.min(run.maxHp, run.hp + op.heal);
    if (op.healPct !== undefined) run.hp = Math.min(run.maxHp, run.hp + Math.round(run.maxHp * op.healPct / 100));
    if (op.maxHp !== undefined) { run.maxHp = Math.max(1, run.maxHp + op.maxHp); run.hp = Math.max(1, Math.min(run.maxHp, run.hp + Math.max(0, op.maxHp))); }
    if (op.wax !== undefined) run.wax = Math.max(0, run.wax + op.wax);
    if (op.trinket) {
      const id = ['random', 'common', 'uncommon', 'rare'].includes(op.trinket) ? randomTrinket(run, op.trinket === 'random' ? rollTier(run) : op.trinket) || randomTrinket(run, 'common') : op.trinket;
      if (id) { gainTrinket(run, id); run.note = { trinket: id }; }
    }
    if (op.card) run.deck.push(makeCard(run, op.card));
    if (op.curse) run.deck.push(makeCard(run, op.curse));
    if (op.pick) {
      const cards = op.pick === 'any' ? cardChoices(run, 'elite', 3) : shuffle(run.rng, byRarity(op.pick)).slice(0, 3).map((id) => ({ id, up: false }));
      run.queue.push({ kind: 'pick', cards });
    }
    if (op.remove) for (let i = 0; i < op.remove; i++) run.queue.push({ kind: 'remove', from: 'event' });
    if (op.temper) run.queue.push({ kind: 'temper' });
    if (op.upgrade) {
      const can = shuffle(run.rng, run.deck.filter(canUpgrade));
      for (const c of can.slice(0, op.upgrade)) c.up = true;
    }
    if (op.memory && remember(meta, op.memory)) run.found.push(op.memory);
    if (op.letter) {
      const id = ['letter1', 'letter2', 'letter3'].find((m) => !meta.memories.includes(m));
      if (id && remember(meta, id)) run.found.push(id);
    }
    if (op.tincture) gainTincture(run, op.tincture === 'random' ? randomTincture(run) : op.tincture);
    if (op.fight) fight = op.fight;
  }
  return fight;
}

export { ROWS, CARDS };
