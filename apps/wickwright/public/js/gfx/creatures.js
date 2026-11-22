// Maren and everything she meets, drawn as SVG in code: dark silhouettes, rim-lit from her lantern
// (the light comes from the left, where she stands), with glowing eyes and living flames. Parts move
// with CSS classes (bob, flap, sway, flicker: style.css), which stop when motion is off.
let n = 0;

function rim(p, id, light, base, dir = 'l') {
  const [x1, x2] = dir === 'l' ? [0, 1] : [1, 0];
  return `<linearGradient id="${p}${id}" x1="${x1}" y1="0" x2="${x2}" y2="0.3"><stop offset="0" stop-color="${light}"/><stop offset="0.32" stop-color="${base}"/><stop offset="1" stop-color="${base}"/></linearGradient>`;
}
const glowDef = (p, id, color) => `<radialGradient id="${p}${id}"><stop offset="0" stop-color="${color}" stop-opacity=".95"/><stop offset=".35" stop-color="${color}" stop-opacity=".35"/><stop offset="1" stop-color="${color}" stop-opacity="0"/></radialGradient>`;
const flameDef = (p, a = '#fff6d0', b = '#ffb347', c = '#ff5a2a') => `<radialGradient id="${p}fl" cx=".5" cy=".75" r=".7"><stop offset="0" stop-color="${a}"/><stop offset=".45" stop-color="${b}"/><stop offset="1" stop-color="${c}" stop-opacity=".85"/></radialGradient>`;

/** A flame standing on (x, y) */
function flame(p, x, y, s = 1, cls = 'flicker') {
  const w = 7 * s, h = 18 * s;
  return `<g class="${cls}" style="transform-origin:${x}px ${y}px">
    <circle cx="${x}" cy="${y - h * 0.45}" r="${h * 0.9}" fill="url(#${p}gl)" opacity=".55"/>
    <path d="M${x} ${y - h} C${x + w * 0.9} ${y - h * 0.55} ${x + w} ${y - h * 0.15} ${x} ${y} C${x - w} ${y - h * 0.15} ${x - w * 0.9} ${y - h * 0.55} ${x} ${y - h}Z" fill="url(#${p}fl)"/>
    <path d="M${x} ${y - h * 0.55} C${x + w * 0.35} ${y - h * 0.3} ${x + w * 0.35} ${y - h * 0.1} ${x} ${y - h * 0.02} C${x - w * 0.35} ${y - h * 0.1} ${x - w * 0.35} ${y - h * 0.3} ${x} ${y - h * 0.55}Z" fill="#fffbe8" opacity=".9"/></g>`;
}
const eye = (x, y, r, color) => `<circle cx="${x}" cy="${y}" r="${r * 2.6}" fill="${color}" opacity=".18"/><circle cx="${x}" cy="${y}" r="${r}" fill="${color}"/><circle cx="${x - r * 0.3}" cy="${y - r * 0.3}" r="${r * 0.35}" fill="#fff" opacity=".85"/>`;
const shadow = (cx = 100, cy = 192, rx = 52) => `<ellipse cx="${cx}" cy="${cy}" rx="${rx}" ry="${rx * 0.14}" fill="#000" opacity=".45"/>`;

function wrap(defs, body, label) {
  return `<svg viewBox="0 0 200 200" role="img" aria-label="${label}" overflow="visible"><defs>${defs}</defs>${body}</svg>`;
}

const ART = {
  hero(p) {
    return wrap(rim(p, 'c', '#7a4a3a', '#16111a', 'r') + glowDef(p, 'gl', '#ffc477') + flameDef(p) + glowDef(p, 'halo', '#ffb45c'),
      `${shadow(92, 194, 46)}
      <circle cx="150" cy="118" r="80" fill="url(#${p}halo)" opacity=".35" class="flicker-soft"/>
      <g class="bob">
        <path d="M92 40 C70 42 62 64 64 86 C56 120 46 160 40 192 L140 192 C134 160 124 122 118 88 C122 62 112 42 92 40Z" fill="url(#${p}c)"/>
        <path d="M92 46 C78 48 72 62 74 78 C78 92 106 92 110 78 C112 62 104 48 92 46Z" fill="#07050a"/>
        ${eye(86, 70, 1.8, '#ffd9a0')}${eye(98, 70, 1.8, '#ffd9a0')}
        <path d="M110 96 C124 100 136 104 146 100" stroke="#1d1520" stroke-width="9" stroke-linecap="round" fill="none"/>
        <path d="M60 190 C70 170 74 150 72 130" stroke="#2a1d26" stroke-width="2" fill="none" opacity=".7"/>
        <g class="sway" style="transform-origin:148px 98px">
          <line x1="148" y1="98" x2="150" y2="108" stroke="#5c4636" stroke-width="2"/>
          <path d="M138 110 h24 l-3 30 h-18Z" fill="#ffcf8a" opacity=".22" stroke="#7a5c40" stroke-width="2.5"/>
          <path d="M136 108 h28 l-4 -6 h-20Z" fill="#7a5c40"/><path d="M140 140 h20 v4 h-20Z" fill="#7a5c40"/>
          ${flame(p, 150, 136, 0.95)}
        </g>
      </g>`, 'Maren');
  },
  moth(p, o = {}) {
    const c1 = o.wing || '#3a2c26', c2 = o.spot || '#ffb35c', glow = o.glow || '#ffcf7a';
    const wing = (sx, cls) => `<g class="${cls}" style="transform-origin:100px 100px"><g transform="translate(100 100) scale(${sx} 1) translate(-100 -100)">
      <path d="M100 96 C80 50 40 40 26 62 C16 80 40 104 100 104Z" fill="url(#${p}w)" stroke="#120c0c" stroke-width="1.5"/>
      <path d="M100 104 C70 110 46 130 54 148 C62 160 86 140 100 110Z" fill="url(#${p}w)" stroke="#120c0c" stroke-width="1.5"/>
      ${eye(52, 70, 5, c2)}<circle cx="70" cy="132" r="4" fill="${c2}" opacity=".6"/></g></g>`;
    return wrap(`<linearGradient id="${p}w" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${o.edge || '#8a6a4c'}"/><stop offset=".5" stop-color="${c1}"/><stop offset="1" stop-color="#140e0e"/></linearGradient>` + glowDef(p, 'gl', glow) + flameDef(p),
      `${shadow(100, 190, 30)}<g class="hover">${wing(1, 'flap')}${wing(-1, 'flap')}
      <ellipse cx="100" cy="104" rx="7" ry="26" fill="#1a1210"/>
      <circle cx="100" cy="132" r="9" fill="url(#${p}gl)" class="flicker-soft"/>
      <path d="M97 80 C90 66 84 60 78 58 M103 80 C110 66 116 60 122 58" stroke="#2a1e1a" stroke-width="1.6" fill="none"/>
      ${eye(95, 84, 1.8, glow)}${eye(105, 84, 1.8, glow)}</g>`, 'moth');
  },
  ghoul(p) {
    return wrap(rim(p, 'b', '#e9d9b8', '#8a7a62') + glowDef(p, 'gl', '#ffc477') + flameDef(p),
      `${shadow(100, 192, 64)}<g class="bob-slow">
      <path d="M36 190 C30 150 40 112 64 92 C70 70 84 58 100 58 C118 58 132 70 136 92 C160 112 170 150 164 190Z" fill="url(#${p}b)"/>
      <path d="M50 190 c2 -10 6 -10 8 0 M80 190 c1 -16 5 -16 7 0 M120 190 c2 -12 6 -12 8 0 M146 190 c1 -8 4 -8 5 0" fill="#c9b894"/>
      <path d="M60 120 c-2 14 4 24 0 34 M140 116 c3 12 -2 22 2 32" stroke="#f5ead2" stroke-width="3" fill="none" opacity=".35"/>
      <ellipse cx="86" cy="92" rx="8" ry="10" fill="#201510"/><ellipse cx="114" cy="92" rx="8" ry="10" fill="#201510"/>
      ${eye(86, 94, 2.5, '#ff9a4a')}${eye(114, 94, 2.5, '#ff9a4a')}
      <path d="M84 120 q16 10 32 0" stroke="#3a2a1c" stroke-width="4" fill="none" stroke-linecap="round"/>
      <rect x="78" y="48" width="7" height="16" rx="2" fill="#efe2c6"/><rect x="97" y="40" width="7" height="20" rx="2" fill="#efe2c6"/><rect x="116" y="50" width="7" height="13" rx="2" fill="#efe2c6"/>
      ${flame(p, 81.5, 48, 0.6)}${flame(p, 100.5, 40, 0.7)}${flame(p, 119.5, 50, 0.55)}</g>`, 'tallow ghoul');
  },
  eel(p) {
    return wrap(`<linearGradient id="${p}b" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#4b7a72"/><stop offset=".4" stop-color="#173430"/><stop offset="1" stop-color="#0a1715"/></linearGradient>` + glowDef(p, 'gl', '#9ff5e0') + flameDef(p),
      `<g class="sway-slow" style="transform-origin:100px 190px">
      <path d="M150 196 C170 160 120 150 120 120 C120 92 160 90 150 62 C142 40 110 38 92 50" stroke="url(#${p}b)" stroke-width="26" fill="none" stroke-linecap="round"/>
      <path d="M150 196 C170 160 120 150 120 120 C120 92 160 90 150 62" stroke="#9ff5e0" stroke-width="2" fill="none" opacity=".25" stroke-dasharray="3 9"/>
      <path d="M90 40 C70 36 56 46 54 58 C66 62 80 64 96 60Z" fill="#173430"/>
      <path d="M58 58 l4 6 l4 -6 l4 6 l4 -6 l4 6 l4 -6" stroke="#e8f5ee" stroke-width="1.6" fill="none"/>
      ${eye(80, 46, 3, '#c9ff7a')}
      <path d="M82 38 C76 22 64 18 56 20" stroke="#2a4a44" stroke-width="2" fill="none"/>
      <circle cx="56" cy="20" r="10" fill="url(#${p}gl)" class="flicker-soft"/><circle cx="56" cy="20" r="3" fill="#e9fff8"/></g>
      <path d="M20 196 q20 -6 40 0 t40 0 t40 0 t40 0" stroke="#5fb3a8" stroke-width="1.5" fill="none" opacity=".35"/>`, 'gutter eel');
  },
  lamplighter(p) {
    return wrap(rim(p, 'b', '#5c8a86', '#0e1a1c') + glowDef(p, 'gl', '#9ff0ff') + flameDef(p, '#f0ffff', '#8fe6ff', '#3a9fd0'),
      `${shadow(110, 194, 40)}<g class="bob-slow">
      <path d="M96 60 C84 62 80 80 82 100 C78 140 74 170 72 194 L146 194 C142 170 136 140 132 100 C134 80 128 62 116 60Z" fill="url(#${p}b)"/>
      <path d="M86 46 h44 l-6 -14 h-32Z M80 46 h56 v6 h-56Z" fill="#0b1416"/>
      <ellipse cx="108" cy="66" rx="13" ry="12" fill="#050a0b"/>${eye(103, 66, 1.8, '#aef4ff')}${eye(114, 66, 1.8, '#aef4ff')}
      <path d="M90 110 C70 106 56 90 52 60" stroke="#0e1a1c" stroke-width="7" fill="none" stroke-linecap="round"/>
      <line x1="52" y1="194" x2="50" y2="20" stroke="#26343a" stroke-width="4"/>
      <g class="sway" style="transform-origin:50px 22px"><line x1="50" y1="22" x2="34" y2="30" stroke="#26343a" stroke-width="2"/>
      <path d="M26 34 h16 l-2 20 h-12Z" fill="#9ff0ff" opacity=".18" stroke="#3c5258" stroke-width="2"/>${flame(p, 34, 52, 0.7)}</g>
      <path d="M96 120 v30 M120 126 v40 M108 140 v20" stroke="#8fd6e0" stroke-width="1.5" opacity=".3"/></g>`, 'drowned lamplighter');
  },
  wisp(p) {
    return wrap(glowDef(p, 'gl', '#b8ff9a') + glowDef(p, 'core', '#efffd8') + flameDef(p, '#f4ffe0', '#a8f08a', '#3fae6a'),
      `<g class="hover">
      <circle cx="100" cy="100" r="70" fill="url(#${p}gl)" opacity=".5" class="flicker-soft"/>
      <g class="spin-slow" style="transform-origin:100px 100px">${[0, 72, 144, 216, 288].map((a) => `<g transform="rotate(${a} 100 100)">${flame(p, 100, 62, 0.9, '')}</g>`).join('')}</g>
      <circle cx="100" cy="100" r="24" fill="url(#${p}core)"/>
      <ellipse cx="92" cy="98" rx="3" ry="5" fill="#1a2a12"/><ellipse cx="108" cy="98" rx="3" ry="5" fill="#1a2a12"/></g>`, 'bog wisp');
  },
  bell(p) {
    return wrap(rim(p, 'b', '#c79a5a', '#2a1c12') + `<linearGradient id="${p}br" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#e5b46a"/><stop offset=".45" stop-color="#7a5326"/><stop offset="1" stop-color="#2e1e0e"/></linearGradient>` + glowDef(p, 'gl', '#ffd27a') + flameDef(p),
      `${shadow(100, 194, 60)}<g class="bob-slow">
      <path d="M58 194 L62 120 C64 104 80 96 100 96 C120 96 136 104 138 120 L142 194Z" fill="url(#${p}b)"/>
      <path d="M64 120 h72 M66 150 h68" stroke="#4a3420" stroke-width="3"/>
      <path d="M60 110 C40 120 34 150 40 176 M140 110 C160 120 166 150 160 176" stroke="#2a1c12" stroke-width="14" stroke-linecap="round" fill="none"/>
      <g class="sway" style="transform-origin:100px 30px">
      <path d="M100 26 C78 26 72 44 70 66 C68 82 60 90 56 96 L144 96 C140 90 132 82 130 66 C128 44 122 26 100 26Z" fill="url(#${p}br)"/>
      <rect x="94" y="16" width="12" height="12" rx="3" fill="#7a5326"/>
      <path d="M74 74 h52" stroke="#ffd27a" stroke-width="3" class="flicker-soft"/><circle cx="100" cy="74" r="20" fill="url(#${p}gl)" opacity=".6"/>
      <circle cx="100" cy="102" r="7" fill="#3a2614"/></g></g>`, 'bellwether');
  },
  twin(p, o = {}) {
    return wrap(rim(p, 'b', '#fff6e4', '#b8a488') + glowDef(p, 'gl', '#ffe2b0') + flameDef(p),
      `${shadow(100, 194, 40)}<g class="${o.flip ? 'bob' : 'bob-slow'}">
      <ellipse cx="100" cy="54" rx="20" ry="24" fill="url(#${p}b)"/>
      <path d="M100 30 v48" stroke="#8a7a62" stroke-width="1" opacity=".6"/>
      <path d="M90 52 q4 3 8 0 M102 52 q4 3 8 0" stroke="#5a4a36" stroke-width="2" fill="none"/>
      <path d="M72 84 C80 78 120 78 128 84 L134 140 C130 150 70 150 66 140Z" fill="url(#${p}b)"/>
      <path d="M72 88 L52 136 M128 88 L148 136" stroke="#cbb89a" stroke-width="12" stroke-linecap="round"/>
      <path d="M76 146 L72 194 M124 146 L128 194" stroke="#b8a488" stroke-width="16" stroke-linecap="round"/>
      <path d="M92 100 c0 12 -4 18 -2 30 M112 96 c2 14 -2 22 0 34" stroke="#fff" stroke-width="2" opacity=".35" fill="none"/></g>`, 'wax twin');
  },
  mothmother(p) {
    const wing = (sx) => `<g class="flap-slow" style="transform-origin:100px 100px"><g transform="translate(100 100) scale(${sx} 1) translate(-100 -100)">
      <path d="M100 92 C76 30 20 10 4 44 C-6 70 30 108 100 106Z" fill="url(#${p}w)" stroke="#1a0f0c" stroke-width="2"/>
      <path d="M100 106 C60 110 20 140 30 170 C40 190 80 160 100 116Z" fill="url(#${p}w)" stroke="#1a0f0c" stroke-width="2"/>
      ${eye(40, 54, 9, '#ff9a3c')}${eye(62, 80, 5, '#ffcf7a')}${eye(48, 150, 6, '#ff9a3c')}
      <path d="M30 40 C50 50 70 70 92 96 M40 140 C60 130 80 120 96 108" stroke="#c98a4a" stroke-width="1.2" opacity=".5" fill="none"/></g></g>`;
    return wrap(`<linearGradient id="${p}w" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#b07a4a"/><stop offset=".45" stop-color="#4a2c1e"/><stop offset="1" stop-color="#140a08"/></linearGradient>` + glowDef(p, 'gl', '#ffcf7a') + flameDef(p),
      `${shadow(100, 196, 50)}<g class="hover-slow">${wing(1)}${wing(-1)}
      <ellipse cx="100" cy="110" rx="12" ry="40" fill="#1e120e"/>
      <circle cx="100" cy="150" r="16" fill="url(#${p}gl)" class="flicker-soft"/>
      <path d="M94 74 C82 50 70 40 60 38 M106 74 C118 50 130 40 140 38" stroke="#3a241a" stroke-width="2.4" fill="none"/>
      ${eye(93, 80, 3, '#ffd27a')}${eye(107, 80, 3, '#ffd27a')}
      <path d="M84 66 l4 -14 l6 8 l6 -12 l6 12 l6 -8 l4 14Z" fill="#c79a5a"/>
      ${flame(p, 88, 54, 0.45)}${flame(p, 100, 48, 0.55)}${flame(p, 112, 54, 0.45)}</g>`, 'the Mothmother');
  },
  choir(p) {
    return wrap(rim(p, 'b', '#fff2dc', '#c9b08a') + glowDef(p, 'gl', '#ffd9a0') + flameDef(p),
      `${shadow(100, 194, 30)}<g class="bob">
      <path d="M78 194 L80 70 C80 62 120 62 120 70 L122 194Z" fill="url(#${p}b)"/>
      <path d="M80 72 c4 10 2 18 6 26 M116 70 c-2 12 2 20 -2 34" stroke="#fff" stroke-width="2.5" opacity=".4" fill="none"/>
      <path d="M88 104 q5 -4 10 0 M102 104 q5 -4 10 0" stroke="#5a4630" stroke-width="2.2" fill="none"/>
      <path d="M94 124 h12" stroke="#a08a68" stroke-width="2" opacity=".6"/>
      <line x1="100" y1="64" x2="100" y2="56" stroke="#2a1c12" stroke-width="2"/>${flame(p, 100, 58, 1.1)}</g>`, 'choir wick');
  },
  saint(p) {
    return wrap(rim(p, 'b', '#f7e8cc', '#9c8768') + glowDef(p, 'gl', '#ffe0a8') + flameDef(p),
      `${shadow(100, 194, 60)}<g class="bob-slow">
      <ellipse cx="100" cy="44" rx="34" ry="8" fill="none" stroke="#ffd98a" stroke-width="3" class="flicker-soft"/>
      <path d="M100 40 C84 40 78 56 80 70 C66 80 56 110 52 150 C48 170 50 186 46 194 L154 194 C150 186 152 170 148 150 C144 110 134 80 120 70 C122 56 116 40 100 40Z" fill="url(#${p}b)"/>
      <path d="M88 58 c-2 6 -2 10 2 14" stroke="#5a4630" stroke-width="2.4" fill="none"/>${eye(110, 60, 2.4, '#ffb35c')}
      <path d="M58 150 c-2 20 4 30 0 44 M80 120 c2 30 -4 50 0 74 M126 110 c-4 30 4 50 0 84 M146 150 c2 16 -2 30 2 44" stroke="#fff6e6" stroke-width="5" opacity=".35" fill="none" stroke-linecap="round"/>
      <path d="M80 100 C90 110 110 110 120 100" stroke="#6a5640" stroke-width="3" fill="none"/></g>`, 'melted saint');
  },
  censer(p) {
    return wrap(rim(p, 'b', '#8a4a4a', '#1c0d10') + glowDef(p, 'gl', '#ff9a5a') + flameDef(p),
      `${shadow(108, 194, 44)}<g class="bob-slow">
      <path d="M110 40 C88 40 80 64 82 86 C74 120 68 160 64 194 L156 194 C152 160 146 120 138 86 C140 64 132 40 110 40Z" fill="url(#${p}b)"/>
      <path d="M110 48 C96 48 92 62 94 74 C98 86 122 86 126 74 C128 62 124 48 110 48Z" fill="#070304"/>
      ${eye(104, 68, 2, '#ff8a4a')}${eye(116, 68, 2, '#ff8a4a')}
      <path d="M86 100 C70 104 60 110 54 118" stroke="#1c0d10" stroke-width="9" stroke-linecap="round" fill="none"/>
      <g class="swing" style="transform-origin:54px 118px">
        <line x1="54" y1="118" x2="44" y2="156" stroke="#6a5038" stroke-width="2"/>
        <path d="M32 156 C32 146 56 146 56 156 C56 170 32 170 32 156Z" fill="#8a6a40"/><circle cx="44" cy="162" r="14" fill="url(#${p}gl)" class="flicker-soft"/>
        <circle cx="40" cy="140" r="8" fill="#5a4a4a" opacity=".35" class="puff"/><circle cx="30" cy="126" r="11" fill="#5a4a4a" opacity=".22" class="puff"/></g></g>`, 'censer bearer');
  },
  hound(p) {
    return wrap(rim(p, 'b', '#f2e2c4', '#a48c6a') + glowDef(p, 'gl', '#ffcf8a') + flameDef(p),
      `${shadow(100, 192, 66)}<g class="bob">
      <path d="M50 120 C54 96 90 90 130 96 C156 100 166 116 160 134 C156 146 70 150 56 140Z" fill="url(#${p}b)"/>
      <path d="M64 140 l-4 50 M84 144 l2 46 M134 142 l-2 48 M152 136 l4 52" stroke="#a48c6a" stroke-width="10" stroke-linecap="round"/>
      <path d="M58 112 C40 100 24 104 18 118 C26 126 34 130 46 132 C30 136 28 144 38 146 C50 144 60 136 64 128Z" fill="url(#${p}b)"/>
      <path d="M22 122 l4 6 l4 -6 l4 6 M38 142 l4 -5 l4 5" stroke="#fff" stroke-width="1.6" fill="none"/>${eye(38, 112, 2.4, '#ff9a4a')}
      <path d="M40 104 l-6 -16 l14 10Z" fill="#a48c6a"/>
      <rect x="112" y="80" width="7" height="16" rx="2" fill="#f0e2c6"/>${flame(p, 115.5, 80, 0.7)}
      <path d="M160 118 C176 106 180 92 174 84" stroke="#a48c6a" stroke-width="6" fill="none" stroke-linecap="round" class="wag" style="transform-origin:160px 118px"/></g>`, 'wax hound');
  },
  abbess(p) {
    return wrap(rim(p, 'b', '#c77a6a', '#241014') + glowDef(p, 'gl', '#ffd09a') + flameDef(p),
      `${shadow(100, 194, 56)}<g class="bob-slow">
      <path d="M100 56 C82 56 74 76 76 96 C66 128 58 166 54 194 L146 194 C142 166 134 128 124 96 C126 76 118 56 100 56Z" fill="url(#${p}b)"/>
      <path d="M100 62 C90 62 86 72 88 82 C92 92 108 92 112 82 C114 72 110 62 100 62Z" fill="#f0e2cc"/>
      <path d="M92 76 q3 2 6 0 M102 76 q3 2 6 0" stroke="#4a3426" stroke-width="1.6" fill="none"/>
      ${[[72, 40, 12], [86, 30, 18], [100, 24, 22], [114, 30, 18], [128, 40, 12]].map(([x, y, hh]) => `<rect x="${x - 3}" y="${y}" width="6" height="${hh + 6}" fill="#efe2c6"/>${flame(p, x, y, 0.55)}`).join('')}
      <path d="M78 58 h44" stroke="#3a1a1e" stroke-width="6"/>
      <path d="M80 120 C90 134 110 134 120 120" stroke="#241014" stroke-width="10" fill="none" stroke-linecap="round"/>
      <rect x="95" y="104" width="10" height="28" rx="2" fill="#f0e2c6"/>${flame(p, 100, 104, 0.8)}</g>`, 'candlewright abbess');
  },
  reliquary(p) {
    return wrap(`<linearGradient id="${p}b" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#d4a256"/><stop offset=".4" stop-color="#5a3a1a"/><stop offset="1" stop-color="#1e1208"/></linearGradient>` + glowDef(p, 'gl', '#ffd27a') + flameDef(p),
      `${shadow(100, 194, 66)}<g class="bob-slow">
      ${[...Array(9)].map((_, i) => `<path d="M${40 + i * 15} 94 l6 -22 l6 22Z" fill="#8a6a3a"/>`).join('')}
      <path d="M36 96 C36 80 164 80 164 96 L160 104 L40 104Z" fill="url(#${p}b)"/>
      <rect x="40" y="104" width="120" height="78" rx="6" fill="url(#${p}b)"/>
      <path d="M40 182 l-6 10 M160 182 l6 10" stroke="#5a3a1a" stroke-width="8" stroke-linecap="round"/>
      <rect x="50" y="114" width="100" height="58" rx="4" fill="#120a04" stroke="#c99a50" stroke-width="2"/>
      ${eye(76, 134, 4, '#ffcf7a')}${eye(100, 150, 5, '#ff9a3c')}${eye(124, 132, 4, '#ffcf7a')}${eye(88, 160, 2.5, '#ffcf7a')}${eye(116, 162, 2.5, '#ffcf7a')}
      <circle cx="100" cy="140" r="40" fill="url(#${p}gl)" opacity=".3" class="flicker-soft"/></g>`, 'the Reliquary');
  },
  prior(p) {
    return wrap(rim(p, 'b', '#f0d8b0', '#4a2c22') + glowDef(p, 'gl', '#ffd9a0') + flameDef(p) + glowDef(p, 'halo', '#ffcf7a'),
      `${shadow(100, 196, 70)}<circle cx="100" cy="70" r="90" fill="url(#${p}halo)" opacity=".25" class="flicker-soft"/>
      <g class="bob-slow">
      <circle cx="100" cy="52" r="40" fill="none" stroke="#ffd98a" stroke-width="3" opacity=".8"/>
      <circle cx="100" cy="52" r="46" fill="none" stroke="#ffd98a" stroke-width="1" opacity=".4" class="spin-slow" stroke-dasharray="4 10" style="transform-origin:100px 52px"/>
      <path d="M100 30 C80 30 72 50 74 70 C56 86 44 130 38 194 L162 194 C156 130 144 86 126 70 C128 50 120 30 100 30Z" fill="url(#${p}b)"/>
      <path d="M100 36 C88 36 84 50 86 60 C90 72 110 72 114 60 C116 50 112 36 100 36Z" fill="#efdcc0"/>
      ${eye(94, 52, 2, '#ff9a4a')}${eye(106, 52, 2, '#ff9a4a')}
      <path d="M92 64 c0 8 -2 14 0 22 M108 64 c2 8 0 14 2 20" stroke="#efdcc0" stroke-width="3" fill="none"/>
      <path d="M44 194 c4 -30 2 -50 10 -70 M156 194 c-4 -30 -2 -50 -10 -70 M70 120 c-4 30 4 50 0 74 M130 120 c4 30 -4 50 0 74" stroke="#fff3dc" stroke-width="5" opacity=".3" fill="none" stroke-linecap="round"/>
      <path d="M74 100 C60 116 54 134 56 150 M126 100 C140 116 146 134 144 150" stroke="#4a2c22" stroke-width="12" fill="none" stroke-linecap="round"/>
      <rect x="50" y="138" width="10" height="26" fill="#efe2c6"/>${flame(p, 55, 138, 0.8)}<rect x="140" y="138" width="10" height="26" fill="#efe2c6"/>${flame(p, 145, 138, 0.8)}
      <path d="M90 100 h20 M100 92 v30" stroke="#ffd98a" stroke-width="3"/></g>`, 'the Waxen Prior');
  },
  shade(p) {
    return wrap(rim(p, 'b', '#6a58a8', '#0a0814') + glowDef(p, 'gl', '#b8a4ff'),
      `<g class="hover-slow">
      <path d="M100 36 C76 36 66 60 68 84 C64 120 56 150 50 170 C62 160 66 176 76 168 C82 182 92 170 100 186 C108 170 118 182 124 168 C134 176 138 160 150 170 C144 150 136 120 132 84 C134 60 124 36 100 36Z" fill="url(#${p}b)" opacity=".95"/>
      <ellipse cx="90" cy="76" rx="7" ry="10" fill="#000"/><ellipse cx="110" cy="76" rx="7" ry="10" fill="#000"/>
      ${eye(90, 78, 2, '#c9b8ff')}${eye(110, 78, 2, '#c9b8ff')}
      <path d="M80 104 C70 120 60 124 46 120 M120 104 C130 120 140 124 154 120" stroke="#0a0814" stroke-width="8" fill="none" stroke-linecap="round"/></g>`, 'lightless shade');
  },
  sentinel(p) {
    return wrap(rim(p, 'b', '#7a72a0', '#14111f') + glowDef(p, 'gl', '#c9b8ff'),
      `${shadow(100, 194, 64)}<g class="bob-slow">
      <line x1="150" y1="20" x2="150" y2="194" stroke="#2a2540" stroke-width="5"/><path d="M150 16 l14 18 l-14 14 l-6 -16Z" fill="#4a4270"/>
      <path d="M100 52 C84 52 78 66 80 80 L72 90 L68 190 L132 190 L128 90 L120 80 C122 66 116 52 100 52Z" fill="url(#${p}b)"/>
      <path d="M86 70 h28" stroke="#d9ccff" stroke-width="3" class="flicker-soft"/><circle cx="100" cy="70" r="16" fill="url(#${p}gl)" opacity=".5"/>
      <path d="M40 90 C40 84 84 84 84 90 L82 150 C80 168 62 176 62 176 C62 176 44 168 42 150Z" fill="url(#${p}b)" stroke="#5a5280" stroke-width="2"/>
      <path d="M62 100 v60 M50 120 h24" stroke="#8a80c0" stroke-width="2" opacity=".5"/></g>`, 'gloam sentinel');
  },
  wraith(p) {
    return wrap(`<linearGradient id="${p}b" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#3a1a12"/><stop offset="1" stop-color="#0c0504"/></linearGradient>` + glowDef(p, 'gl', '#ff8a3d') + flameDef(p, '#fff0c0', '#ff9a3c', '#d03a1a'),
      `${shadow(100, 194, 40)}<g class="hover">
      <path d="M100 50 C84 50 78 66 80 80 C70 100 68 130 72 160 C78 176 90 186 100 194 C110 186 122 176 128 160 C132 130 130 100 120 80 C122 66 116 50 100 50Z" fill="url(#${p}b)"/>
      <path d="M90 90 l8 20 l-6 14 l10 18 M112 96 l-6 16 l8 12 l-4 22 M84 140 l10 8 M116 150 l-8 10" stroke="#ff8a3d" stroke-width="2" fill="none" class="flicker-soft"/>
      ${eye(92, 72, 2.4, '#ffe08a')}${eye(108, 72, 2.4, '#ffe08a')}
      ${flame(p, 88, 54, 0.9)}${flame(p, 100, 48, 1.2)}${flame(p, 112, 54, 0.9)}
      <path d="M80 100 C62 110 54 120 50 136 M120 100 C138 110 146 120 150 136" stroke="#1c0a06" stroke-width="8" stroke-linecap="round" fill="none"/></g>`, 'cinderwraith');
  },
  umbral(p) { return ART.moth(p, { wing: '#1e1830', spot: '#a78bfa', glow: '#c4b5fd', edge: '#4a3c7a' }); },
  echo(p) {
    return wrap(rim(p, 'c', '#7a6ab0', '#120f1e') + glowDef(p, 'gl', '#e6ddff') + flameDef(p, '#ffffff', '#e0d8ff', '#9a84ff') + glowDef(p, 'halo', '#c4b5fd'),
      `${shadow(108, 194, 46)}<circle cx="50" cy="118" r="70" fill="url(#${p}halo)" opacity=".3" class="flicker-soft"/>
      <g class="bob" opacity=".92">
      <path d="M108 40 C130 42 138 64 136 86 C144 120 154 160 160 192 L60 192 C66 160 76 122 82 88 C78 62 88 42 108 40Z" fill="url(#${p}c)"/>
      <path d="M108 46 C122 48 128 62 126 78 C122 92 94 92 90 78 C88 62 96 48 108 46Z" fill="#05040a"/>
      ${eye(102, 70, 1.8, '#e6ddff')}${eye(114, 70, 1.8, '#e6ddff')}
      <path d="M90 96 C76 100 64 104 54 100" stroke="#1a1630" stroke-width="9" stroke-linecap="round" fill="none"/>
      <g class="sway" style="transform-origin:52px 98px"><line x1="52" y1="98" x2="50" y2="108" stroke="#5a5080" stroke-width="2"/>
      <path d="M38 110 h24 l-3 30 h-18Z" fill="#e6ddff" opacity=".2" stroke="#6a60a0" stroke-width="2.5"/>${flame(p, 50, 136, 0.95)}</g></g>`, 'echo of Corwin');
  },
  dimmer(p) {
    return wrap(`<radialGradient id="${p}sun" cx=".45" cy=".4"><stop offset="0" stop-color="#1a1430"/><stop offset=".7" stop-color="#05030a"/><stop offset="1" stop-color="#000"/></radialGradient>` + glowDef(p, 'gl', '#c4b5fd') + glowDef(p, 'eye', '#f0e8ff') + flameDef(p),
      `<g class="hover-slow">
      <circle cx="100" cy="96" r="100" fill="url(#${p}gl)" opacity=".35" class="flicker-soft"/>
      <g class="spin-slow" style="transform-origin:100px 96px">${[...Array(12)].map((_, i) => `<path d="M100 96 L${100 + Math.cos(i * 0.5236) * 96} ${96 + Math.sin(i * 0.5236) * 96}" stroke="#1a1430" stroke-width="${i % 2 ? 4 : 9}" stroke-linecap="round" opacity=".9"/>`).join('')}</g>
      <circle cx="100" cy="96" r="58" fill="none" stroke="#d9ccff" stroke-width="2.5" opacity=".8" class="flicker-soft"/>
      <circle cx="100" cy="96" r="54" fill="url(#${p}sun)"/>
      <g class="blink" style="transform-origin:100px 96px"><ellipse cx="100" cy="96" rx="22" ry="12" fill="url(#${p}eye)"/><circle cx="100" cy="96" r="6" fill="#000"/><circle cx="98" cy="94" r="2" fill="#fff"/></g>
      <path d="M58 140 C40 170 50 186 30 196 M142 140 C160 170 150 186 170 196 M100 150 C96 170 104 184 100 198" stroke="#0a0714" stroke-width="7" fill="none" stroke-linecap="round" class="sway-slow" style="transform-origin:100px 140px"/></g>`, 'the Dimmer');
  },
};

/** The SVG of a creature (its art key from data/enemies.js, or 'hero') */
export function creatureSvg(art, opts = {}) {
  const p = `k${++n}`;
  return (ART[art] || ART.shade)(p, opts);
}
