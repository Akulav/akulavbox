// A fight on screen. The rules are in engine/combat.js; this draws Maren, her foes and her hand,
// takes her moves (drag a card onto a foe or up out of the hand, or tap a card and then a foe; keys
// 1–9, E to end the turn), and plays back what happened (run.combat.fx) as animations: cards flying,
// hits, Ward, statuses, deaths. Then it hands control back to main.js to save.
import { cardStats } from '../data/cards.js';
import { ENEMIES } from '../data/enemies.js';
import { STATUSES } from '../data/statuses.js';
import { TINCTURES } from '../data/trinkets.js';
import { BOSS_LINES } from '../data/story.js';
import { playCard, endTurn, drinkTincture, intentOf, whyNot, aliveEnemies } from '../engine/combat.js';
import { creatureSvg } from '../gfx/creatures.js';
import { glyph } from '../gfx/art.js';
import { burst, comet, burnAway, center } from '../gfx/fx.js';
import { motionOn, wait, animate } from '../motion.js';
import { cardHtml, cardText } from './card-view.js';
import { $, $$, esc, toast, hideTip } from './dom.js';

let run = null;
let hooks = null;
let root = null;
let busy = false;
let selected = null; // uid of the chosen card
let aimTincture = null; // a tincture slot waiting for a target
let drag = null;

const unitEl = (who) => root?.querySelector(`.unit[data-who="${who}"]`);
const handEl = () => root?.querySelector('.hand');

export function mountCombat(el, theRun, theHooks) {
  run = theRun; hooks = theHooks; root = el;
  selected = null; aimTincture = null; busy = false;
  el.innerHTML = `<section class="screen combat-screen">
    <div class="stage">
      <div class="side hero-side"></div>
      <div class="side foes"></div>
    </div>
    <div class="table">
      <div class="reserve">
        <div class="flame-orb" data-tip="<b>Flame</b><br>Spent to play cards. Refilled every turn."><span class="fv"></span></div>
        <div class="embers" data-tip="<b>Embers</b><br>Kept for the whole fight (up to 9). Some cards spend them."></div>
      </div>
      <button class="pile draw" data-pile="draw" data-tip="Draw pile">${glyph('draw', { size: 18 })}<b></b></button>
      <div class="hand" role="list" aria-label="Your hand"></div>
      <div class="piles-r">
        <button class="pile discard" data-pile="discard" data-tip="Discard pile">${glyph('discard', { size: 18 })}<b></b></button>
        <button class="pile burnt" data-pile="burnt" data-tip="Burnt: gone for this fight">${glyph('burnt', { size: 16 })}<b></b></button>
      </div>
      <button class="end-turn" data-act="end-turn">End turn <kbd>E</kbd></button>
    </div>
    <p class="hint" aria-live="polite"></p>
    <svg class="aim" aria-hidden="true"><defs><marker id="aimhead" viewBox="0 0 10 10" refX="5" refY="5" markerWidth="5" markerHeight="5" orient="auto-start-reverse"><path d="M0 0 L10 5 L0 10z" fill="#ffd27a"/></marker></defs><path d="" marker-end="url(#aimhead)"/></svg>
    <div class="banner" aria-live="assertive"></div>
  </section>`;
  root.querySelector('.hero-side').innerHTML = unitHtml('p', creatureSvg('hero'), 'Maren', 'hero');
  bind();
  sync(true);
  // a fight that was saved mid-way may already be over
  if (run.combat.over) setTimeout(() => hooks.onOver(), 50);
  else if (run.combat.turn === 1 && !run.combat.fx.some((f) => f.t === 'play')) {
    run.combat.fx = [];
    const c = run.combat;
    banner(c.kind === 'boss' ? ENEMIES[c.foes[0]].name : c.kind === 'elite' ? 'An elite foe' : 'Your turn', 900);
    const boss = c.kind === 'boss' && c.enemies.find((e) => e.kind === c.foes[0]);
    if (boss && BOSS_LINES[boss.kind]) setTimeout(() => say(boss.uid, BOSS_LINES[boss.kind]), motionOn() ? 900 : 0);
  } else run.combat.fx = [];
}

export const unmountCombat = () => { root = null; document.removeEventListener('keydown', onKey); };

function unitHtml(who, svg, name, cls, size = '') {
  return `<div class="unit ${cls} ${size}" data-who="${who}" ${cls === 'foe' ? 'role="button" tabindex="0"' : ''} aria-label="${esc(name)}">
    <div class="intent"></div>
    <div class="sprite">${svg}</div>
    <div class="meter"><div class="block-badge" hidden>${glyph('shield', { size: 14 })}<b></b></div><div class="bar"><i class="ghost"></i><i class="fill"></i><span></span></div></div>
    <div class="sts"></div>
    <p class="uname">${esc(name)}</p>
  </div>`;
}

// ---------- drawing the state ----------

function statusChips(st) {
  return Object.entries(st).filter(([, n]) => n).map(([k, n]) => {
    const s = STATUSES[k];
    if (!s) return '';
    return `<span class="st${s.bad ? ' bad' : ''}" style="--c:${s.color}" data-st="${k}" data-tip="<b>${s.name}</b><br>${esc(s.text(n))}">${glyph(s.glyph, { size: 12 })}<b>${n}</b></span>`;
  }).join('');
}

function setBar(el, hp, max, block) {
  if (!el) return;
  const fill = el.querySelector('.fill');
  const ghost = el.querySelector('.ghost');
  const pct = Math.max(0, Math.min(100, (hp / max) * 100));
  fill.style.width = `${pct}%`;
  ghost.style.width = `${pct}%`;
  el.querySelector('.bar span').textContent = `${Math.max(0, hp)} / ${max}`;
  const badge = el.querySelector('.block-badge');
  badge.hidden = !block;
  badge.querySelector('b').textContent = block;
  el.querySelector('.bar').classList.toggle('warded', block > 0);
}

function intentHtml(e) {
  return intentOf(run, e).map((i) => {
    const icon = { attack: 'sword', defend: 'shield', buff: 'up', debuff: 'moon', summon: 'summon' }[i.type];
    const num = i.type === 'attack' ? `${i.dmg}${i.hits > 1 ? `×${i.hits}` : ''}` : '';
    const tipText = i.type === 'attack' ? `Will attack for ${i.dmg}${i.hits > 1 ? `, ${i.hits} times` : ''}.` : { defend: 'Will gain Ward.', buff: 'Will strengthen.', debuff: 'Will weaken you.', summon: 'Will call for help.' }[i.type];
    return `<span class="it it-${i.type}" data-tip="<b>${esc(i.name)}</b><br>${tipText}">${glyph(icon, { size: 16 })}${num ? `<b>${num}</b>` : ''}</span>`;
  }).join('');
}

function syncUnits(fresh = false) {
  const c = run.combat;
  const p = c.player;
  const hero = unitEl('p');
  setBar(hero, p.hp, run.maxHp, p.block);
  hero.querySelector('.sts').innerHTML = statusChips(p.st);
  const foes = root.querySelector('.foes');
  for (const e of c.enemies) {
    let el = unitEl(e.uid);
    if (!el) {
      if (e.dead) continue;
      const def = ENEMIES[e.kind];
      foes.insertAdjacentHTML('beforeend', unitHtml(e.uid, creatureSvg(def.art, { flip: foes.children.length % 2 }), e.name, 'foe', `size-${def.size}`));
      el = unitEl(e.uid);
      if (!fresh) { el.classList.add('entering'); setTimeout(() => el?.classList.remove('entering'), 700); }
    }
    if (e.dead) { if (!el.classList.contains('dying')) el.remove(); continue; }
    setBar(el, e.hp, e.max, e.block);
    el.querySelector('.sts').innerHTML = statusChips(e.st);
    el.querySelector('.intent').innerHTML = c.phase === 'player' ? intentHtml(e) : '';
  }
  // keep the order of the fight's list (summons go before their summoner)
  for (const e of c.enemies) { const el = unitEl(e.uid); if (el) foes.appendChild(el); }
}

function syncReserve() {
  const c = run.combat;
  root.querySelector('.fv').textContent = c.flame;
  root.querySelector('.flame-orb').classList.toggle('empty', c.flame === 0);
  root.querySelector('.embers').innerHTML = Array.from({ length: 9 }, (_, i) => `<i class="${i < c.embers ? 'on' : ''}"></i>`).join('') + `<b>${c.embers}</b>`;
  root.querySelector('.pile.draw b').textContent = c.draw.length;
  root.querySelector('.pile.discard b').textContent = c.discard.length;
  root.querySelector('.pile.burnt b').textContent = c.burnt.length;
  root.querySelector('.pile.burnt').hidden = !c.burnt.length;
  const end = root.querySelector('.end-turn');
  end.disabled = c.phase !== 'player' || !!c.over;
  const anyPlayable = c.hand.some((h) => !whyNot(run, h));
  end.classList.toggle('glow', c.phase === 'player' && !anyPlayable);
  hooks.onHud?.();
}

/** The fan of cards: x, y and tilt of each */
function fan(n, width, cw) {
  const step = n > 1 ? Math.min(cw * 0.95, (width - cw * 1.15) / (n - 1)) : 0;
  return Array.from({ length: n }, (_, i) => {
    const k = i - (n - 1) / 2;
    return { x: k * step, y: Math.abs(k) ** 1.6 * 3.2, r: k * Math.min(5, 26 / Math.max(n, 1)) };
  });
}

function relPos(el, to) {
  const a = el.getBoundingClientRect();
  const b = to.getBoundingClientRect();
  return { x: a.left + a.width / 2 - (b.left + b.width / 2), y: a.top + a.height / 2 - (b.top + b.height * 0.5) };
}

function syncHand() {
  const c = run.combat;
  const hand = handEl();
  const cw = parseFloat(getComputedStyle(hand).getPropertyValue('--cw')) || 120;
  const spots = fan(c.hand.length, hand.clientWidth, cw);
  const keep = new Set(c.hand.map((h) => h.uid));
  // cards that left the hand go to the discard pile
  for (const el of $$('.card', hand)) {
    if (keep.has(el.dataset.uid)) continue;
    const to = relPos(root.querySelector('.pile.discard'), hand);
    el.style.setProperty('--x', `${to.x}px`); el.style.setProperty('--y', `${to.y}px`); el.style.setProperty('--r', '20deg');
    el.classList.add('leaving');
    setTimeout(() => el.remove(), motionOn() ? 320 : 0);
  }
  c.hand.forEach((card, i) => {
    let el = hand.querySelector(`.card[data-uid="${card.uid}"]`);
    const html = cardHtml(card, { run, cls: 'in-hand' });
    if (!el) {
      hand.insertAdjacentHTML('beforeend', html);
      el = hand.lastElementChild;
      const from = relPos(root.querySelector('.pile.draw'), hand);
      el.style.setProperty('--x', `${from.x}px`); el.style.setProperty('--y', `${from.y}px`); el.style.setProperty('--r', '-30deg');
      el.classList.add('arriving');
      el.style.transitionDelay = motionOn() ? `${i * 45}ms` : '0ms';
      el.getBoundingClientRect(); // start from the pile
      requestAnimationFrame(() => el && el.classList.remove('arriving'));
      setTimeout(() => { if (el) el.style.transitionDelay = ''; }, 600);
    } else {
      // refresh numbers and playability without replacing the element
      const tmp = document.createElement('div');
      tmp.innerHTML = html;
      const fresh = tmp.firstElementChild;
      el.className = fresh.className + (el.classList.contains('selected') ? ' selected' : '') + (el.classList.contains('leaving') ? ' leaving' : '');
      el.querySelector('.c-text span').innerHTML = fresh.querySelector('.c-text span').innerHTML;
    }
    el.classList.toggle('playable', !whyNot(run, card));
    el.style.setProperty('--x', `${spots[i].x}px`);
    el.style.setProperty('--y', `${spots[i].y}px`);
    el.style.setProperty('--r', `${spots[i].r}deg`);
    el.style.zIndex = String(10 + i);
    hand.appendChild(el);
  });
}

function sync(fresh = false) {
  if (!root) return;
  syncUnits(fresh);
  syncReserve();
  syncHand();
  hint();
}

function hint(text = null) {
  const el = root?.querySelector('.hint');
  if (!el) return;
  if (text !== null) { el.textContent = text; return; }
  if (aimTincture !== null) el.textContent = 'Choose an enemy for the tincture.';
  else if (selected) {
    const card = run.combat.hand.find((h) => h.uid === selected);
    el.textContent = card && cardStats(card).def.target === 'enemy' ? 'Choose an enemy.' : 'Tap the card again (or drag it up) to play it.';
  } else el.textContent = '';
}

// ---------- input ----------

function bind() {
  const hand = handEl();
  hand.addEventListener('pointerdown', onCardDown);
  root.querySelector('.stage').addEventListener('click', onStageClick);
  root.querySelector('.end-turn').addEventListener('click', () => doEndTurn());
  root.querySelector('.stage').addEventListener('pointerover', (e) => {
    const foe = e.target.closest('.foe');
    if (selected && foe) previewOn(foe.dataset.who);
  });
  root.querySelector('.stage').addEventListener('pointerout', (e) => { if (e.target.closest('.foe') && selected) previewOn(null); });
  for (const b of $$('.pile', root)) b.addEventListener('click', () => hooks.showPile(b.dataset.pile));
  document.addEventListener('keydown', onKey);
}

function previewOn(targetUid) {
  const card = run.combat.hand.find((h) => h.uid === selected);
  const el = handEl()?.querySelector(`.card[data-uid="${selected}"]`);
  if (!card || !el) return;
  const target = run.combat.enemies.find((e) => e.uid === targetUid) || null;
  el.querySelector('.c-text span').innerHTML = cardText(card, run, target);
  $$('.foe', root).forEach((f) => f.classList.toggle('targeted', f.dataset.who === targetUid));
}

function select(uid) {
  selected = uid;
  aimTincture = null;
  $$('.card', handEl()).forEach((el) => el.classList.toggle('selected', el.dataset.uid === uid));
  const card = run.combat.hand.find((h) => h.uid === uid);
  root.querySelector('.combat-screen').classList.toggle('aiming', !!card && cardStats(card).def.target === 'enemy');
  if (!uid) $$('.foe', root).forEach((f) => f.classList.remove('targeted'));
  hint();
}

function onCardDown(e) {
  const el = e.target.closest('.card');
  if (!el || busy || e.button > 0) return;
  hideTip();
  const card = run.combat.hand.find((h) => h.uid === el.dataset.uid);
  if (!card) return;
  e.preventDefault();
  drag = { el, card, x0: e.clientX, y0: e.clientY, moved: false, id: e.pointerId, targeted: cardStats(card).def.target === 'enemy' };
  el.setPointerCapture(e.pointerId);
  el.addEventListener('pointermove', onCardMove);
  el.addEventListener('pointerup', onCardUp, { once: true });
  el.addEventListener('pointercancel', onCardCancel, { once: true });
}

function foeAt(x, y) {
  const under = document.elementsFromPoint(x, y).find((n) => n.closest?.('.foe'));
  return under ? under.closest('.foe') : null;
}

function onCardMove(e) {
  if (!drag) return;
  const dx = e.clientX - drag.x0, dy = e.clientY - drag.y0;
  if (!drag.moved && Math.hypot(dx, dy) < 10) return;
  if (!drag.moved) {
    drag.moved = true;
    select(drag.card.uid);
    drag.el.classList.add('dragging');
  }
  if (drag.targeted) {
    // the card rises; an arrow follows the pointer
    const r = drag.el.getBoundingClientRect();
    const sx = r.left + r.width / 2, sy = r.top + 8;
    const mx = (sx + e.clientX) / 2, my = Math.min(sy, e.clientY) - 80;
    const path = root.querySelector('.aim path');
    path.setAttribute('d', `M${sx} ${sy} Q${mx} ${my} ${e.clientX} ${e.clientY}`);
    root.querySelector('.aim').classList.add('on');
    const foe = foeAt(e.clientX, e.clientY);
    previewOn(foe?.dataset.who || null);
    root.querySelector('.aim').classList.toggle('locked', !!foe);
  } else {
    drag.el.style.setProperty('--dx', `${dx}px`);
    drag.el.style.setProperty('--dy', `${dy}px`);
    drag.el.classList.toggle('will-play', e.clientY < handEl().getBoundingClientRect().top - 20);
  }
}

function endDrag() {
  if (!drag) return;
  drag.el.removeEventListener('pointermove', onCardMove);
  drag.el.classList.remove('dragging', 'will-play');
  drag.el.style.removeProperty('--dx');
  drag.el.style.removeProperty('--dy');
  root?.querySelector('.aim')?.classList.remove('on', 'locked');
  drag = null;
}

function onCardCancel() { endDrag(); select(null); }

function onCardUp(e) {
  const d = drag;
  if (!d) return;
  const { card, moved, targeted } = d;
  if (!moved) {
    endDrag();
    // a tap: choose the card, or play it when it is already chosen and needs no target
    if (selected === card.uid && !targeted) return tryPlay(card.uid, null);
    if (selected === card.uid) return select(null);
    const why = whyNot(run, card);
    if (why) { toast(why); return; }
    if (targeted && aliveEnemies(run.combat).length === 1) return tryPlay(card.uid, aliveEnemies(run.combat)[0].uid);
    return select(card.uid);
  }
  if (targeted) {
    const foe = foeAt(e.clientX, e.clientY);
    endDrag();
    if (foe) return tryPlay(card.uid, foe.dataset.who);
    return select(null);
  }
  const play = e.clientY < handEl().getBoundingClientRect().top - 20;
  endDrag();
  if (play) return tryPlay(card.uid, null);
  select(null);
}

function onStageClick(e) {
  if (busy) return;
  const foe = e.target.closest('.foe');
  if (aimTincture !== null && foe) { const slot = aimTincture; aimTincture = null; return doTincture(slot, foe.dataset.who); }
  if (selected && foe) {
    const card = run.combat.hand.find((h) => h.uid === selected);
    if (card && cardStats(card).def.target === 'enemy') return tryPlay(selected, foe.dataset.who);
  }
  if (!foe && (selected || aimTincture !== null)) { aimTincture = null; select(null); }
}

function onKey(e) {
  if (!root || busy || e.target.closest?.('input, textarea, [role="dialog"]') || document.querySelector('.overlay')) return;
  const c = run.combat;
  if (e.key === 'e' || e.key === 'E') { e.preventDefault(); doEndTurn(); return; }
  if (e.key === 'Escape') { aimTincture = null; select(null); return; }
  const k = Number(e.key);
  if (k >= 1 && k <= 9 && c.hand[k - 1]) {
    const card = c.hand[k - 1];
    const why = whyNot(run, card);
    if (why) { toast(why); return; }
    if (selected === card.uid && cardStats(card).def.target !== 'enemy') return tryPlay(card.uid, null);
    if (cardStats(card).def.target === 'enemy' && aliveEnemies(c).length === 1) return tryPlay(card.uid, aliveEnemies(c)[0].uid);
    select(card.uid);
    return;
  }
  // a chosen card that needs a target: arrows pick, Enter plays
  if (selected && ['ArrowLeft', 'ArrowRight', 'Enter'].includes(e.key)) {
    const foes = aliveEnemies(c);
    const cur = foes.findIndex((f) => unitEl(f.uid)?.classList.contains('targeted'));
    if (e.key === 'Enter') { if (cur >= 0) tryPlay(selected, foes[cur].uid); return; }
    const nextI = (cur + (e.key === 'ArrowRight' ? 1 : foes.length - 1)) % foes.length;
    previewOn(foes[Math.max(0, nextI)].uid);
  }
}

// ---------- doing things ----------

async function tryPlay(uid, targetUid) {
  if (busy) return;
  const c = run.combat;
  const card = c.hand.find((h) => h.uid === uid);
  if (!card) return;
  const why = whyNot(run, card);
  if (why) { toast(why); select(null); return; }
  const { def, burns } = cardStats(card);
  if (def.target === 'enemy' && !targetUid && aliveEnemies(c).length > 1) { select(uid); return; }
  busy = true;
  select(null);
  const el = handEl().querySelector(`.card[data-uid="${uid}"]`);
  const res = playCard(run, uid, targetUid);
  if (res.error) { toast(res.error); busy = false; sync(); return; }
  // the card flies up toward its target and fades, then the effects land
  if (el) {
    const hand = handEl();
    const tgt = targetUid ? unitEl(targetUid) : null;
    const to = tgt ? relPos(tgt, hand) : { x: 0, y: -hand.getBoundingClientRect().height * 1.4 };
    el.classList.add('played');
    el.style.setProperty('--x', `${to.x * 0.55}px`);
    el.style.setProperty('--y', `${to.y * 0.6}px`);
    el.style.setProperty('--r', '0deg');
    if (tgt && def.type === 'attack') {
      await wait(140);
      const a = center(el), b = center(tgt);
      await comet(a.x, a.y, b.x, b.y, { color: 'fire', ms: 220 });
    } else await wait(200);
    if (burns || def.type === 'charm') burnAway(el.getBoundingClientRect());
    el.remove();
  }
  await playFx();
  busy = false;
  after();
}

async function doEndTurn() {
  if (busy || run.combat.phase !== 'player' || run.combat.over) return;
  busy = true;
  select(null);
  const res = endTurn(run);
  if (res.error) { busy = false; return; }
  await playFx();
  busy = false;
  after();
}

/** A tincture from the top bar (main.js) */
export async function useTinctureInFight(slot) {
  if (!root || busy) return false;
  const id = run.tinctures[slot];
  const def = TINCTURES[id];
  if (!def) return false;
  if (def.target === 'enemy' && aliveEnemies(run.combat).length > 1) {
    aimTincture = slot; select(null); aimTincture = slot; hint();
    return true;
  }
  await doTincture(slot, aliveEnemies(run.combat)[0]?.uid);
  return true;
}

async function doTincture(slot, targetUid) {
  busy = true;
  const res = drinkTincture(run, slot, targetUid);
  if (res.error) { toast(res.error); busy = false; return; }
  hooks.onHud?.();
  await playFx();
  busy = false;
  after();
}

function after() {
  if (!root) return;
  run.combat.fx = [];
  sync();
  hooks.onChange();
  if (run.combat.over) hooks.onOver();
}

// ---------- playing back what happened ----------

function floatText(who, text, cls) {
  const u = unitEl(who);
  const stage = root?.querySelector('.stage');
  if (!u || !stage) return;
  const r = u.querySelector('.sprite').getBoundingClientRect();
  const s = stage.getBoundingClientRect();
  const el = document.createElement('div');
  el.className = `float ${cls}`;
  el.textContent = text;
  el.style.left = `${r.left - s.left + r.width / 2 + (Math.random() - 0.5) * 30}px`;
  el.style.top = `${r.top - s.top + r.height * 0.35}px`;
  stage.appendChild(el);
  setTimeout(() => el.remove(), motionOn() ? 1100 : 700);
}

/** A speech bubble over a unit, for a few seconds */
function say(who, text) {
  const u = unitEl(who);
  if (!u) return;
  u.querySelector('.speech')?.remove();
  const b = document.createElement('p');
  b.className = 'speech';
  b.textContent = text;
  u.appendChild(b);
  setTimeout(() => b.remove(), 4200);
}

function banner(text, ms = 800) {
  const b = root?.querySelector('.banner');
  if (!b) return Promise.resolve();
  b.textContent = text;
  b.classList.remove('show');
  b.getBoundingClientRect();
  b.classList.add('show');
  return wait(ms).then(() => b.classList.remove('show'));
}

async function playFx() {
  const c = run.combat;
  const list = c.fx.splice(0);
  let enemyPhase = false;
  for (const f of list) {
    if (!root) return;
    const u = f.who ? unitEl(f.who) : null;
    switch (f.t) {
      case 'hit': {
        if (!u) break;
        const pt = center(u.querySelector('.sprite'));
        const max = f.who === 'p' ? run.maxHp : c.enemies.find((e) => e.uid === f.who)?.max || 1;
        if (f.amount > 0) {
          u.classList.remove('hurt'); u.getBoundingClientRect(); u.classList.add('hurt');
          burst(pt.x, pt.y, f.kind === 'scorch' ? 'fire' : 'hit', f.amount >= 15 ? 1.4 : 1);
          floatText(f.who, `-${f.amount}`, f.kind === 'scorch' ? 'dmg scorch' : 'dmg');
          if (f.who === 'p' && f.amount >= 8) shake(f.amount);
        } else if (f.blocked) { burst(pt.x, pt.y, 'ward', 0.6); floatText(f.who, 'Blocked', 'blocked'); }
        if (f.blocked && f.block === 0) burst(pt.x, pt.y, 'shatter', 0.8);
        setBar(u, f.hp, max, f.block);
        if (f.who === 'p') hooks.onHud?.(f.hp);
        await wait(f.kind === 'scorch' ? 260 : 150);
        break;
      }
      case 'ward': {
        if (!u) break;
        const pt = center(u.querySelector('.sprite'));
        burst(pt.x, pt.y, 'ward');
        floatText(f.who, `+${f.n}`, 'ward');
        const badge = u.querySelector('.block-badge');
        badge.hidden = false; badge.querySelector('b').textContent = f.block;
        u.querySelector('.bar').classList.add('warded');
        animate(badge, [{ transform: 'scale(1.6)' }, { transform: 'scale(1)' }], { duration: 260, easing: 'ease-out' });
        await wait(110);
        break;
      }
      case 'status': {
        if (!u) break;
        const s = STATUSES[f.st];
        const pt = center(u.querySelector('.sprite'));
        burst(pt.x, pt.y, s?.bad ? (f.st === 'scorch' ? 'fire' : 'dark') : 'embers', 0.6);
        floatText(f.who, `${s?.name || f.st} ${f.n > 0 ? '+' : ''}${f.n}`, s?.bad ? 'debuff' : 'buff');
        const unit = f.who === 'p' ? c.player : c.enemies.find((e) => e.uid === f.who);
        if (unit) u.querySelector('.sts').innerHTML = statusChips(unit.st);
        await wait(100);
        break;
      }
      case 'veiled': if (u) floatText(f.who, 'Veiled', 'buff'); await wait(120); break;
      case 'heal': {
        if (!u) break;
        const pt = center(u.querySelector('.sprite'));
        burst(pt.x, pt.y, 'heal');
        floatText(f.who, `+${f.n}`, 'heal');
        const max = f.who === 'p' ? run.maxHp : c.enemies.find((e) => e.uid === f.who)?.max || 1;
        const unit = f.who === 'p' ? c.player : c.enemies.find((e) => e.uid === f.who);
        setBar(u, f.hp, max, unit?.block || 0);
        if (f.who === 'p') hooks.onHud?.(f.hp);
        await wait(150);
        break;
      }
      case 'revive': {
        if (!u) break;
        const pt = center(u.querySelector('.sprite'));
        burst(pt.x, pt.y, 'heal', 2);
        floatText('p', 'Phial of Dawn!', 'heal');
        setBar(u, f.hp, run.maxHp, 0);
        await wait(500);
        break;
      }
      case 'die': {
        if (!u) break;
        const pt = center(u.querySelector('.sprite'));
        u.classList.add('dying');
        burst(pt.x, pt.y, 'death');
        await wait(f.who === 'p' ? 900 : 420);
        if (f.who !== 'p') setTimeout(() => u.remove(), motionOn() ? 500 : 0);
        break;
      }
      case 'flee': if (u) { u.classList.add('dying'); setTimeout(() => u.remove(), motionOn() ? 500 : 0); } break;
      case 'act': {
        if (!enemyPhase) { enemyPhase = true; $$('.foe .intent', root).forEach((i) => { i.innerHTML = ''; }); await banner('Their turn', 520); }
        if (!u) break;
        u.classList.add('acting');
        floatText(f.who, f.name, 'move');
        if (f.attack) await animate(u.querySelector('.sprite'), [{ transform: 'translateX(0)' }, { transform: 'translateX(-46px) scale(1.06)' }, { transform: 'translateX(0)' }], { duration: 320, easing: 'cubic-bezier(.5,0,.3,1)' });
        else await animate(u.querySelector('.sprite'), [{ transform: 'scale(1)' }, { transform: 'scale(1.08)' }, { transform: 'scale(1)' }], { duration: 300 });
        u.classList.remove('acting');
        break;
      }
      case 'say': if (u) floatText(f.who, f.text, 'move'); await wait(300); break;
      case 'summon': {
        syncUnits();
        const s = unitEl(f.who);
        if (s) { const pt = center(s.querySelector('.sprite')); burst(pt.x, pt.y, 'summon'); }
        await wait(260);
        break;
      }
      case 'embers': {
        syncReserve();
        const em = root.querySelector('.embers');
        const pt = center(em);
        if (f.n > 0) burst(pt.x, pt.y, 'embers');
        animate(em, [{ transform: 'scale(1.15)' }, { transform: 'scale(1)' }], { duration: 240 });
        await wait(60);
        break;
      }
      case 'flame': syncReserve(); animate(root.querySelector('.flame-orb'), [{ transform: 'scale(1.25)' }, { transform: 'scale(1)' }], { duration: 300 }); break;
      case 'strip': if (u) { const pt = center(u.querySelector('.sprite')); burst(pt.x, pt.y, 'shatter'); u.querySelector('.block-badge').hidden = true; } await wait(120); break;
      case 'addcard': {
        const pile = root.querySelector(f.pile === 'draw' ? '.pile.draw' : '.pile.discard');
        animate(pile, [{ transform: 'scale(1.3)' }, { transform: 'scale(1)' }], { duration: 300 });
        floatText('p', `+${f.n} ${f.id === 'dread' ? 'Dread' : 'Soot'}`, 'debuff');
        await wait(160);
        break;
      }
      case 'tincture': {
        const tgt = f.target ? unitEl(f.target) : unitEl('p');
        if (tgt) { const pt = center(tgt.querySelector('.sprite')); burst(pt.x, pt.y, f.target ? 'fire' : 'heal', 0.8); }
        await wait(120);
        break;
      }
      case 'shuffle': animate(root.querySelector('.pile.draw'), [{ transform: 'rotate(-10deg) scale(1.2)' }, { transform: 'none' }], { duration: 350 }); break;
      case 'turn': {
        syncUnits(); syncReserve(); syncHand();
        if (f.turn > 1) await banner('Your turn', 650);
        break;
      }
      case 'discard': syncHand(); break;
      default: break;
    }
  }
  if (c.over === 'won') await banner('Victory', 900);
  else if (c.over === 'lost') await banner('Your light goes out', 1300);
}

function shake(amount) {
  if (!motionOn()) return;
  const st = root?.querySelector('.stage');
  const k = Math.min(12, 3 + amount / 3);
  animate(st, [{ transform: 'translate(0,0)' }, { transform: `translate(${-k}px, ${k / 2}px)` }, { transform: `translate(${k}px, ${-k / 3}px)` }, { transform: `translate(${-k / 2}px, 0)` }, { transform: 'translate(0,0)' }], { duration: 320 });
}

/** Re-lay the hand (a resize) */
export function relayout() { if (root && run?.combat) syncHand(); }
