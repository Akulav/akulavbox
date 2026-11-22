// The bar along the top during a descent: health, wax, where Maren is, her trinkets and tinctures,
// and the deck. Buttons carry data-act for main.js.
import { TRINKETS, TINCTURES } from '../data/trinkets.js';
import { ACTS } from '../data/enemies.js';
import { glyph, bottle } from '../gfx/art.js';
import { hpOf } from '../engine/run.js';
import { esc } from './dom.js';

export function trinketTip(id) {
  const t = TRINKETS[id];
  return `<b>${esc(t.name)}</b><br>${esc(t.text)}`;
}

export function hudHtml(run) {
  const hp = hpOf(run);
  const low = hp / run.maxHp < 0.3;
  const act = ACTS[run.act];
  const inFight = run.screen === 'combat' && run.combat && !run.combat.over;
  return `<header class="hud">
    <div class="hud-l">
      <span class="stat hp${low ? ' low' : ''}" data-tip="Health" data-hud="hp">${glyph('hp', { size: 16 })}<b>${hp}</b><small>/${run.maxHp}</small></span>
      <span class="stat wax" data-tip="Wax: spent at the Peddler" data-hud="wax">${glyph('wax', { size: 16 })}<b>${run.wax}</b></span>
      <span class="stat where" data-tip="${esc(act.name)}">${act.short}${run.floor ? ` · ${run.floor}` : ''}${run.gloom ? ` · <span class="gloom">Gloom ${run.gloom}</span>` : ''}</span>
    </div>
    <div class="hud-trinkets" aria-label="Trinkets">${run.trinkets.map((id) => `<span class="trinket" data-trinket="${id}" data-tip="${trinketTip(id)}" tabindex="0">${glyph(TRINKETS[id].glyph, { size: 18 })}</span>`).join('')}</div>
    <div class="hud-r">
      <div class="tinctures" aria-label="Tinctures">${run.tinctures.map((id, i) => (id
        ? `<button class="tincture" data-act="tincture" data-slot="${i}" data-tip="<b>${esc(TINCTURES[id].name)}</b><br>${esc(TINCTURES[id].text)}${!inFight && !TINCTURES[id].anywhere ? '<br><i>Drink it in a fight.</i>' : ''}">${bottle(TINCTURES[id].color, 22)}</button>`
        : '<span class="tincture empty" data-tip="An empty slot for a tincture"></span>')).join('')}</div>
      <button class="hud-btn" data-act="deck" data-tip="Your deck" aria-label="Your deck">${glyph('deck', { size: 18 })}<b>${run.deck.length}</b></button>
      <button class="hud-btn" data-act="menu" data-tip="Menu" aria-label="Menu">${glyph('menu', { size: 18 })}</button>
    </div>
  </header>`;
}
