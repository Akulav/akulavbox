// What carries across descents: the story so far, memories, Gloom, and the numbers. Saved to the
// account as the "meta" save (the server reads a few of these for the launcher and the AI connector:
// runs, wins, best, chapter, memories, gloomUnlocked, slain).
import { CHAPTERS, MEMORIES, MAX_GLOOM } from '../data/story.js';

export function newMeta() {
  return {
    v: 1, runs: 0, wins: 0, deaths: 0, chapter: 0, chapters: [], read: [], memories: [],
    best: { act: 0, floor: 0, score: 0 }, gloomUnlocked: 0, slain: 0, bossKills: {}, history: [],
  };
}

/** A meta save from the server, filled out to the current shape */
export function loadMeta(m) {
  const base = newMeta();
  if (!m || typeof m !== 'object') return base;
  const out = { ...base, ...m };
  for (const k of ['chapters', 'read', 'memories', 'history']) if (!Array.isArray(out[k])) out[k] = [];
  if (!out.best || typeof out.best !== 'object') out.best = base.best;
  if (!out.bossKills || typeof out.bossKills !== 'object') out.bossKills = {};
  return out;
}

/** Something happened (see CHAPTERS[].when): open its chapter. True when a chapter opened. */
export function reach(meta, moment) {
  const ch = CHAPTERS.find((c) => c.when === moment);
  if (!ch || meta.chapters.includes(ch.id)) return false;
  meta.chapters.push(ch.id);
  meta.chapter = meta.chapters.length;
  return true;
}

export const unread = (meta) => CHAPTERS.filter((c) => meta.chapters.includes(c.id) && !meta.read.includes(c.id));
export function markRead(meta) { for (const c of unread(meta)) meta.read.push(c.id); }

/** The newest chapter opened (its sendoff starts the next descent) */
export function latestChapter(meta) {
  const open = CHAPTERS.filter((c) => meta.chapters.includes(c.id));
  return open[open.length - 1] || CHAPTERS[0];
}

/** A memory found; true when it is new */
export function remember(meta, id) {
  if (!MEMORIES[id] || meta.memories.includes(id)) return false;
  meta.memories.push(id);
  return true;
}

export function score(run) {
  return run.stats.floors * 5 + run.stats.slain * 2 + run.stats.elites * 15 + run.stats.bosses * 60 + (run.gloom || 0) * 25;
}

/** The descent ended: 'relit' (won) or 'fell' */
export function endDescent(meta, run, result) {
  meta.runs++;
  if (result === 'relit') {
    meta.wins++;
    meta.gloomUnlocked = Math.min(MAX_GLOOM, Math.max(meta.gloomUnlocked, (run.gloom || 0) + 1));
    reach(meta, 'win');
  } else meta.deaths++;
  reach(meta, 'ended');
  meta.slain += run.stats.slain;
  const s = score(run);
  const deeper = run.act > meta.best.act || (run.act === meta.best.act && run.floor > meta.best.floor);
  if (deeper) { meta.best.act = run.act; meta.best.floor = run.floor; }
  meta.best.score = Math.max(meta.best.score || 0, s);
  meta.history.unshift({ at: new Date().toISOString(), result, act: run.act, floor: run.floor, gloom: run.gloom || 0, score: s, slain: run.stats.slain, by: run.killedBy || null });
  meta.history = meta.history.slice(0, 12);
}
