// The world behind the game (canvas #backdrop), drawn in code for each depth:
//   title  Lowmere above: rooftops against the glow of the Wick far below
//   1      the Drowned Market: half-sunk houses, hanging lanterns, black water with reflections
//   2      the Wax Cathedral: arches and pillars streaked with wax, rows of candles
//   3      the Hollow Wick: broken rock around a black sun with a thin ring of light
// The silhouettes are drawn once per size and scene; fog, motes and flickering lights move on top
// (about 30 frames a second, paused when the tab is hidden; drawn once when motion is off).
import { makeRng, next } from '../rng.js';
import { motionOn, onMotionChange } from '../motion.js';

const SCENES = {
  title: { sky: ['#07060b', '#1a0f18', '#3a1a1c'], glow: [255, 170, 90], fog: [70, 40, 50], mote: [255, 190, 120], up: true },
  1: { sky: ['#04090c', '#0a1a1f', '#10282b'], glow: [255, 190, 110], fog: [40, 80, 84], mote: [255, 200, 130], up: true, water: true },
  2: { sky: ['#0b0608', '#1c0d10', '#341618'], glow: [255, 160, 90], fog: [90, 50, 50], mote: [255, 220, 170], up: true },
  3: { sky: ['#050409', '#0b0814', '#151026'], glow: [190, 160, 255], fog: [50, 40, 80], mote: [180, 160, 255], up: false },
};

let canvas, ctx, layer, scene = 'title', w = 0, h = 0, seed = 7;
let motes = [];
let lights = [];
let raf = 0;
let lastFrame = 0;
let dim = 0;

export function initBackdrop(el) {
  canvas = el;
  ctx = canvas.getContext('2d');
  window.addEventListener('resize', () => { build(); frame(performance.now(), true); });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) start(); });
  onMotionChange(() => { build(); start(); });
  build();
  start();
}

/** Show a scene ('title', 1, 2, 3); `darker` dims it (behind the map) */
export function setScene(name, { darker = 0, seed: s = 7 } = {}) {
  const key = String(name);
  if (key === scene && s === seed && darker === dim) return;
  scene = key in SCENES ? key : 'title';
  seed = s;
  dim = darker;
  build();
  start();
}

function start() {
  cancelAnimationFrame(raf);
  if (!motionOn()) { frame(performance.now(), true); return; }
  const loop = (t) => {
    if (document.hidden) return;
    if (t - lastFrame > 32) { frame(t); lastFrame = t; }
    raf = requestAnimationFrame(loop);
  };
  raf = requestAnimationFrame(loop);
}

const rgba = ([r, g, b], a) => `rgba(${r},${g},${b},${a})`;

function build() {
  if (!canvas) return;
  // half resolution: soft shapes, a quarter of the pixels
  const s = Math.min(1, (window.devicePixelRatio || 1) * 0.6);
  w = Math.max(320, Math.round(window.innerWidth * s));
  h = Math.max(320, Math.round(window.innerHeight * s));
  canvas.width = w; canvas.height = h;
  layer = document.createElement('canvas');
  layer.width = w; layer.height = h;
  const g = layer.getContext('2d');
  const sc = SCENES[scene];
  const r = makeRng(seed * 31 + scene.length);
  lights = [];
  // the sky
  const sky = g.createLinearGradient(0, 0, 0, h);
  sky.addColorStop(0, sc.sky[0]); sky.addColorStop(0.6, sc.sky[1]); sky.addColorStop(1, sc.sky[2]);
  g.fillStyle = sky; g.fillRect(0, 0, w, h);
  if (scene === 'title') drawTitle(g, r, sc);
  else if (scene === '1') drawMarket(g, r, sc);
  else if (scene === '2') drawCathedral(g, r, sc);
  else drawHollow(g, r, sc);
  // a vignette, always
  const v = g.createRadialGradient(w / 2, h * 0.55, Math.min(w, h) * 0.25, w / 2, h * 0.55, Math.max(w, h) * 0.8);
  v.addColorStop(0, 'rgba(0,0,0,0)'); v.addColorStop(1, 'rgba(0,0,0,0.75)');
  g.fillStyle = v; g.fillRect(0, 0, w, h);
  motes = Array.from({ length: Math.round((w * h) / 9000) }, () => ({ x: next(r) * w, y: next(r) * h, s: 0.6 + next(r) * 1.8, v: 6 + next(r) * 22, ph: next(r) * 6.28 }));
}

// ---------- the scenes (silhouettes) ----------

function glowAt(g, x, y, rad, color, a) {
  const gr = g.createRadialGradient(x, y, 0, x, y, rad);
  gr.addColorStop(0, rgba(color, a)); gr.addColorStop(1, rgba(color, 0));
  g.fillStyle = gr; g.fillRect(x - rad, y - rad, rad * 2, rad * 2);
}

function skyline(g, r, base, height, color, { chimneys = true, windows = null } = {}) {
  g.fillStyle = color;
  g.beginPath();
  g.moveTo(0, h);
  let x = -10;
  while (x < w + 10) {
    const bw = 30 + next(r) * 70;
    const bh = height * (0.45 + next(r) * 0.55);
    const top = base - bh;
    g.lineTo(x, top + 12);
    if (next(r) < 0.55) { g.lineTo(x + bw / 2, top - 10 - next(r) * 22); g.lineTo(x + bw, top + 12); } // a gable
    else g.lineTo(x + bw, top + 12);
    if (chimneys && next(r) < 0.35) { const cx = x + bw * 0.3; g.lineTo(cx, top + 12); g.lineTo(cx, top - 14); g.lineTo(cx + 8, top - 14); g.lineTo(cx + 8, top + 12); }
    if (windows && next(r) < 0.5) lights.push({ x: x + bw * (0.25 + next(r) * 0.5), y: top + 20 + next(r) * bh * 0.5, r: 2 + next(r) * 2, c: windows, ph: next(r) * 6.28, small: true });
    x += bw;
  }
  g.lineTo(w + 10, h);
  g.closePath();
  g.fill();
}

function drawTitle(g, r, sc) {
  glowAt(g, w / 2, h * 1.05, h * 0.9, sc.glow, 0.55);
  glowAt(g, w / 2, h * 0.98, h * 0.35, [255, 220, 160], 0.4);
  skyline(g, r, h * 0.72, h * 0.28, '#120a10', { windows: [255, 190, 110] });
  skyline(g, r, h * 0.86, h * 0.3, '#0a0609', { windows: [255, 170, 90] });
  g.fillStyle = '#050305';
  g.fillRect(0, h * 0.93, w, h);
}

function drawMarket(g, r, sc) {
  glowAt(g, w * 0.5, h * 0.2, h * 0.7, [60, 120, 120], 0.18);
  skyline(g, r, h * 0.62, h * 0.32, '#0b171a', { windows: [255, 200, 120] });
  skyline(g, r, h * 0.7, h * 0.26, '#071013', { windows: [255, 180, 100] });
  // ropes with lanterns between the houses
  for (let i = 0; i < 4; i++) {
    const y0 = h * (0.12 + next(r) * 0.25);
    const sag = 20 + next(r) * 40;
    g.strokeStyle = 'rgba(10,20,22,0.9)'; g.lineWidth = 1.5;
    g.beginPath(); g.moveTo(-10, y0); g.quadraticCurveTo(w / 2, y0 + sag * 2, w + 10, y0 + next(r) * 30); g.stroke();
    for (let k = 1; k < 6; k++) {
      const t = k / 6 + (next(r) - 0.5) * 0.05;
      const ly = (1 - t) * (1 - t) * y0 + 2 * (1 - t) * t * (y0 + sag * 2) + t * t * (y0 + 15);
      if (next(r) < 0.45) lights.push({ x: t * w, y: ly + 10, r: 2.5 + next(r) * 1.5, c: sc.glow, ph: next(r) * 6.28, hang: true });
    }
  }
  // the black water
  const wl = h * 0.74;
  const water = g.createLinearGradient(0, wl, 0, h);
  water.addColorStop(0, '#081416'); water.addColorStop(1, '#020607');
  g.fillStyle = water; g.fillRect(0, wl, w, h - wl);
  g.strokeStyle = 'rgba(120,200,200,0.07)';
  for (let i = 0; i < 40; i++) { const y = wl + next(r) * (h - wl); const x = next(r) * w; g.beginPath(); g.moveTo(x, y); g.lineTo(x + 20 + next(r) * 60, y); g.stroke(); }
}

function drawCathedral(g, r, sc) {
  glowAt(g, w * 0.5, h * 0.35, h * 0.6, sc.glow, 0.22);
  // a great window
  g.fillStyle = 'rgba(255,170,110,0.07)';
  g.beginPath(); g.moveTo(w * 0.42, h * 0.62); g.lineTo(w * 0.42, h * 0.28); g.quadraticCurveTo(w * 0.5, h * 0.08, w * 0.58, h * 0.28); g.lineTo(w * 0.58, h * 0.62); g.fill();
  // arches and pillars
  const n = Math.max(4, Math.round(w / 220));
  for (let i = 0; i <= n; i++) {
    const x = (i / n) * w;
    const pw = 26 + next(r) * 14;
    const grad = g.createLinearGradient(x - pw / 2, 0, x + pw / 2, 0);
    grad.addColorStop(0, '#120709'); grad.addColorStop(0.5, '#241013'); grad.addColorStop(1, '#0c0506');
    g.fillStyle = grad;
    g.fillRect(x - pw / 2, h * 0.1, pw, h);
    // wax runs down the pillars
    g.fillStyle = 'rgba(240,220,190,0.08)';
    for (let k = 0; k < 4; k++) { const dx = x - pw / 2 + next(r) * pw; g.fillRect(dx, h * 0.1, 2 + next(r) * 3, h * (0.1 + next(r) * 0.4)); }
    if (i < n) {
      g.strokeStyle = '#1b0b0e'; g.lineWidth = 16;
      g.beginPath(); g.moveTo(x, h * 0.32); g.quadraticCurveTo(x + w / n / 2, h * -0.05, x + w / n, h * 0.32); g.stroke();
    }
  }
  // rows of candles
  for (let row = 0; row < 2; row++) {
    const y = h * (0.7 + row * 0.08);
    for (let x = 10 + next(r) * 30; x < w; x += 24 + next(r) * 40) {
      const ch = 10 + next(r) * 18;
      g.fillStyle = 'rgba(230,210,180,0.18)';
      g.fillRect(x, y - ch, 4, ch);
      lights.push({ x: x + 2, y: y - ch - 3, r: 2.2, c: sc.glow, ph: next(r) * 6.28, small: true });
    }
  }
  g.fillStyle = '#080304'; g.fillRect(0, h * 0.86, w, h);
}

function drawHollow(g, r, sc) {
  // the black sun and its ring
  const cx = w * 0.5, cy = h * 0.34, rad = Math.min(w, h) * 0.17;
  glowAt(g, cx, cy, rad * 3.2, sc.glow, 0.16);
  g.strokeStyle = 'rgba(210,190,255,0.35)'; g.lineWidth = 2.5;
  g.beginPath(); g.arc(cx, cy, rad * 1.04, 0, Math.PI * 2); g.stroke();
  g.fillStyle = '#020104'; g.beginPath(); g.arc(cx, cy, rad, 0, Math.PI * 2); g.fill();
  // broken rock
  for (const [base, col] of [[0.62, '#0d0a17'], [0.76, '#07050d']]) {
    g.fillStyle = col;
    g.beginPath(); g.moveTo(0, h);
    for (let x = 0; x <= w + 40; x += 20 + next(r) * 50) g.lineTo(x, h * base - next(r) * h * 0.18);
    g.lineTo(w + 40, h); g.closePath(); g.fill();
  }
  // floating shards
  for (let i = 0; i < 14; i++) {
    const x = next(r) * w, y = next(r) * h * 0.6, s = 4 + next(r) * 14;
    g.fillStyle = 'rgba(20,16,36,0.9)';
    g.beginPath(); g.moveTo(x, y - s); g.lineTo(x + s * 0.5, y); g.lineTo(x, y + s * 0.8); g.lineTo(x - s * 0.5, y); g.fill();
  }
  lights.push({ x: cx, y: cy, r: rad * 1.1, c: sc.glow, ph: 0, ring: true });
}

// ---------- every frame ----------

function frame(t, still = false) {
  if (!layer) return;
  const sec = t / 1000;
  const sc = SCENES[scene];
  ctx.globalCompositeOperation = 'source-over';
  ctx.globalAlpha = 1;
  ctx.drawImage(layer, 0, 0);
  ctx.globalCompositeOperation = 'lighter';
  // flickering lights
  for (const l of lights) {
    const f = still ? 0.85 : 0.75 + 0.25 * Math.sin(sec * (l.small ? 7 : 3) + l.ph) * Math.sin(sec * 1.7 + l.ph * 2);
    if (l.ring) {
      const gr = ctx.createRadialGradient(l.x, l.y, l.r * 0.9, l.x, l.y, l.r * 1.5);
      gr.addColorStop(0, rgba(l.c, 0.22 * f)); gr.addColorStop(1, rgba(l.c, 0));
      ctx.fillStyle = gr; ctx.beginPath(); ctx.arc(l.x, l.y, l.r * 1.5, 0, Math.PI * 2); ctx.fill();
      continue;
    }
    const y = l.hang && !still ? l.y + Math.sin(sec * 0.8 + l.ph) * 2 : l.y;
    const rad = l.r * (l.small ? 4 : 6);
    const gr = ctx.createRadialGradient(l.x, y, 0, l.x, y, rad);
    gr.addColorStop(0, rgba(l.c, 0.55 * f)); gr.addColorStop(0.2, rgba(l.c, 0.18 * f)); gr.addColorStop(1, rgba(l.c, 0));
    ctx.fillStyle = gr; ctx.fillRect(l.x - rad, y - rad, rad * 2, rad * 2);
    if (sc.water && !l.small) { // its reflection in the water
      const ry = h * 0.74 + (h * 0.74 - y) * 0.25 + 10;
      ctx.fillStyle = rgba(l.c, 0.08 * f);
      ctx.fillRect(l.x - 6 + Math.sin(sec * 2 + l.ph) * 3, ry, 12, 2);
      ctx.fillRect(l.x - 4 + Math.sin(sec * 2.6 + l.ph) * 4, ry + 5, 8, 2);
    }
  }
  // drifting fog
  ctx.globalCompositeOperation = 'source-over';
  for (let i = 0; i < 3; i++) {
    const fx = ((still ? 0.3 : sec * (0.008 + i * 0.004)) + i * 0.37) % 1.4 - 0.2;
    const gr = ctx.createRadialGradient(fx * w, h * (0.55 + i * 0.12), 0, fx * w, h * (0.55 + i * 0.12), w * 0.45);
    gr.addColorStop(0, rgba(sc.fog, 0.14)); gr.addColorStop(1, rgba(sc.fog, 0));
    ctx.fillStyle = gr; ctx.fillRect(0, 0, w, h);
  }
  // motes: embers rising, or ash falling in the Hollow
  ctx.globalCompositeOperation = 'lighter';
  for (const m of motes) {
    const dy = still ? 0 : (sec * m.v) % (h + 20);
    const y = sc.up ? (m.y - dy + h + 20) % (h + 20) - 10 : (m.y + dy) % (h + 20) - 10;
    const x = m.x + (still ? 0 : Math.sin(sec * 0.6 + m.ph) * 12);
    const a = 0.25 + 0.35 * (still ? 0.5 : 0.5 + 0.5 * Math.sin(sec * 2 + m.ph));
    ctx.fillStyle = rgba(sc.mote, a * 0.7);
    ctx.fillRect(x, y, m.s, m.s);
  }
  if (dim) { ctx.globalCompositeOperation = 'source-over'; ctx.fillStyle = `rgba(0,0,0,${dim})`; ctx.fillRect(0, 0, w, h); }
}
