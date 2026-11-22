// Particles over everything (canvas #fx, pointer-events: none): sparks, embers, smoke, rings,
// shards of Ward, and comets that fly from a card to its target. The loop only runs while something
// is alive, and nothing is spawned while motion is off.
import { motionOn } from '../motion.js';

let canvas, ctx, w = 0, h = 0, dpr = 1;
const parts = [];
let running = false;
let last = 0;

export function initFx(el) {
  canvas = el;
  ctx = canvas.getContext('2d');
  const size = () => {
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    w = window.innerWidth; h = window.innerHeight;
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  };
  size();
  window.addEventListener('resize', size);
}

const rnd = (a, b) => a + Math.random() * (b - a);

function spawn(p) {
  parts.push({ life: 0, g: 0, drag: 0.98, size: 3, kind: 'glow', alpha: 1, rot: 0, vr: 0, ...p });
  if (!running) { running = true; last = performance.now(); requestAnimationFrame(loop); }
}

function loop(now) {
  const dt = Math.min(0.05, (now - last) / 1000);
  last = now;
  ctx.clearRect(0, 0, w, h);
  for (let i = parts.length - 1; i >= 0; i--) {
    const p = parts[i];
    p.life += dt;
    if (p.life >= p.max) { parts.splice(i, 1); continue; }
    if (p.update) p.update(p, dt);
    p.vx *= p.drag ** (dt * 60); p.vy *= p.drag ** (dt * 60);
    p.vy += p.g * dt;
    p.x += p.vx * dt; p.y += p.vy * dt;
    p.rot += p.vr * dt;
    draw(p);
  }
  if (parts.length) requestAnimationFrame(loop);
  else { running = false; ctx.clearRect(0, 0, w, h); }
}

function draw(p) {
  const t = p.life / p.max;
  const a = p.alpha * (p.fadeIn ? Math.min(1, t * 6) : 1) * (1 - t) ** (p.ease || 1);
  if (a <= 0.003) return;
  ctx.globalAlpha = a;
  if (p.kind === 'smoke') {
    ctx.globalCompositeOperation = 'source-over';
    const r = p.size * (1 + t * 2.2);
    const g = ctx.createRadialGradient(p.x, p.y, 0, p.x, p.y, r);
    g.addColorStop(0, p.color); g.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.fillStyle = g;
    ctx.beginPath(); ctx.arc(p.x, p.y, r, 0, Math.PI * 2); ctx.fill();
    return;
  }
  ctx.globalCompositeOperation = 'lighter';
  if (p.kind === 'spark') {
    ctx.strokeStyle = p.color; ctx.lineWidth = p.size; ctx.lineCap = 'round';
    ctx.beginPath(); ctx.moveTo(p.x, p.y); ctx.lineTo(p.x - p.vx * 0.035, p.y - p.vy * 0.035); ctx.stroke();
  } else if (p.kind === 'ring') {
    ctx.strokeStyle = p.color; ctx.lineWidth = p.size * (1 - t);
    ctx.beginPath(); ctx.arc(p.x, p.y, p.r0 + (p.r1 - p.r0) * (1 - (1 - t) ** 3), 0, Math.PI * 2); ctx.stroke();
  } else if (p.kind === 'shard') {
    ctx.save(); ctx.translate(p.x, p.y); ctx.rotate(p.rot);
    ctx.fillStyle = p.color; ctx.beginPath(); ctx.moveTo(0, -p.size); ctx.lineTo(p.size * 0.6, 0); ctx.lineTo(0, p.size); ctx.lineTo(-p.size * 0.6, 0); ctx.closePath(); ctx.fill();
    ctx.restore();
  } else {
    const r = p.size * (p.grow ? 1 + t * p.grow : 1);
    const g = ctx.createRadialGradient(p.x, p.y, 0, p.x, p.y, r * 3);
    g.addColorStop(0, p.color); g.addColorStop(0.25, p.color); g.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.fillStyle = g;
    ctx.beginPath(); ctx.arc(p.x, p.y, r * 3, 0, Math.PI * 2); ctx.fill();
  }
  ctx.globalAlpha = 1;
}

const FIRE = ['#ffd27a', '#ffb347', '#ff8a3d', '#ff6b4a', '#fff1c1'];
const WARD = ['#fff4d6', '#f5e6c4', '#ffe3a3', '#d9f1ff'];
const PALETTES = {
  fire: FIRE, ward: WARD, heal: ['#b9f6ca', '#7ee2a8', '#e9fff1'], dark: ['#a78bfa', '#6d5bd0', '#c4b5fd'],
  ice: ['#9fd6ff', '#d9f1ff', '#7cc4f5'], gold: ['#ffe08a', '#ffd166', '#fff3c4'], blood: ['#ff6b6b', '#ff8a8a', '#ffd0d0'],
};
const pickc = (arr) => arr[Math.floor(Math.random() * arr.length)];

/** A burst of particles at (x, y): 'hit', 'fire', 'ward', 'heal', 'death', 'dark', 'embers', 'status', 'summon' */
export function burst(x, y, type = 'hit', scale = 1) {
  if (!motionOn() || !ctx) return;
  const n = (k) => Math.round(k * scale);
  if (type === 'hit' || type === 'fire') {
    for (let i = 0; i < n(type === 'fire' ? 26 : 18); i++) {
      const a = rnd(0, Math.PI * 2); const s = rnd(120, 520) * scale;
      spawn({ x, y, vx: Math.cos(a) * s, vy: Math.sin(a) * s - 80, g: 600, drag: 0.93, max: rnd(0.3, 0.7), kind: 'spark', size: rnd(1.4, 2.6), color: pickc(FIRE) });
    }
    for (let i = 0; i < n(8); i++) spawn({ x: x + rnd(-14, 14), y: y + rnd(-14, 14), vx: rnd(-40, 40), vy: rnd(-90, -30), max: rnd(0.5, 1.1), size: rnd(3, 6), color: pickc(FIRE), drag: 0.96 });
    spawn({ x, y, vx: 0, vy: 0, kind: 'ring', r0: 6, r1: 70 * scale, size: 5, max: 0.4, color: '#ffcf8a' });
    for (let i = 0; i < n(4); i++) spawn({ x: x + rnd(-10, 10), y: y + rnd(-10, 10), vx: rnd(-20, 20), vy: rnd(-40, -10), kind: 'smoke', size: rnd(10, 18), max: rnd(0.8, 1.4), alpha: 0.35, color: 'rgba(40,32,36,0.8)' });
  } else if (type === 'ward') {
    spawn({ x, y, vx: 0, vy: 0, kind: 'ring', r0: 20, r1: 80 * scale, size: 4, max: 0.55, color: '#ffe9b8' });
    for (let i = 0; i < n(16); i++) {
      const a = rnd(0, Math.PI * 2);
      spawn({ x: x + Math.cos(a) * 40, y: y + Math.sin(a) * 40, vx: Math.cos(a) * rnd(20, 90), vy: Math.sin(a) * rnd(20, 90) - 30, max: rnd(0.5, 0.9), kind: 'shard', size: rnd(3, 6), rot: a, vr: rnd(-6, 6), color: pickc(WARD), drag: 0.95 });
    }
  } else if (type === 'shatter') {
    for (let i = 0; i < n(20); i++) {
      const a = rnd(0, Math.PI * 2); const s = rnd(80, 300);
      spawn({ x, y, vx: Math.cos(a) * s, vy: Math.sin(a) * s, g: 500, max: rnd(0.5, 0.9), kind: 'shard', size: rnd(3, 7), rot: a, vr: rnd(-10, 10), color: pickc(WARD), drag: 0.95 });
    }
  } else if (type === 'heal') {
    for (let i = 0; i < n(18); i++) spawn({ x: x + rnd(-40, 40), y: y + rnd(-20, 40), vx: rnd(-10, 10), vy: rnd(-120, -50), max: rnd(0.7, 1.3), size: rnd(2, 4), color: pickc(PALETTES.heal), fadeIn: true });
  } else if (type === 'death') {
    for (let i = 0; i < n(60); i++) {
      spawn({ x: x + rnd(-50, 50), y: y + rnd(-60, 50), vx: rnd(-50, 50), vy: rnd(-160, -30), g: -20, max: rnd(0.8, 1.8), size: rnd(1.5, 4), color: pickc(FIRE), drag: 0.97, fadeIn: true });
    }
    for (let i = 0; i < n(10); i++) spawn({ x: x + rnd(-40, 40), y: y + rnd(-40, 40), vx: rnd(-20, 20), vy: rnd(-50, -20), kind: 'smoke', size: rnd(18, 30), max: rnd(1.2, 2), alpha: 0.45, color: 'rgba(30,24,30,0.9)' });
  } else if (type === 'dark' || type === 'status') {
    const pal = type === 'dark' ? PALETTES.dark : PALETTES.ice;
    for (let i = 0; i < n(14); i++) {
      const a = rnd(0, Math.PI * 2);
      spawn({ x: x + Math.cos(a) * 50, y: y + Math.sin(a) * 50, vx: -Math.cos(a) * 80, vy: -Math.sin(a) * 80, max: rnd(0.5, 0.8), size: rnd(2, 4), color: pickc(pal), fadeIn: true });
    }
  } else if (type === 'embers') {
    for (let i = 0; i < n(12); i++) spawn({ x: x + rnd(-12, 12), y: y + rnd(-6, 6), vx: rnd(-30, 30), vy: rnd(-140, -60), max: rnd(0.6, 1.1), size: rnd(1.5, 3), color: pickc(FIRE), fadeIn: true });
  } else if (type === 'summon') {
    spawn({ x, y, vx: 0, vy: 0, kind: 'ring', r0: 60, r1: 4, size: 5, max: 0.5, color: '#c4b5fd' });
    for (let i = 0; i < n(20); i++) {
      const a = rnd(0, Math.PI * 2);
      spawn({ x: x + Math.cos(a) * 80, y: y + Math.sin(a) * 80, vx: -Math.cos(a) * 160, vy: -Math.sin(a) * 160, max: 0.5, size: rnd(2, 3.5), color: pickc(PALETTES.dark) });
    }
  }
}

/** A comet from one point to another; resolves when it lands */
export function comet(x1, y1, x2, y2, { color = 'fire', ms = 260 } = {}) {
  if (!motionOn() || !ctx) return Promise.resolve();
  const pal = PALETTES[color] || FIRE;
  return new Promise((resolve) => {
    const dur = ms / 1000;
    const cx = (x1 + x2) / 2 + rnd(-60, 60);
    const cy = Math.min(y1, y2) - rnd(60, 140);
    spawn({
      x: x1, y: y1, vx: 0, vy: 0, drag: 1, max: dur, size: 7, color: pal[0], ease: 0,
      update: (p) => {
        const t = Math.min(1, p.life / dur);
        const u = 1 - t;
        p.x = u * u * x1 + 2 * u * t * cx + t * t * x2;
        p.y = u * u * y1 + 2 * u * t * cy + t * t * y2;
        p.vx = 0; p.vy = 0;
        spawn({ x: p.x, y: p.y, vx: rnd(-30, 30), vy: rnd(-30, 30), max: rnd(0.2, 0.45), size: rnd(2, 4.5), color: pickc(pal) });
      },
    });
    setTimeout(resolve, ms);
  });
}

/** Embers drifting up from an element's area (card burning away) */
export function burnAway(rect) {
  if (!motionOn() || !ctx) return;
  for (let i = 0; i < 40; i++) {
    spawn({ x: rect.left + Math.random() * rect.width, y: rect.top + Math.random() * rect.height, vx: rnd(-20, 20), vy: rnd(-120, -40), max: rnd(0.6, 1.3), size: rnd(1.5, 3.5), color: pickc(FIRE), fadeIn: true });
  }
}

export const center = (el) => {
  const r = el.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
};
