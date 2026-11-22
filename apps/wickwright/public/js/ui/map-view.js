// The map of an act: a descent from the top of the page to the boss at the bottom. Stops are little
// lanterns joined by rope; the ones Maren can go to next glow, the path she took stays lit.
import { NODE_TYPES, ROWS, LANES, reachable } from '../engine/map.js';
import { ACTS, ENCOUNTERS, ENEMIES } from '../data/enemies.js';
import { glyph } from '../gfx/art.js';
import { creatureSvg } from '../gfx/creatures.js';
import { esc } from './dom.js';

const ICON = { fight: 'sword', elite: 'skull', event: 'question', hearth: 'rest', shop: 'shop', cache: 'chest', boss: 'skull' };
const ROW_H = 78;
const TOP = 70;

function layout(map, width) {
  const lane = (width - 60) / (LANES - 1);
  const pos = {};
  for (const n of Object.values(map.nodes)) {
    pos[n.id] = n.type === 'boss'
      ? { x: width / 2, y: TOP + ROWS * ROW_H + 40 }
      : { x: 30 + n.lane * lane + n.dx * (lane / 90), y: TOP + n.row * ROW_H + n.dy };
  }
  return pos;
}

export function mapHtml(run) {
  const map = run.map;
  const width = Math.min(640, Math.max(320, window.innerWidth - 24));
  const height = TOP + ROWS * ROW_H + 150;
  const pos = layout(map, width);
  const open = new Set(reachable(map, run.pos));
  const visited = new Set(run.visited || []);
  const boss = ENCOUNTERS[run.act].boss[0][0];
  // ropes first, under the stops
  let ropes = '';
  for (const n of Object.values(map.nodes)) {
    for (const id of n.next) {
      const a = pos[n.id], b = pos[id];
      const lit = visited.has(n.id) && visited.has(id);
      const next = n.id === run.pos && open.has(id);
      const my = (a.y + b.y) / 2;
      ropes += `<path d="M${a.x} ${a.y} C${a.x} ${my} ${b.x} ${my} ${b.x} ${b.y}" class="rope${lit ? ' lit' : ''}${next ? ' next' : ''}"/>`;
    }
  }
  let stops = '';
  for (const n of Object.values(map.nodes)) {
    const { x, y } = pos[n.id];
    const isOpen = open.has(n.id);
    const cls = `stop s-${n.type}${isOpen ? ' open' : ''}${visited.has(n.id) ? ' seen' : ''}${n.id === run.pos ? ' here' : ''}`;
    const label = `${NODE_TYPES[n.type].name}${isOpen ? ' (go here)' : ''}`;
    if (n.type === 'boss') {
      stops += `<g class="${cls}" transform="translate(${x} ${y})" ${isOpen ? `data-act="go" data-id="${n.id}" tabindex="0" role="button"` : ''} aria-label="${esc(ENEMIES[boss].name)}">
        <circle r="54" class="halo"/><circle r="44" class="ring"/>
        <foreignObject x="-46" y="-50" width="92" height="92"><div class="boss-art">${creatureSvg(ENEMIES[boss].art)}</div></foreignObject>
        <text y="64" class="boss-name">${esc(ENEMIES[boss].name)}</text></g>`;
      continue;
    }
    stops += `<g class="${cls}" transform="translate(${x} ${y})" ${isOpen ? `data-act="go" data-id="${n.id}" tabindex="0" role="button"` : ''} aria-label="${esc(label)}" data-tip="<b>${NODE_TYPES[n.type].name}</b><br>${esc(NODE_TYPES[n.type].hint)}">
      <circle r="26" class="halo"/><circle r="17" class="disc"/><g transform="translate(-10 -10)">${glyph(ICON[n.type], { size: 20 })}</g></g>`;
  }
  const marker = run.pos ? (() => { const { x, y } = pos[run.pos]; return `<g class="marker" transform="translate(${x + 20} ${y - 22})"><path d="M0 0 v8" /><rect x="-5" y="8" width="10" height="12" rx="2"/><circle cx="0" cy="13" r="3" class="mflame"/></g>`; })() : '';
  return `<section class="screen map-screen">
    <div class="map-head"><p class="eyebrow">${ACTS[run.act].short}</p><h2>${ACTS[run.act].name}</h2>
      <p class="sub">${run.pos ? 'Choose the next stop below you.' : 'Choose where to begin the descent.'}</p></div>
    <div class="map-scroll" id="map-scroll"><svg class="map" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">${ropes}${stops}${marker}</svg></div>
    <div class="legend">${['fight', 'elite', 'event', 'hearth', 'shop', 'cache'].map((t) => `<span class="lg s-${t}">${glyph(ICON[t], { size: 14 })}${NODE_TYPES[t].name}</span>`).join('')}</div>
  </section>`;
}

/** Scroll so the stops Maren can reach are in view */
export function focusMap(run) {
  const box = document.getElementById('map-scroll');
  if (!box) return;
  const row = run.pos ? run.map.nodes[run.pos].row : -1;
  box.scrollTop = Math.max(0, TOP + row * ROW_H - box.clientHeight * 0.3);
}
