// Small pictures drawn in code: each card's illustration (from its motif, varied by its name),
// trinket and tincture glyphs, intent and status icons, and the interface's own icons.
import { hash, makeRng, next } from '../rng.js';

let n = 0;
const TYPE_TONES = {
  attack: ['#3a1410', '#ff8a3d', '#ffd27a'],
  skill: ['#0f2226', '#7fd3c8', '#e9fff8'],
  charm: ['#221636', '#c4a6ff', '#ffe6a8'],
  status: ['#18161a', '#8a8290', '#cfc8d6'],
  curse: ['#120a14', '#7a4a8a', '#d8b0ff'],
};

const fl = (x, y, s, fill) => `<path d="M${x} ${y - 18 * s} C${x + 7 * s} ${y - 10 * s} ${x + 7 * s} ${y - 3 * s} ${x} ${y} C${x - 7 * s} ${y - 3 * s} ${x - 7 * s} ${y - 10 * s} ${x} ${y - 18 * s}Z" fill="${fill}"/>`;

const MOTIFS = {
  spark: (r, c) => `${[...Array(12)].map((_, i) => { const a = i * 0.5236 + next(r) * 0.3; const l = 14 + next(r) * 18; return `<line x1="50" y1="38" x2="${50 + Math.cos(a) * l}" y2="${38 + Math.sin(a) * l}" stroke="${c[1]}" stroke-width="${1 + next(r) * 1.5}" stroke-linecap="round"/>`; }).join('')}<circle cx="50" cy="38" r="6" fill="${c[2]}"/>`,
  shield: (r, c) => `<path d="M50 12 L74 20 C74 44 66 58 50 66 C34 58 26 44 26 20Z" fill="${c[1]}" opacity=".85"/><path d="M50 18 L68 24 C68 42 62 52 50 58Z" fill="${c[2]}" opacity=".45"/><path d="M34 40 v10 M42 48 v12 M60 46 v9" stroke="${c[2]}" stroke-width="3" stroke-linecap="round" opacity=".7"/>`,
  match: (r, c) => `<line x1="30" y1="62" x2="58" y2="26" stroke="#c9a070" stroke-width="4" stroke-linecap="round"/><circle cx="59" cy="24" r="5" fill="#a0322a"/><g transform="rotate(38 60 22)">${fl(60, 22, 1.1, c[1])}${fl(60, 21, 0.55, c[2])}</g>`,
  flame: (r, c) => `${fl(50, 64, 2.6, c[1])}${fl(44 + next(r) * 4, 64, 1.6, c[2])}${fl(58, 64, 1.2, c[1])}`,
  lash: (r, c) => `<path d="M14 54 C34 10 56 70 86 18" stroke="${c[1]}" stroke-width="4" fill="none" stroke-linecap="round"/><path d="M18 62 C40 26 60 76 84 30" stroke="${c[2]}" stroke-width="2" fill="none" stroke-linecap="round" opacity=".7"/>`,
  spray: (r, c) => [...Array(26)].map(() => { const a = -0.9 + next(r) * 1.8; const d = 8 + next(r) * 40; return `<circle cx="${18 + Math.cos(a) * d * 1.4}" cy="${40 + Math.sin(a) * d * 0.6}" r="${1 + next(r) * 2.5}" fill="${next(r) < 0.5 ? c[1] : c[2]}"/>`; }).join(''),
  brand: (r, c) => `<circle cx="50" cy="38" r="22" fill="none" stroke="${c[1]}" stroke-width="3"/><path d="M40 28 L60 48 M60 28 L40 48 M50 22 V54" stroke="${c[2]}" stroke-width="3" stroke-linecap="round"/>`,
  smoke: (r, c) => [0, 1, 2].map((i) => `<path d="M${20 + i * 22} 66 C${10 + i * 22} 46 ${40 + i * 22} 40 ${26 + i * 22} 20" stroke="${c[1]}" stroke-width="${6 - i}" fill="none" stroke-linecap="round" opacity="${0.8 - i * 0.2}"/>`).join(''),
  lantern: (r, c) => `<path d="M50 8 v8" stroke="${c[1]}" stroke-width="2"/><path d="M38 16 h24 l-4 44 h-16Z" fill="${c[2]}" opacity=".25" stroke="${c[1]}" stroke-width="2.5"/>${fl(50, 52, 1.6, c[1])}`,
  scissors: (r, c) => `<circle cx="34" cy="54" r="8" fill="none" stroke="${c[1]}" stroke-width="3"/><circle cx="66" cy="54" r="8" fill="none" stroke="${c[1]}" stroke-width="3"/><path d="M40 48 L64 14 M60 48 L36 14" stroke="${c[2]}" stroke-width="3" stroke-linecap="round"/>`,
  bellows: (r, c) => `<path d="M20 30 L62 22 L62 56 L20 48Z" fill="${c[1]}" opacity=".8"/><path d="M62 34 h10 v10 h-10Z" fill="${c[2]}"/><path d="M76 34 h14 M78 40 h16 M76 46 h12" stroke="${c[2]}" stroke-width="2" stroke-linecap="round"/>`,
  drip: (r, c) => [...Array(4)].map((_, i) => { const x = 24 + i * 17; const y = 22 + next(r) * 24; return `<path d="M${x} ${y - 14} C${x + 7} ${y - 2} ${x + 7} ${y + 6} ${x} ${y + 6} C${x - 7} ${y + 6} ${x - 7} ${y - 2} ${x} ${y - 14}Z" fill="${i % 2 ? c[2] : c[1]}" opacity=".85"/>`; }).join(''),
  wave: (r, c) => [0, 1, 2, 3].map((i) => `<path d="M${30 + i * 10} 66 A ${20 + i * 10} ${20 + i * 10} 0 0 1 ${30 + i * 10} 10" stroke="${i % 2 ? c[2] : c[1]}" stroke-width="3" fill="none" opacity="${1 - i * 0.2}"/>`).join(''),
  ember: (r, c) => [...Array(14)].map(() => `<circle cx="${30 + next(r) * 40}" cy="${18 + next(r) * 40}" r="${1.5 + next(r) * 3.5}" fill="${next(r) < 0.5 ? c[1] : c[2]}"/>`).join(''),
  seal: (r, c) => `<circle cx="50" cy="38" r="24" fill="${c[1]}"/><path d="M26 40 c-4 8 0 14 -4 20 M74 36 c4 10 0 16 6 22" stroke="${c[1]}" stroke-width="4" fill="none"/><path d="M42 38 l6 -10 l6 10 l6 -10" stroke="${c[0]}" stroke-width="3" fill="none"/><circle cx="50" cy="38" r="17" fill="none" stroke="${c[2]}" stroke-width="1.5" opacity=".6"/>`,
  ash: (r, c) => [...Array(18)].map(() => { const x = 14 + next(r) * 72; const y = 8 + next(r) * 58; return `<rect x="${x}" y="${y}" width="${2 + next(r) * 3}" height="${2 + next(r) * 3}" transform="rotate(${next(r) * 90} ${x} ${y})" fill="${next(r) < 0.3 ? c[1] : '#9a9090'}" opacity=".8"/>`; }).join(''),
  moth: (r, c) => `<path d="M50 38 C40 14 18 14 16 28 C16 40 34 44 50 40Z M50 38 C60 14 82 14 84 28 C84 40 66 44 50 40Z M50 40 C40 48 30 60 36 64 C42 66 48 52 50 42Z M50 40 C60 48 70 60 64 64 C58 66 52 52 50 42Z" fill="${c[1]}" opacity=".85"/><circle cx="30" cy="28" r="3" fill="${c[2]}"/><circle cx="70" cy="28" r="3" fill="${c[2]}"/>`,
  candle: (r, c) => `<rect x="42" y="30" width="16" height="36" rx="2" fill="${c[2]}" opacity=".85"/><path d="M42 34 c4 6 2 10 4 14" stroke="#fff" stroke-width="2" opacity=".5" fill="none"/>${fl(50, 28, 1.2, c[1])}`,
  hearth: (r, c) => `<path d="M20 66 V30 C20 14 80 14 80 30 V66Z" fill="none" stroke="${c[1]}" stroke-width="3"/>${fl(42, 64, 1.3, c[1])}${fl(56, 64, 1.7, c[2])}`,
  inferno: (r, c) => [...Array(7)].map((_, i) => fl(14 + i * 12 + next(r) * 4, 68, 1.3 + next(r) * 1.4, i % 2 ? c[2] : c[1])).join(''),
  heart: (r, c) => `<path d="M50 64 C20 44 18 22 34 18 C42 16 48 22 50 28 C52 22 58 16 66 18 C82 22 80 44 50 64Z" fill="${c[1]}"/>${fl(50, 40, 1, c[2])}`,
  sun: (r, c) => `${[...Array(16)].map((_, i) => `<line x1="50" y1="38" x2="${50 + Math.cos(i * 0.3927) * 32}" y2="${38 + Math.sin(i * 0.3927) * 32}" stroke="${c[1]}" stroke-width="${i % 2 ? 1.5 : 3}"/>`).join('')}<circle cx="50" cy="38" r="14" fill="${c[2]}"/>`,
  void: (r, c) => `<circle cx="50" cy="38" r="24" fill="#000"/><circle cx="50" cy="38" r="25" fill="none" stroke="${c[1]}" stroke-width="2"/><ellipse cx="50" cy="38" rx="9" ry="5" fill="${c[2]}" opacity=".6"/>`,
};

/** A card's picture: 100×76, its type's colours, its motif */
export function cardArt(id, motif, type) {
  const c = TYPE_TONES[type] || TYPE_TONES.skill;
  const r = makeRng(hash(id));
  const p = `a${++n}`;
  const cx = 30 + next(r) * 40;
  return `<svg viewBox="0 0 100 76" preserveAspectRatio="xMidYMid slice" aria-hidden="true"><defs>
    <radialGradient id="${p}" cx="${cx / 100}" cy=".45" r=".8"><stop offset="0" stop-color="${c[1]}" stop-opacity=".45"/><stop offset=".55" stop-color="${c[0]}"/><stop offset="1" stop-color="#050307"/></radialGradient></defs>
    <rect width="100" height="76" fill="url(#${p})"/>
    ${[...Array(10)].map(() => `<circle cx="${next(r) * 100}" cy="${next(r) * 76}" r="${0.4 + next(r)}" fill="${c[2]}" opacity="${0.2 + next(r) * 0.4}"/>`).join('')}
    <g>${(MOTIFS[motif] || MOTIFS.spark)(r, c)}</g></svg>`;
}

// ---------- glyphs (24×24, stroked) ----------

const G = {
  box: '<rect x="4" y="8" width="16" height="11" rx="2"/><path d="M4 12h16M10 8V5h4v3"/><path d="M12 15v-1"/>',
  snuffer: '<path d="M4 20 L13 11"/><path d="M12 6 C12 6 18 6 18 12 L13 11Z"/>',
  drop: '<path d="M12 3 C16 9 18 12 18 15 a6 6 0 0 1-12 0 C6 12 8 9 12 3Z"/>',
  moth: '<path d="M12 12 C9 5 3 5 3 9 C3 12 8 13 12 12Z M12 12 C15 5 21 5 21 9 C21 12 16 13 12 12Z M12 12 C9 15 7 19 9 20 C11 20 12 15 12 13Z M12 12 C15 15 17 19 15 20 C13 20 12 15 12 13Z"/>',
  coin: '<circle cx="12" cy="12" r="8"/><path d="M12 7 C14 10 15 11 15 13 a3 3 0 0 1-6 0 C9 11 10 10 12 7Z"/>',
  wick: '<path d="M12 21 V10"/><path d="M12 10 C12 7 15 6 14 3"/><rect x="8" y="14" width="8" height="7" rx="1"/>',
  ring: '<circle cx="12" cy="14" r="6"/><path d="M10 6 l2-3 l2 3Z"/>',
  locket: '<path d="M8 3 C8 6 16 6 16 3"/><path d="M12 8 C16 8 18 11 18 14 a6 6 0 0 1-12 0 C6 11 8 8 12 8Z"/><path d="M12 11 v4"/>',
  lens: '<circle cx="10" cy="10" r="6"/><path d="M14.5 14.5 L20 20"/><path d="M8 8 a3 3 0 0 1 3-1"/>',
  bellows: '<path d="M3 8 L15 5 L15 17 L3 14Z"/><path d="M15 10 h3 v2 h-3 M20 9 h2 M20 13 h2"/>',
  bell: '<path d="M6 17 C6 10 8 5 12 5 C16 5 18 10 18 17Z"/><path d="M4 17 h16"/><circle cx="12" cy="19.5" r="1.5"/>',
  flask: '<path d="M10 3 h4 M10 3 v5 L5 18 a2 2 0 0 0 2 3 h10 a2 2 0 0 0 2-3 L14 8 V3"/><path d="M7 15 h10"/>',
  thimble: '<path d="M7 20 L8 8 C8 4 16 4 16 8 L17 20Z"/><path d="M9 11 h6 M9 14 h6 M9 17 h6"/>',
  spool: '<path d="M6 4 h12 M6 20 h12"/><path d="M8 4 v16 M16 4 v16"/><path d="M8 8 L16 12 L8 16"/>',
  crown: '<path d="M3 18 L5 8 L9 12 L12 5 L15 12 L19 8 L21 18Z"/><path d="M3 21 h18"/>',
  hourglass: '<path d="M6 3 h12 M6 21 h12"/><path d="M7 3 C7 10 17 10 17 12 C17 14 7 14 7 21 M17 3 C17 10 7 10 7 12"/>',
  heart: '<path d="M12 20 C4 14 3 9 6 6 C8.5 4 11 5.5 12 8 C13 5.5 15.5 4 18 6 C21 9 20 14 12 20Z"/>',
  eye: '<path d="M2 12 C5 6 19 6 22 12 C19 18 5 18 2 12Z"/><circle cx="12" cy="12" r="3"/>',
  halo: '<ellipse cx="12" cy="6" rx="7" ry="2.5"/><path d="M8 21 C8 15 9 12 12 12 C15 12 16 15 16 21"/><circle cx="12" cy="11" r="1.5"/>',
  lantern: '<path d="M12 2 v3"/><path d="M8 5 h8 l-1 13 H9Z"/><path d="M8 18 h8 v3 H8Z"/><path d="M12 9 C13.5 11 13.5 13 12 14 C10.5 13 10.5 11 12 9Z"/>',
  // statuses
  flame: '<path d="M12 3 C16 8 18 11 18 14 a6 6 0 0 1-12 0 C6 11 9 9 9 6 C11 8 12 7 12 3Z"/>',
  fist: '<path d="M6 13 V8 a2 2 0 0 1 4 0 V7 a2 2 0 0 1 4 0 v1 a2 2 0 0 1 4 0 v5 C18 18 15 21 12 21 C9 21 6 18 6 13Z"/>',
  crack: '<path d="M12 3 L10 9 L14 12 L9 21"/><path d="M14 12 L18 14"/>',
  veil: '<path d="M4 20 C4 10 8 4 12 4 C16 4 20 10 20 20"/><path d="M8 20 C8 13 10 9 12 9 C14 9 16 13 16 20"/>',
  spike: '<path d="M3 20 L7 8 L11 20 L15 6 L19 20"/>',
  seal: '<circle cx="12" cy="12" r="7"/><path d="M9 12 l2 2 l4-4"/>',
  candle: '<rect x="9" y="10" width="6" height="11" rx="1"/><path d="M12 3 C14 5.5 14 7.5 12 8.5 C10 7.5 10 5.5 12 3Z"/>',
  hearth: '<path d="M4 21 V10 C4 4 20 4 20 10 V21"/><path d="M12 12 C14 14.5 14 17 12 18 C10 17 10 14.5 12 12Z"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2"/>',
  moon: '<path d="M14 3 a9 9 0 1 0 7 13 A7 7 0 0 1 14 3Z"/>',
  up: '<path d="M12 20 V5 M6 11 L12 5 L18 11"/>',
  // interface
  wax: '<path d="M12 3 C16 8 18 11 18 14 a6 6 0 0 1-12 0 C6 11 8 8 12 3Z"/><path d="M9.5 14.5 a2.5 2.5 0 0 0 2.5 2.5"/>',
  hp: '<path d="M12 20 C4 14 3 9 6 6 C8.5 4 11 5.5 12 8 C13 5.5 15.5 4 18 6 C21 9 20 14 12 20Z"/>',
  deck: '<rect x="6" y="4" width="12" height="16" rx="2"/><path d="M3 7 v12 a2 2 0 0 0 2 2 h9"/>',
  draw: '<rect x="5" y="4" width="11" height="15" rx="2"/><path d="M19 8 v12 a1 1 0 0 1-1 1 h-9"/>',
  discard: '<rect x="8" y="4" width="11" height="15" rx="2"/><path d="M5 8 v12 a1 1 0 0 0 1 1 h9"/>',
  burnt: '<path d="M12 3 C16 8 18 11 18 14 a6 6 0 0 1-12 0 C6 11 9 9 9 6 C11 8 12 7 12 3Z"/><path d="M9 17 L15 11"/>',
  menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
  map: '<path d="M9 4 L3 6 V20 L9 18 L15 20 L21 18 V4 L15 6Z"/><path d="M9 4 V18 M15 6 V20"/>',
  book: '<path d="M4 5 a2 2 0 0 1 2-2 h12 v16 H6 a2 2 0 0 0-2 2Z"/><path d="M4 19 a2 2 0 0 1 2-2 h12 v4 H6"/>',
  close: '<path d="M6 6 L18 18 M18 6 L6 18"/>',
  sword: '<path d="M14.5 17.5 L3 6 V3 H6 L17.5 14.5"/><path d="M13 19 L19 13 M16 16 L20 20"/>',
  shield: '<path d="M12 3 L19 6 C19 13 16 18 12 21 C8 18 5 13 5 6Z"/>',
  sparkle: '<path d="M12 3 L13.5 10.5 L21 12 L13.5 13.5 L12 21 L10.5 13.5 L3 12 L10.5 10.5Z"/>',
  skull: '<path d="M12 3 C7 3 4 6.5 4 11 C4 14 6 15.5 7 16 V20 H17 V16 C18 15.5 20 14 20 11 C20 6.5 17 3 12 3Z"/><circle cx="9" cy="11" r="1.8"/><circle cx="15" cy="11" r="1.8"/>',
  summon: '<circle cx="12" cy="12" r="8"/><path d="M12 8 v8 M8 12 h8"/>',
  question: '<path d="M9 9 a3 3 0 1 1 4 2.8 c-.8.4-1 1-1 1.7 V15"/><circle cx="12" cy="18.5" r=".8"/>',
  potion: '<path d="M10 3 h4 M10 3 v4 C6 8 5 11 5 14 a7 7 0 0 0 14 0 C19 11 18 8 14 7 V3"/>',
  rest: '<path d="M3 20 h18"/><path d="M6 20 L12 9 L18 20"/><path d="M12 9 C14 11 14 13 12 14 C10 13 10 11 12 9Z"/>',
  shop: '<path d="M4 9 L6 4 H18 L20 9"/><path d="M4 9 V20 H20 V9"/><path d="M4 9 C4 11 8 11 8 9 C8 11 12 11 12 9 C12 11 16 11 16 9 C16 11 20 11 20 9"/>',
  chest: '<rect x="3" y="9" width="18" height="11" rx="1"/><path d="M3 9 C3 5 21 5 21 9"/><rect x="10" y="11" width="4" height="4"/>',
  home: '<rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/>',
  stairs: '<path d="M3 20 h5 v-5 h5 v-5 h5 V5 h3"/>',
};

export function glyph(name, { size = 18, cls = '' } = {}) {
  return `<svg class="g ${cls}" viewBox="0 0 24 24" width="${size}" height="${size}" aria-hidden="true">${G[name] || G.sparkle}</svg>`;
}

/** A tincture's bottle, in its colour */
export function bottle(color, size = 26) {
  const p = `b${++n}`;
  return `<svg viewBox="0 0 24 24" width="${size}" height="${size}" aria-hidden="true"><defs><radialGradient id="${p}" cx=".4" cy=".6"><stop offset="0" stop-color="#fff" stop-opacity=".8"/><stop offset=".35" stop-color="${color}"/><stop offset="1" stop-color="${color}" stop-opacity=".55"/></radialGradient></defs>
    <path d="M10 2.5 h4 v4.5 c3 1 5 3.6 5 7 a7 7 0 0 1-14 0 c0-3.4 2-6 5-7Z" fill="url(#${p})" stroke="#2a2024" stroke-width="1.2"/><rect x="9.5" y="1.5" width="5" height="2.5" rx=".8" fill="#8a6a4a"/></svg>`;
}
