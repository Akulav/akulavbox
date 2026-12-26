import { reactive, onUnmounted } from 'vue';
import { api } from './api.js';

/** Statuses of a job that isn't finished */
export const ACTIVE = ['queued', 'probing', 'downloading', 'encode_wait', 'converting', 'processing'];
const VIDEO_JOB = /^akulavbox:video\/([\w-]+)(\?trash=1)?$/;

/**
 * Follows "Convert to songs" from the Videos page. The jobs belong to Music's queue on the server, so they
 * go on without this page; `resume` picks up the ones still running when it opens again.
 *
 *   const songs = useSongJobs({ onTrashed(videoIds), onEnd({ done, failed, trashed }) });
 *   songs.follow(jobIds);   songs.total / songs.done / songs.failed / songs.progress are reactive
 */
export function useSongJobs({ onTrashed, onEnd }) {
  const s = reactive({ total: 0, done: 0, failed: 0, progress: 0, follow, resume });
  const waiting = new Set();
  let trashed = 0, timer = null, alive = true;

  function reset() { waiting.clear(); trashed = 0; Object.assign(s, { total: 0, done: 0, failed: 0, progress: 0 }); }
  function follow(ids) {
    for (const id of ids) if (!waiting.has(id)) { waiting.add(id); s.total++; }
    schedule(600);
  }
  async function resume() {
    const jobs = await api('/api/downloads?kind=audio').catch(() => []);
    if (alive) follow(jobs.filter(j => ACTIVE.includes(j.status) && VIDEO_JOB.test(j.url)).map(j => j.id));
  }
  function schedule(ms) {
    clearTimeout(timer);
    if (alive && waiting.size) timer = setTimeout(check, ms ?? (document.hidden ? 10000 : Math.min(6000, 1500 + waiting.size * 5)));
  }
  async function check() {
    let jobs;
    try { jobs = await api('/api/downloads?kind=audio'); } catch (e) { return schedule(5000); }
    if (!alive) return;
    const by = new Map(jobs.map(j => [j.id, j]));
    const gone = new Set();
    let running = 0;
    for (const id of [...waiting]) {
      const j = by.get(id);
      if (j && ACTIVE.includes(j.status)) { running += j.progress || 0; continue; }
      waiting.delete(id);
      if (j && j.status === 'error') { s.failed++; continue; }
      if (j && j.status === 'cancelled') { s.total--; continue; }
      s.done++; // finished, or finished and already off the end of the list
      const m = j && VIDEO_JOB.exec(j.url);
      if (m && m[2] && /in the trash/.test(j.error || '')) gone.add(m[1]);
    }
    trashed += gone.size;
    s.progress = s.total ? (s.done + s.failed + running) / s.total : 0;
    if (gone.size) onTrashed(gone);
    if (waiting.size) return schedule();
    const end = { done: s.done, failed: s.failed, trashed };
    reset();
    onEnd(end);
  }
  onUnmounted(() => { alive = false; clearTimeout(timer); });
  return s;
}
