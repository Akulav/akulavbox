// Every screen but the map and the fights, as HTML. Buttons carry data-act (and data-*) for main.js.
import { CARDS, canUpgrade } from '../data/cards.js';
import { TRINKETS, TINCTURES } from '../data/trinkets.js';
import { ACTS } from '../data/enemies.js';
import { CHAPTERS, MEMORIES, GLOOM } from '../data/story.js';
import { eventOf, restHeal } from '../engine/run.js';
import { unread, latestChapter, score } from '../engine/meta.js';
import { glyph, bottle } from '../gfx/art.js';
import { creatureSvg } from '../gfx/creatures.js';
import { cardHtml } from './card-view.js';
import { trinketTip } from './hud.js';
import { esc } from './dom.js';

const btn = (act, label, { cls = '', data = '', disabled = false, icon = '' } = {}) => `<button class="btn ${cls}" data-act="${act}" ${data} ${disabled ? 'disabled' : ''}>${icon ? glyph(icon, { size: 18 }) : ''}<span>${label}</span></button>`;

const bigFlame = () => `<svg class="big-flame" viewBox="0 0 120 160" aria-hidden="true"><defs>
  <radialGradient id="bf1" cx=".5" cy=".8" r=".8"><stop offset="0" stop-color="#fffbe8"/><stop offset=".35" stop-color="#ffd27a"/><stop offset=".75" stop-color="#ff7a3d"/><stop offset="1" stop-color="#c43a2a" stop-opacity=".2"/></radialGradient>
  <radialGradient id="bf2"><stop offset="0" stop-color="#ffb35c" stop-opacity=".6"/><stop offset="1" stop-color="#ffb35c" stop-opacity="0"/></radialGradient></defs>
  <circle cx="60" cy="96" r="60" fill="url(#bf2)" class="flicker-soft"/>
  <g class="flicker" style="transform-origin:60px 150px"><path d="M60 14 C86 50 98 80 96 108 C94 136 78 150 60 150 C42 150 26 136 24 108 C22 80 40 62 48 40 C54 56 60 58 60 14Z" fill="url(#bf1)"/>
  <path d="M60 70 C72 92 76 110 74 124 C72 138 66 144 60 144 C54 144 48 138 46 124 C44 110 50 96 60 70Z" fill="#fffbe8" opacity=".85"/></g>
  <rect x="56" y="148" width="8" height="10" rx="2" fill="#3a2a20"/></svg>`;

// ---------- the title ----------

export function titleHtml(meta, hasRun, gloom) {
  const fresh = unread(meta).length;
  const memories = Object.keys(MEMORIES).length;
  const stats = meta.runs
    ? `${meta.runs} descent${meta.runs === 1 ? '' : 's'} · deepest ${ACTS[meta.best.act]?.short || 'Act I'}${meta.wins ? ` · relit ${meta.wins}×` : ''} · ${meta.memories.length}/${memories} memories`
    : 'Lowmere’s lamps are going out.';
  return `<section class="screen title-screen">
    <div class="title-wrap rise">
      ${bigFlame()}
      <p class="eyebrow">A descent by candlelight</p>
      <h1 class="logo">Wickwright</h1>
      <p class="lede">Build a deck of flame, descend through the Undercroft, and relight the Wick before Lowmere goes dark.</p>
      <div class="menu-col">
        ${hasRun ? btn('continue', 'Continue the descent', { cls: 'primary', icon: 'stairs' }) : ''}
        ${btn('new', hasRun ? 'Begin a new descent' : 'Begin the descent', { cls: hasRun ? '' : 'primary', icon: 'lantern' })}
        ${meta.gloomUnlocked ? `<label class="gloom-pick">Gloom <select data-gloom>${Array.from({ length: meta.gloomUnlocked + 1 }, (_, g) => `<option value="${g}" ${g === gloom ? 'selected' : ''}>${g ? `${g}: ${GLOOM[g - 1].text}` : '0: as it was'}</option>`).join('')}</select></label>` : ''}
        ${btn('journal', `Journal${fresh ? ' <i class="dot" aria-label="new"></i>' : ''}`, { icon: 'book' })}
        ${btn('howto', 'How to play', { icon: 'question' })}
      </div>
      <p class="stats-line">${stats}</p>
    </div>
  </section>`;
}

// ---------- the story, between descents ----------

export function storyHtml(meta) {
  const chapters = unread(meta);
  const last = latestChapter(meta);
  return `<section class="screen story-screen">
    <article class="story rise">
      ${chapters.map((ch) => `<p class="eyebrow">Chapter ${CHAPTERS.indexOf(ch) + 1}</p><h2>${esc(ch.title)}</h2>${ch.text.map((t, i) => `<p class="para" style="--d:${i}">${esc(t)}</p>`).join('')}`).join('<hr>')}
      ${chapters.length ? '<hr>' : ''}
      <p class="sendoff">${esc(last.sendoff)}</p>
      <div class="row-end">${btn('descend', 'Descend', { cls: 'primary', icon: 'stairs' })}</div>
    </article>
  </section>`;
}

// ---------- rewards ----------

export function rewardHtml(run) {
  const r = run.reward;
  const rows = [];
  rows.push(`<button class="loot" data-act="take" data-what="wax" ${r.taken.wax ? 'disabled' : ''}>${glyph('wax', { size: 22 })}<span>${r.wax} wax</span>${r.taken.wax ? '<em>Taken</em>' : ''}</button>`);
  if (r.trinket) rows.push(`<button class="loot" data-act="take" data-what="trinket" ${r.taken.trinket ? 'disabled' : ''} data-tip="${trinketTip(r.trinket)}">${glyph(TRINKETS[r.trinket].glyph, { size: 22 })}<span>${esc(TRINKETS[r.trinket].name)}<small>${esc(TRINKETS[r.trinket].text)}</small></span>${r.taken.trinket ? '<em>Taken</em>' : ''}</button>`);
  if (r.tincture) rows.push(`<button class="loot" data-act="take" data-what="tincture" ${r.taken.tincture ? 'disabled' : ''}>${bottle(TINCTURES[r.tincture].color, 24)}<span>${esc(TINCTURES[r.tincture].name)}<small>${esc(TINCTURES[r.tincture].text)}</small></span>${r.taken.tincture ? '<em>Taken</em>' : ''}</button>`);
  const boss = r.bossTrinkets?.length && !r.taken.bossTrinket
    ? `<h3>Claim one of the boss’s treasures</h3><div class="boss-trinkets">${r.bossTrinkets.map((id, i) => `<button class="loot tall" data-act="take" data-what="bossTrinket" data-i="${i}">${glyph(TRINKETS[id].glyph, { size: 30 })}<span>${esc(TRINKETS[id].name)}<small>${esc(TRINKETS[id].text)}</small></span></button>`).join('')}</div>` : '';
  const cards = !r.taken.card
    ? `<h3>Add a card to your deck</h3><div class="card-row">${r.cards.map((c, i) => `<div class="pickable" data-act="take" data-what="card" data-i="${i}">${cardHtml({ uid: `r${i}`, ...c })}</div>`).join('')}</div>
       <div class="row-center">${btn('take', 'Skip the card', { cls: 'ghost', data: 'data-what="skipCard"' })}</div>` : '';
  return `<section class="screen reward-screen"><div class="panel rise">
    <p class="eyebrow">${r.kind === 'boss' ? 'The depth is yours' : r.kind === 'elite' ? 'A hard-won fight' : 'The fight is won'}</p><h2>Spoils</h2>
    <div class="loots">${rows.join('')}</div>${boss}${cards}
    <div class="row-end">${btn('leave-reward', r.kind === 'boss' ? 'Descend deeper' : 'Back to the map', { cls: 'primary', icon: r.kind === 'boss' ? 'stairs' : 'map' })}</div>
  </div></section>`;
}

// ---------- events ----------

const EVENT_ART = { bell: 'bell', moth: 'moth', lantern: 'lantern', candle: 'candle', pool: 'eye', saint: 'halo', choir: 'candle', book: 'book', void: 'moon', letter: 'book', bones: 'skull' };

export function eventHtml(run, meta) {
  const ev = eventOf(run);
  if (!ev) return '';
  const chosen = run.event.chosen;
  const note = run.note?.trinket ? `<p class="found">${glyph(TRINKETS[run.note.trinket].glyph, { size: 18 })} ${esc(TRINKETS[run.note.trinket].name)}: ${esc(TRINKETS[run.note.trinket].text)}</p>` : '';
  const found = run.found?.length && chosen !== null ? run.found.filter((m) => MEMORIES[m]).slice(-1).map((m) => `<p class="found mem">${glyph('book', { size: 16 })} A memory: <b>${esc(MEMORIES[m].title)}</b></p>`).join('') : '';
  return `<section class="screen event-screen"><div class="panel rise">
    <div class="event-art">${glyph(EVENT_ART[ev.art] || 'question', { size: 56 })}</div>
    <p class="eyebrow">${ACTS[run.act].name}</p><h2>${esc(ev.title)}</h2>
    <p class="prose">${esc(ev.text)}</p>
    ${chosen === null
      ? `<div class="choices">${ev.choices.map((ch, i) => { const ok = !ch.need || ch.need(run, meta); return `<button class="choice" data-act="choose" data-i="${i}" ${ok ? '' : 'disabled'}><b>${esc(ch.label)}</b>${ch.cost ? `<small>${esc(ch.cost)}</small>` : ''}</button>`; }).join('')}</div>`
      : `<p class="prose result">${esc(ev.choices[chosen].result)}</p>${note}${found}<div class="row-end">${btn('leave', 'Continue', { cls: 'primary', icon: 'map' })}</div>`}
  </div></section>`;
}

// ---------- the hearth ----------

export function hearthHtml(run) {
  const done = run.hearth.done;
  const noRest = run.trinkets.some((id) => TRINKETS[id]?.noRest);
  const heal = restHeal(run);
  const canTemper = run.deck.some(canUpgrade);
  return `<section class="screen hearth-screen"><div class="panel rise center">
    ${bigFlame()}
    <p class="eyebrow">A Hearth</p><h2>${done ? 'The fire burns low' : 'A warm place to stop'}</h2>
    ${done
      ? `<p class="prose">${done.rest !== undefined ? `You sleep a little, and wake ${done.rest} HP stronger.` : done.temper ? `You temper ${esc(CARDS[done.temper].name)} in the coals.` : 'You move on.'}</p><div class="row-center">${btn('leave', 'Continue', { cls: 'primary', icon: 'map' })}</div>`
      : `<div class="choices two">
          <button class="choice" data-act="rest" ${noRest || run.hp >= run.maxHp ? 'disabled' : ''}>${glyph('rest', { size: 26 })}<b>Rest</b><small>${noRest ? 'The Waxen Halo won’t let you.' : `Heal ${Math.min(heal, run.maxHp - run.hp)} HP.`}</small></button>
          <button class="choice" data-act="temper" ${canTemper ? '' : 'disabled'}>${glyph('flame', { size: 26 })}<b>Temper</b><small>Upgrade a card.</small></button>
        </div>${run.hp >= run.maxHp || noRest ? `<div class="row-center">${btn('leave-hearth', 'Move on', { cls: 'ghost' })}</div>` : ''}`}
  </div></section>`;
}

// ---------- the Peddler ----------

export function shopHtml(run) {
  const s = run.shop;
  const cards = s.cards.map((c, i) => c.sold ? '<div class="sold-slot">Sold</div>' : `<div class="pickable" data-act="buy" data-what="cards" data-i="${i}">${cardHtml({ uid: `s${i}`, id: c.id, up: c.up }, { price: c.price, cantAfford: run.wax < c.price })}</div>`).join('');
  const trinkets = s.trinkets.map((t, i) => `<button class="ware" data-act="buy" data-what="trinkets" data-i="${i}" ${t.sold || run.wax < t.price ? 'disabled' : ''} data-tip="${trinketTip(t.id)}">${glyph(TRINKETS[t.id].glyph, { size: 26 })}<span>${esc(TRINKETS[t.id].name)}</span><em>${t.sold ? 'Sold' : `${glyph('wax', { size: 13 })}${t.price}`}</em></button>`).join('');
  const tinctures = s.tinctures.map((t, i) => `<button class="ware" data-act="buy" data-what="tinctures" data-i="${i}" ${t.sold || run.wax < t.price ? 'disabled' : ''} data-tip="<b>${esc(TINCTURES[t.id].name)}</b><br>${esc(TINCTURES[t.id].text)}">${bottle(TINCTURES[t.id].color, 26)}<span>${esc(TINCTURES[t.id].name)}</span><em>${t.sold ? 'Sold' : `${glyph('wax', { size: 13 })}${t.price}`}</em></button>`).join('');
  return `<section class="screen shop-screen"><div class="panel wide rise">
    <p class="eyebrow">The Peddler</p><h2>“Light for sale, wickwright. Cheap at twice the price.”</h2>
    <h3>Cards</h3><div class="card-row shop-cards">${cards}</div>
    <div class="wares-grid">
      <div><h3>Trinkets</h3><div class="wares">${trinkets || '<p class="muted">Nothing left.</p>'}</div></div>
      <div><h3>Tinctures</h3><div class="wares">${tinctures}</div></div>
      <div><h3>Services</h3><div class="wares"><button class="ware" data-act="shop-remove" ${s.removed || run.wax < run.removeCost ? 'disabled' : ''}>${glyph('close', { size: 24 })}<span>Let a card go</span><em>${s.removed ? 'Done' : `${glyph('wax', { size: 13 })}${run.removeCost}`}</em></button></div></div>
    </div>
    <div class="row-end">${btn('leave', 'Leave', { cls: 'primary', icon: 'map' })}</div>
  </div></section>`;
}

// ---------- the cache, the stairs, the end ----------

export function cacheHtml(run) {
  const t = run.cache?.trinket;
  return `<section class="screen cache-screen"><div class="panel rise center">
    <div class="event-art">${glyph('chest', { size: 56 })}</div>
    <p class="eyebrow">A Cache</p><h2>Someone left this behind</h2>
    ${t ? `<p class="found big">${glyph(TRINKETS[t].glyph, { size: 26 })}<span><b>${esc(TRINKETS[t].name)}</b><br>${esc(TRINKETS[t].text)}</span></p>` : ''}
    <p class="found">${glyph('wax', { size: 18 })} ${run.cache?.wax || 0} wax</p>
    <div class="row-center">${btn('leave', 'Continue', { cls: 'primary', icon: 'map' })}</div>
  </div></section>`;
}

const ACT_LINES = {
  2: 'The water gives way to stone stairs, slick with old wax. Somewhere below, a choir is singing.',
  3: 'Below the cathedral, the stairs simply stop. Beyond is the Hollow, and a cold that has nothing to do with the dark.',
};

export function actHtml(run) {
  return `<section class="screen act-screen"><div class="act-card rise">
    <p class="eyebrow">${ACTS[run.act].short}</p><h1>${ACTS[run.act].name}</h1>
    <p class="prose">${ACT_LINES[run.act] || ''}</p><p class="muted">You catch your breath on the stairs (HP ${run.hp}/${run.maxHp}).</p>
    <div class="row-center">${btn('act-continue', 'Go on', { cls: 'primary', icon: 'stairs' })}</div>
  </div></section>`;
}

export function overHtml(run, meta) {
  const won = run.result === 'relit';
  const fresh = unread(meta);
  return `<section class="screen over-screen"><div class="panel rise center">
    ${won ? bigFlame() : `<div class="event-art dim">${glyph('moon', { size: 56 })}</div>`}
    <p class="eyebrow">${won ? 'The Wick burns again' : `${ACTS[run.act].name}, floor ${run.floor}`}</p>
    <h2>${won ? 'Relit' : 'Your light goes out'}</h2>
    <p class="prose">${won ? 'Every lamp in Lowmere flares white. The dark below is deeper than you thought, but tonight the city sees.' : `${run.killedBy && run.killedBy !== 'giving up' ? `${esc(run.killedBy)} snuffed your lantern.` : 'You turned back.'} The Undercroft will give you back. It always does.`}</p>
    <dl class="tally">
      <div><dt>Floors</dt><dd>${run.stats.floors}</dd></div><div><dt>Foes snuffed</dt><dd>${run.stats.slain}</dd></div>
      <div><dt>Cards played</dt><dd>${run.stats.played}</dd></div><div><dt>Score</dt><dd>${score(run)}</dd></div>
    </dl>
    ${run.found?.length ? `<p class="found mem">${glyph('book', { size: 16 })} Memories found: ${run.found.map((m) => `<b>${esc(MEMORIES[m]?.title || m)}</b>`).join(', ')}</p>` : ''}
    ${fresh.length ? `<p class="found mem">${glyph('sparkle', { size: 16 })} A new chapter of the story waits in the workshop.</p>` : ''}
    ${won && meta.gloomUnlocked ? `<p class="found">Gloom ${meta.gloomUnlocked} is open: ${esc(GLOOM[meta.gloomUnlocked - 1].text)}</p>` : ''}
    <div class="row-center">${btn('home', 'Back to the workshop', { cls: 'primary', icon: 'home' })}</div>
  </div></section>`;
}

// ---------- overlays ----------

export function overlayHtml(title, body, { closable = true, wide = false } = {}) {
  return `<div class="overlay" role="dialog" aria-modal="true" aria-label="${esc(title)}"><div class="sheet${wide ? ' wide' : ''} pop">
    <header><h2>${esc(title)}</h2>${closable ? `<button class="icon-btn" data-act="close" aria-label="Close">${glyph('close', { size: 18 })}</button>` : ''}</header>
    <div class="sheet-body">${body}</div></div></div>`;
}

const sortDeck = (cards) => cards.slice().sort((a, b) => {
  const ta = ['attack', 'skill', 'charm', 'status', 'curse'];
  return ta.indexOf(CARDS[a.id].type) - ta.indexOf(CARDS[b.id].type) || CARDS[a.id].name.localeCompare(CARDS[b.id].name) || (a.up === b.up ? 0 : a.up ? -1 : 1);
});

export function deckBody(cards, { act = null, run = null, preview = false, empty = 'No cards.' } = {}) {
  if (!cards.length) return `<p class="muted">${empty}</p>`;
  return `<div class="card-grid">${sortDeck(cards).map((c) => {
    const shown = preview ? { ...c, up: true } : c;
    return `<div class="${act ? 'pickable' : ''}" ${act ? `data-act="${act}" data-uid="${esc(c.uid)}"` : ''}>${cardHtml(shown, { run })}</div>`;
  }).join('')}</div>`;
}

/** The choice the run is waiting for (run.queue[0]) */
export function choiceOverlay(run) {
  const q = run.queue[0];
  if (q.kind === 'pick') {
    return overlayHtml('Choose a card', `<div class="card-row">${q.cards.map((c, i) => `<div class="pickable" data-act="pick" data-i="${i}">${cardHtml({ uid: `p${i}`, ...c })}</div>`).join('')}</div><div class="row-center">${btn('pick-skip', 'Take none', { cls: 'ghost' })}</div>`, { closable: false, wide: true });
  }
  if (q.kind === 'remove') {
    return overlayHtml(q.from === 'shop' ? `Let a card go (${q.paid} wax)` : 'Let a card go', `${q.from === 'shop' ? `<div class="row-end">${btn('pick-skip', 'Keep them all', { cls: 'ghost' })}</div>` : ''}${deckBody(run.deck, { act: 'choose-card' })}`, { closable: false, wide: true });
  }
  return overlayHtml('Temper a card', deckBody(run.deck.filter(canUpgrade), { act: 'choose-card', preview: true }), { closable: false, wide: true });
}

export function temperOverlay(run) {
  return overlayHtml('Temper a card', `<p class="muted">Shown as they will be once tempered.</p>${deckBody(run.deck.filter(canUpgrade), { act: 'temper-card', preview: true })}`, { wide: true });
}

export function menuOverlay(run) {
  return overlayHtml('Menu', `<div class="menu-col">
    ${btn('journal', 'Journal', { icon: 'book' })}${btn('howto', 'How to play', { icon: 'question' })}
    ${btn('to-title', 'Rest in the workshop (saved)', { icon: 'home' })}
    ${run ? btn('abandon', 'Give up this descent', { cls: 'danger', icon: 'skull' }) : ''}
  </div>`);
}

export function journalOverlay(meta, tab = 'story') {
  const tabs = [['story', 'Story'], ['memories', 'Memories'], ['record', 'Record']];
  let body = '';
  if (tab === 'story') {
    body = CHAPTERS.map((ch, i) => meta.chapters.includes(ch.id)
      ? `<details class="chapter" ${!meta.read.includes(ch.id) || i === meta.chapters.length - 1 ? 'open' : ''}><summary><span class="eyebrow">Chapter ${i + 1}</span> ${esc(ch.title)}${meta.read.includes(ch.id) ? '' : ' <i class="dot"></i>'}</summary>${ch.text.map((t) => `<p>${esc(t)}</p>`).join('')}</details>`
      : `<div class="chapter locked"><span class="eyebrow">Chapter ${i + 1}</span> ???</div>`).join('');
  } else if (tab === 'memories') {
    body = `<div class="memories">${Object.entries(MEMORIES).map(([id, m]) => meta.memories.includes(id)
      ? `<div class="memory"><h4>${esc(m.title)}</h4><p>${esc(m.text)}</p></div>`
      : '<div class="memory locked"><h4>???</h4><p>Not yet found.</p></div>').join('')}</div>`;
  } else {
    body = `<dl class="tally">
      <div><dt>Descents</dt><dd>${meta.runs}</dd></div><div><dt>Wick relit</dt><dd>${meta.wins}</dd></div>
      <div><dt>Deepest</dt><dd>${meta.best.act ? `${ACTS[meta.best.act].short} · ${meta.best.floor}` : '—'}</dd></div><div><dt>Best score</dt><dd>${meta.best.score || 0}</dd></div>
      <div><dt>Foes snuffed</dt><dd>${meta.slain}</dd></div><div><dt>Gloom open</dt><dd>${meta.gloomUnlocked}</dd></div>
    </dl>
    ${meta.history.length ? `<h3>Last descents</h3><ul class="history">${meta.history.map((h) => `<li><span class="${h.result}">${h.result === 'relit' ? 'Relit' : 'Fell'}</span> ${ACTS[h.act]?.short || ''} · floor ${h.floor}${h.gloom ? ` · Gloom ${h.gloom}` : ''}${h.by && h.result !== 'relit' ? ` · ${esc(h.by)}` : ''}<em>${h.score}</em></li>`).join('')}</ul>` : ''}`;
  }
  return overlayHtml('Journal', `<nav class="tabs">${tabs.map(([id, label]) => `<button class="tab${id === tab ? ' on' : ''}" data-act="journal-tab" data-tab="${id}">${label}</button>`).join('')}</nav>${body}`, { wide: true });
}

export function howtoOverlay() {
  return overlayHtml('How to play', `<div class="howto">
    <p><b>The descent.</b> Each act is a map read from the top down. Pick a path: fights, elites (hard, but they guard trinkets), unknown stops, Hearths to rest, the Peddler, and at the bottom, the boss. Beat three bosses to relight the Wick.</p>
    <p><b>Fights.</b> Each turn you get 3 Flame and draw 5 cards. Playing a card costs its Flame. Drag a card onto a foe, or tap it and then tap the foe (keys 1–9 and E work too). Cards with no target: drag them up, or tap them twice. End your turn and your foes act: the icon above each one shows what it will do.</p>
    <p><b>Ward</b> blocks damage until your next turn. <b>Embers</b> build up during a fight and some cards spend them. <b>Scorch</b> burns at the start of a turn and fades by one. <b>Brittle</b> takes more damage, <b>Dimmed</b> deals less.</p>
    <p><b>Between fights</b> you add cards, find trinkets and tinctures, and temper cards at Hearths. A small deck plays its best cards more often.</p>
    <p><b>Falling</b> isn’t the end: each descent tells a little more of the story, and everything is saved to your account, so you can carry on from any device.</p>
  </div>`);
}

export { creatureSvg };
