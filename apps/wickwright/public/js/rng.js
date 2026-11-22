// A seeded random source whose whole state is one number, so it saves with the run: a reload (or
// another device) continues exactly where the descent left off, and nothing can be re-rolled.
// mulberry32.

export const makeRng = (seed) => ({ s: seed >>> 0 });

export function next(r) {
  let t = (r.s = (r.s + 0x6d2b79f5) >>> 0);
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

/** A whole number from a to b, both included */
export const int = (r, a, b) => a + Math.floor(next(r) * (b - a + 1));
export const chance = (r, p) => next(r) < p;
export const pick = (r, arr) => arr[Math.floor(next(r) * arr.length)];

export function shuffle(r, arr) {
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(next(r) * (i + 1));
    [arr[i], arr[j]] = [arr[j], arr[i]];
  }
  return arr;
}

/** One of [[item, weight], …] */
export function weighted(r, entries) {
  const total = entries.reduce((s, [, w]) => s + w, 0);
  let x = next(r) * total;
  for (const [item, w] of entries) { x -= w; if (x < 0) return item; }
  return entries[entries.length - 1][0];
}

/** A stable 32-bit hash of a text (card art, names) */
export function hash(s) {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
  return h >>> 0;
}
