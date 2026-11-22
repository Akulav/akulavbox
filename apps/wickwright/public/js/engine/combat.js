// The rules of a fight, with no drawing in them: the page calls startCombat / playCard / endTurn /
// drinkTincture and reads run.combat. Everything is plain data (saved with the run as it stands, so a
// fight resumes on another device mid-turn), and everything that happens is also pushed to
// combat.fx as a list of events ({ t: 'hit', who, amount, … }), which the page plays back as
// animations and then clears.
import { CARDS, cardStats } from '../data/cards.js';
import { ENEMIES } from '../data/enemies.js';
import { STATUSES, MAX_EMBERS } from '../data/statuses.js';
import { TRINKETS, TINCTURES } from '../data/trinkets.js';
import { next, int, shuffle, pick, weighted } from '../rng.js';

export const BASE_FLAME = 3;
export const HAND_SIZE = 5;
export const MAX_HAND = 10;
const MAX_FOES = 5;

const trinkets = (run) => run.trinkets.map((id) => TRINKETS[id]).filter(Boolean);
const alive = (c) => c.enemies.filter((e) => !e.dead);
const ent = (c, ref) => (ref === 'p' ? c.player : ref);
const who = (ref) => (ref === 'p' ? 'p' : ref.uid);
export const flameOf = (run) => BASE_FLAME + trinkets(run).reduce((s, t) => s + (t.flame || 0), 0);

export function makeCard(run, id, up = false) { return { uid: `c${run.nextUid++}`, id, up }; }

function makeEnemy(run, kind) {
  const c = run.combat;
  const def = ENEMIES[kind];
  let hp = int(run.rng, def.hp[0], def.hp[1]);
  const g = run.gloom || 0;
  if (g >= 1) hp = Math.round(hp * 1.1);
  if (def.boss && g >= 5) hp = Math.round(hp * 1.15);
  const st = { ...(def.start || {}) };
  if (def.elite && g >= 2) st.blaze = (st.blaze || 0) + 2;
  if (def.boss && g >= 5) st.blaze = (st.blaze || 0) + 2;
  return { uid: `e${c.nextE++}`, kind, name: def.name, hp, max: hp, block: 0, st, hist: [], turn: 0, move: null, dead: false };
}

// ---------- damage, Ward, statuses ----------

/** Attack damage from one side to the other, with Blaze, Dimmed and Brittle */
export function calcDamage(srcSt, tgtSt, base) {
  let d = base + (srcSt?.blaze || 0);
  if (srcSt?.dim) d *= 0.75;
  if (tgtSt?.brittle) d *= 1.5;
  return Math.max(0, Math.floor(d));
}

function hurt(run, tgtRef, amount, kind, srcRef = null) {
  const c = run.combat;
  const t = ent(c, tgtRef);
  if (t.dead || c.over) return 0;
  let blocked = 0;
  if (kind === 'attack') { blocked = Math.min(t.block, amount); t.block -= blocked; }
  const lost = Math.min(t.hp, amount - blocked);
  t.hp -= lost;
  c.fx.push({ t: 'hit', who: who(tgtRef), amount: amount - blocked, blocked, hp: t.hp, block: t.block, kind, from: srcRef ? who(srcRef) : null });
  if (tgtRef !== 'p') run.stats.dealt += lost;
  if (t.hp <= 0) die(run, tgtRef);
  // Spines hurt whoever hit them
  if (kind === 'attack' && srcRef && t.st.spines && !ent(c, srcRef).dead) hurt(run, srcRef, t.st.spines, 'thorns');
  return lost;
}

function die(run, ref) {
  const c = run.combat;
  if (ref === 'p') {
    if (run.trinkets.includes('phial') && !run.flags.phial) {
      run.flags.phial = true;
      c.player.hp = Math.max(1, Math.round(run.maxHp * 0.3));
      c.fx.push({ t: 'revive', who: 'p', hp: c.player.hp });
      return;
    }
    c.over = 'lost';
    c.fx.push({ t: 'die', who: 'p' });
    return;
  }
  const e = ref;
  e.dead = true;
  e.hp = 0;
  run.stats.slain++;
  c.fx.push({ t: 'die', who: e.uid });
  const def = ENEMIES[e.kind];
  if (def.boss) {
    // the boss's brood scatters with it
    for (const o of alive(c)) { o.dead = true; c.fx.push({ t: 'flee', who: o.uid }); }
  }
  if (!alive(c).length) { c.over = 'won'; return; }
  if (def.onDeath?.say) c.fx.push({ t: 'say', who: e.uid, text: def.onDeath.say });
  if (def.onDeath?.hurt) hurt(run, 'p', def.onDeath.hurt, 'burst');
  for (const o of alive(c)) {
    const od = ENEMIES[o.kind];
    if (od.onAllyDeath && o.kind === e.kind) {
      for (const [s, n] of Object.entries(od.onAllyDeath.buff || {})) applyStatus(run, o, s, n);
      if (od.onAllyDeath.say) c.fx.push({ t: 'say', who: o.uid, text: od.onAllyDeath.say });
    }
  }
}

function gainBlock(run, ref, n) {
  const c = run.combat;
  const t = ent(c, ref);
  if (n <= 0 || t.dead) return;
  t.block += n;
  c.fx.push({ t: 'ward', who: who(ref), n, block: t.block });
}

function applyStatus(run, ref, st, n, fromPlayer = false) {
  const c = run.combat;
  const t = ent(c, ref);
  if (!n || n <= 0 || t.dead || c.over) return;
  const info = STATUSES[st];
  if (info?.bad && t.st.veil > 0) {
    t.st.veil -= 1;
    if (!t.st.veil) delete t.st.veil;
    c.fx.push({ t: 'veiled', who: who(ref) });
    return;
  }
  if (st === 'scorch' && fromPlayer) n += trinkets(run).reduce((s, x) => s + (x.scorchPlus || 0), 0);
  t.st[st] = (t.st[st] || 0) + n;
  c.fx.push({ t: 'status', who: who(ref), st, n, total: t.st[st] });
}

function heal(run, ref, n) {
  const c = run.combat;
  const t = ent(c, ref);
  const max = ref === 'p' ? run.maxHp : t.max;
  const add = Math.max(0, Math.min(n, max - t.hp));
  if (!add) return;
  t.hp += add;
  c.fx.push({ t: 'heal', who: who(ref), n: add, hp: t.hp });
}

// ---------- the deck in a fight ----------

function drawCards(run, n) {
  const c = run.combat;
  for (let i = 0; i < n; i++) {
    if (c.hand.length >= MAX_HAND) break;
    if (!c.draw.length) {
      if (!c.discard.length) break;
      c.draw = shuffle(run.rng, c.discard.splice(0));
      c.fx.push({ t: 'shuffle', n: c.draw.length });
    }
    const card = c.draw.pop();
    c.hand.push(card);
    c.fx.push({ t: 'draw', uid: card.uid });
  }
}

function addCards(run, id, n, pile) {
  const c = run.combat;
  for (let i = 0; i < n; i++) {
    const card = makeCard(run, id);
    if (pile === 'hand' && c.hand.length < MAX_HAND) c.hand.push(card);
    else if (pile === 'draw') c.draw.splice(int(run.rng, 0, c.draw.length), 0, card);
    else c.discard.push(card);
  }
  c.fx.push({ t: 'addcard', id, n, pile });
}

function gainEmbers(run, n) {
  const c = run.combat;
  const before = c.embers;
  c.embers = Math.max(0, Math.min(MAX_EMBERS, c.embers + n));
  if (c.embers !== before) c.fx.push({ t: 'embers', n: c.embers - before, total: c.embers });
}

/**
 * The actions cards, trinkets and tinctures use (x.dmg, x.ward, …). `target` is an enemy, or null.
 * `card`: true when a card is being played (its attacks set off Pyre Heart and the Brass Snuffer).
 */
export function actions(run, target, { card = false, attack = false } = {}) {
  const c = run.combat;
  const p = c.player;
  const x = {
    c, run, target, maxHp: run.maxHp,
    get block() { return p.block; },
    get embersNow() { return c.embers; },
    get burntCount() { return c.burnt.length; },
    dmg(base, { hits = 1, all = false, random = false, raw = false } = {}) {
      for (let h = 0; h < hits && !c.over; h++) {
        const list = all ? alive(c) : random ? (alive(c).length ? [pick(run.rng, alive(c))] : []) : target && !target.dead ? [target] : [];
        for (const t of list) {
          let d = raw ? base : calcDamage(p.st, t.st, base);
          if (card && attack && !c.firstAttackDone) {
            d += trinkets(run).reduce((s, tr) => s + (tr.firstAttack || 0), 0);
          }
          hurt(run, t, d, 'attack', raw ? null : 'p');
          if (card && attack && p.st.pyre && !t.dead) applyStatus(run, t, 'scorch', p.st.pyre, true);
          if (c.over) break;
        }
        if (card && attack) c.firstAttackDone = true;
      }
    },
    ward(n, { raw = false } = {}) { gainBlock(run, 'p', raw ? n : n + (p.st.tallow || 0)); },
    apply(st, n, to = 'target') {
      if (to === 'all') for (const t of alive(c)) applyStatus(run, t, st, n, true);
      else if (to === 'self') applyStatus(run, 'p', st, n);
      else if (target && !target.dead) applyStatus(run, target, st, n, true);
    },
    self(st, n) { applyStatus(run, 'p', st, n); },
    buffFoes(st, n) { for (const t of alive(c)) applyStatus(run, t, st, n); },
    targetStatus(st) { return target?.st?.[st] || 0; },
    stripWard() { if (target && target.block) { target.block = 0; c.fx.push({ t: 'strip', who: target.uid }); } },
    draw(n) { drawCards(run, n); },
    flame(n) { c.flame += n; c.fx.push({ t: 'flame', n, total: c.flame }); },
    embers(n) { gainEmbers(run, n); },
    spend(n) { if (c.embers < n) return false; gainEmbers(run, -n); return true; },
    spendAll() { const n = c.embers; if (n) gainEmbers(run, -n); return n; },
    heal(n) { heal(run, 'p', n); },
    loseHp(n) { hurt(run, 'p', n, 'loss'); },
    add(id, n = 1, pile = 'discard') { addCards(run, id, n, pile); },
  };
  return x;
}

// ---------- intents ----------

function chooseMove(run, e) {
  const c = run.combat;
  const def = ENEMIES[e.kind];
  const k = {
    turn: e.turn, hist: e.hist, hpFrac: e.hp / e.max, allies: alive(c).filter((o) => o !== e).length,
    rng: () => next(run.rng), pick: (w) => weighted(run.rng, w),
  };
  e.move = def.ai(e, k);
}

/** What an enemy means to do next, for the page: [{ type, dmg?, hits?, name }] */
export function intentOf(run, e) {
  const m = ENEMIES[e.kind].moves[e.move];
  if (!m) return [];
  const out = [];
  if (m.atk) out.push({ type: 'attack', dmg: calcDamage(e.st, run.combat.player.st, m.atk), hits: m.hits || 1 });
  if (m.block) out.push({ type: 'defend', n: m.block });
  if (m.buff || m.buffAll || m.heal) out.push({ type: 'buff' });
  if (m.debuff || m.add) out.push({ type: 'debuff' });
  if (m.summon) out.push({ type: 'summon' });
  return out.map((i) => ({ ...i, name: m.name }));
}

// ---------- the fight ----------

export function startCombat(run, foes, kind) {
  const c = {
    kind, foes: foes.slice(), turn: 0, flame: 0, embers: 0, phase: 'player', nextE: 1,
    draw: [], hand: [], discard: [], burnt: [], player: { hp: run.hp, block: 0, st: {} },
    enemies: [], playedThisTurn: 0, firstAttackDone: false, over: null, fx: [],
  };
  run.combat = c;
  c.draw = shuffle(run.rng, run.deck.map((card) => ({ ...card })));
  c.enemies = foes.map((k) => makeEnemy(run, k));
  const x = actions(run, null);
  for (const t of trinkets(run)) t.combatStart?.(x);
  for (const e of alive(c)) chooseMove(run, e);
  startTurn(run);
  return c;
}

function startTurn(run) {
  const c = run.combat;
  const p = c.player;
  c.turn++;
  c.playedThisTurn = 0;
  c.phase = 'player';
  if (p.st.bank) delete p.st.bank;
  else p.block = 0;
  c.flame = Math.max(0, flameOf(run) + (p.st.everflame || 0) - (p.st.wane || 0));
  delete p.st.wane;
  if (p.st.scorch) {
    hurt(run, 'p', p.st.scorch, 'scorch');
    p.st.scorch -= 1;
    if (!p.st.scorch) delete p.st.scorch;
    if (c.over) return;
  }
  if (p.st.vigil) gainEmbers(run, p.st.vigil);
  const x = actions(run, null);
  for (const t of trinkets(run)) { t.turnStart?.(x, c.turn); if (c.over) return; }
  const extra = c.turn === 1 ? trinkets(run).reduce((s, t) => s + (t.firstDraw || 0), 0) : 0;
  drawCards(run, HAND_SIZE + extra);
  c.fx.push({ t: 'turn', who: 'p', turn: c.turn });
}

/** Can this card be played now? null when it can, or the reason */
export function whyNot(run, card) {
  const c = run.combat;
  if (!c || c.over || c.phase !== 'player') return 'Not your turn.';
  const { def, cost } = cardStats(card);
  if (def.unplayable) return `${def.name} can’t be played.`;
  if (cost > c.flame) return 'Not enough Flame.';
  if (def.playable && !def.playable(actions(run, null))) return 'You can’t play that yet.';
  return null;
}

export function playCard(run, uid, targetUid = null) {
  const c = run.combat;
  const i = c?.hand.findIndex((h) => h.uid === uid) ?? -1;
  if (i < 0) return { error: 'That card isn’t in your hand.' };
  const card = c.hand[i];
  const why = whyNot(run, card);
  if (why) return { error: why };
  const { def, v, cost, burns } = cardStats(card);
  let target = null;
  if (def.target === 'enemy') {
    target = c.enemies.find((e) => e.uid === targetUid && !e.dead) || (alive(c).length === 1 ? alive(c)[0] : null);
    if (!target) return { error: 'Choose an enemy.' };
  }
  c.flame -= cost;
  c.hand.splice(i, 1);
  c.fx.push({ t: 'play', uid: card.uid, id: card.id, target: target?.uid || null, type: def.type });
  const x = actions(run, target, { card: true, attack: def.type === 'attack' });
  def.play(x, v);
  c.playedThisTurn++;
  run.stats.played++;
  // where the card goes once it has done its work
  if (def.type === 'charm') c.fx.push({ t: 'charm', uid: card.uid });
  else if (burns) {
    c.burnt.push(card);
    c.fx.push({ t: 'burn', uid: card.uid });
    for (const t of trinkets(run)) t.onBurn?.(actions(run, null));
  } else c.discard.push(card);
  if (!c.over) for (const t of trinkets(run)) t.afterPlay?.(actions(run, null), card);
  return { ok: true };
}

export function drinkTincture(run, slot, targetUid = null) {
  const c = run.combat;
  const id = run.tinctures[slot];
  const def = TINCTURES[id];
  if (!def) return { error: 'That bottle is empty.' };
  if (!c || c.over || c.phase !== 'player') {
    if (!def.anywhere) return { error: 'Only in a fight.' };
    run.tinctures[slot] = null;
    if (id === 'drippings') run.hp = Math.min(run.maxHp, run.hp + Math.round(run.maxHp * 0.2));
    return { ok: true };
  }
  let target = null;
  if (def.target === 'enemy') {
    target = c.enemies.find((e) => e.uid === targetUid && !e.dead) || (alive(c).length === 1 ? alive(c)[0] : null);
    if (!target) return { error: 'Choose an enemy.' };
  }
  run.tinctures[slot] = null;
  c.fx.push({ t: 'tincture', id, target: target?.uid || null });
  def.use(actions(run, target));
  return { ok: true };
}

function decay(t) {
  for (const s of ['brittle', 'dim']) if (t.st[s]) { t.st[s] -= 1; if (!t.st[s]) delete t.st[s]; }
}

export function endTurn(run) {
  const c = run.combat;
  if (!c || c.over || c.phase !== 'player') return { error: 'Not your turn.' };
  const p = c.player;
  if (p.st.hearth) gainBlock(run, 'p', p.st.hearth);
  for (const t of trinkets(run)) t.turnEnd?.(actions(run, null));
  // the hand: Soot hurts and burns away, Retain stays, the Hourglass keeps the leftmost card
  const keepN = trinkets(run).reduce((s, t) => s + (t.keep || 0), 0);
  let kept = 0;
  const stay = [];
  for (const card of c.hand) {
    const { def } = cardStats(card);
    if (card.id === 'soot') {
      hurt(run, 'p', 2, 'loss');
      c.burnt.push(card);
      c.fx.push({ t: 'burn', uid: card.uid });
      continue;
    }
    if (def.retain) { stay.push(card); continue; }
    if (kept < keepN && !def.unplayable) { kept++; stay.push(card); continue; }
    c.discard.push(card);
  }
  c.hand = stay;
  c.fx.push({ t: 'discard' });
  if (c.over) return { ok: true };
  decay(p);
  c.phase = 'enemy';
  enemyTurn(run);
  return { ok: true };
}

function perform(run, e) {
  const c = run.combat;
  const def = ENEMIES[e.kind];
  const m = def.moves[e.move];
  c.fx.push({ t: 'act', who: e.uid, move: e.move, name: m.name, attack: !!m.atk });
  if (m.block) gainBlock(run, e, m.block);
  for (const [s, n] of Object.entries(m.buff || {})) applyStatus(run, e, s, n);
  for (const [s, n] of Object.entries(m.buffAll || {})) for (const o of alive(c)) applyStatus(run, o, s, n);
  if (m.heal) heal(run, e, m.heal);
  if (m.atk) for (let h = 0; h < (m.hits || 1) && !c.over && !e.dead; h++) hurt(run, 'p', calcDamage(e.st, c.player.st, m.atk), 'attack', e);
  if (c.over) return;
  for (const [s, n] of Object.entries(m.debuff || {})) applyStatus(run, 'p', s, n);
  if (m.add) addCards(run, m.add[0], m.add[1], m.add[2]);
  if (m.summon) {
    const [kind, n] = m.summon;
    for (let i = 0; i < n && alive(c).length < MAX_FOES; i++) {
      const s = makeEnemy(run, kind);
      c.enemies.splice(c.enemies.indexOf(e), 0, s);
      chooseMove(run, s);
      c.fx.push({ t: 'summon', who: s.uid });
    }
  }
}

function enemyTurn(run) {
  const c = run.combat;
  const acting = alive(c);
  for (const e of acting) {
    if (c.over) return;
    if (e.dead) continue;
    e.block = 0;
    if (e.st.scorch) {
      hurt(run, e, e.st.scorch, 'scorch');
      e.st.scorch -= 1;
      if (!e.st.scorch) delete e.st.scorch;
      if (e.dead || c.over) continue;
    }
    perform(run, e);
    e.hist.push(e.move);
    if (e.hist.length > 8) e.hist.shift();
    e.turn++;
  }
  if (c.over) return;
  for (const e of alive(c)) {
    decay(e);
    if (e.st.grow) applyStatus(run, e, 'blaze', e.st.grow);
  }
  for (const e of alive(c)) if (acting.includes(e)) chooseMove(run, e);
  startTurn(run);
}

export const aliveEnemies = alive;
export const isCombatOver = (run) => run.combat?.over || null;
export { CARDS };
