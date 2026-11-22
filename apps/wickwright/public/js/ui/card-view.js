// A card as the player sees it: frame in its type's colours, cost, picture, name, and its text with
// the numbers as they would land right now (green when helped, red when hindered) and keyword tips.
import { CARDS, cardStats } from '../data/cards.js';
import { KEYWORDS } from '../data/statuses.js';
import { calcDamage } from '../engine/combat.js';
import { cardArt, glyph } from '../gfx/art.js';
import { esc } from './dom.js';

const TYPE_NAME = { attack: 'Attack', skill: 'Skill', charm: 'Charm', status: 'Status', curse: 'Curse' };
const KW = new RegExp(`\\b(${Object.keys(KEYWORDS).join('|')})\\b`, 'g');

/** f: the helpers a card's text uses (live numbers in a fight, plain ones elsewhere) */
function helpers(run, target) {
  const c = run?.combat && !run.combat.over ? run.combat : null;
  const p = c?.player;
  const mark = (base, val) => (val > base ? `<b class="up">${val}</b>` : val < base ? `<b class="down">${val}</b>` : `<b>${val}</b>`);
  return {
    live: !!c,
    block: p?.block || 0,
    embers: c?.embers || 0,
    burnt: c?.burnt.length || 0,
    d: (base) => (c ? mark(base, calcDamage(p.st, target?.st || {}, base)) : `<b>${base}</b>`),
    w: (base) => (c ? mark(base, base + (p.st.tallow || 0)) : `<b>${base}</b>`),
  };
}

export function cardText(card, run = null, target = null) {
  const { def, v } = cardStats(card);
  const html = def.text(v, helpers(run, target));
  // keywords outside tags get a tip
  return html.split(/(<[^>]+>)/).map((part) => (part.startsWith('<') ? part : part.replace(KW, (k) => `<span class="kw" data-tip="<b>${k}</b><br>${esc(KEYWORDS[k])}">${k}</span>`))).join('');
}

/** A card's element (as HTML); opts: { run, target, cls, price, extra } */
export function cardHtml(card, opts = {}) {
  const { def, cost } = cardStats(card);
  const flame = opts.run?.combat?.flame;
  const tooCostly = opts.run?.combat && cost !== null && cost > flame;
  const costChanged = card.up && def.uc !== undefined;
  return `<div class="card t-${def.type} r-${def.rarity}${card.up ? ' up' : ''}${tooCostly ? ' costly' : ''} ${opts.cls || ''}" data-uid="${esc(card.uid || '')}" data-id="${card.id}" tabindex="${opts.focusable === false ? -1 : 0}" aria-label="${esc(`${def.name}${card.up ? ' (tempered)' : ''}, ${TYPE_NAME[def.type]}, cost ${cost ?? 'none'}`)}">
    <div class="c-frame">
      <div class="c-art">${cardArt(card.id, def.art, def.type)}</div>
      ${cost !== null ? `<div class="c-cost${costChanged ? ' changed' : ''}"><span>${cost}</span></div>` : ''}
      <div class="c-name">${esc(def.name)}${card.up ? '<i>+</i>' : ''}</div>
      <div class="c-type">${TYPE_NAME[def.type]}${def.rarity !== 'starter' && def.rarity !== 'special' ? ` · ${def.rarity}` : ''}</div>
      <div class="c-text"><span>${cardText(card, opts.run, opts.target)}</span></div>
    </div>
    ${opts.price !== undefined ? `<div class="price${opts.cantAfford ? ' no' : ''}">${glyph('wax', { size: 14 })}${opts.price}</div>` : ''}
    ${opts.extra || ''}
  </div>`;
}

export { CARDS };
