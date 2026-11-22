// One act's map: a descent of ROWS floors across LANES lanes, top to bottom, then the boss.
// Six paths are walked down from the top; where they meet they share stops, and they never cross
// (a crossing step goes straight instead), so the drawn map reads cleanly.
import { int, next, weighted, pick } from '../rng.js';

export const ROWS = 12;
export const LANES = 7;
const PATHS = 6;
export const CACHE_ROW = 6;

export const NODE_TYPES = {
  fight: { name: 'Fight', hint: 'Foes of this depth.' },
  elite: { name: 'Elite', hint: 'A dangerous foe, guarding a trinket.' },
  event: { name: 'Unknown', hint: 'Something waits here.' },
  hearth: { name: 'Hearth', hint: 'Rest, or temper a card.' },
  shop: { name: 'Peddler', hint: 'Buy cards, trinkets and tinctures.' },
  cache: { name: 'Cache', hint: 'Something left behind.' },
  boss: { name: 'Boss', hint: 'What rules this depth.' },
};

export function generateMap(rng, act) {
  const nodes = {};
  const at = (row, lane) => nodes[`${row}-${lane}`];
  const add = (row, lane) => {
    const id = `${row}-${lane}`;
    if (!nodes[id]) nodes[id] = { id, row, lane, type: null, next: [], dx: Math.round((next(rng) - 0.5) * 30), dy: Math.round((next(rng) - 0.5) * 16) };
    return nodes[id];
  };
  const edges = new Set();
  const starts = [];
  for (let p = 0; p < PATHS; p++) {
    let lane = p < 2 ? [1, 5][p] : int(rng, 0, LANES - 1); // two paths far apart: always a real choice
    starts.push(lane);
    add(0, lane);
    for (let row = 0; row < ROWS - 1; row++) {
      let to = Math.max(0, Math.min(LANES - 1, lane + int(rng, -1, 1)));
      // no crossing: an edge from lane±1 to the opposite side
      const d = to - lane;
      if (d !== 0 && edges.has(`${row}:${lane + d}>${lane}`)) to = lane;
      edges.add(`${row}:${lane}>${to}`);
      const a = at(row, lane);
      const b = add(row + 1, to);
      if (!a.next.includes(b.id)) a.next.push(b.id);
      lane = to;
    }
  }
  // the boss, below every last stop
  const boss = { id: 'boss', row: ROWS, lane: (LANES - 1) / 2, type: 'boss', next: [], dx: 0, dy: 0 };
  nodes.boss = boss;
  for (const n of Object.values(nodes)) if (n.row === ROWS - 1) n.next = ['boss'];

  // what each stop is, row by row, never two of the same special stop in a row
  const parents = {};
  for (const n of Object.values(nodes)) for (const id of n.next) (parents[id] = parents[id] || []).push(n);
  const rows = [...Array(ROWS).keys()];
  for (const row of rows) {
    for (const n of Object.values(nodes).filter((x) => x.row === row)) {
      if (row === 0) { n.type = 'fight'; continue; }
      if (row === CACHE_ROW) { n.type = 'cache'; continue; }
      if (row === ROWS - 1) { n.type = 'hearth'; continue; }
      const before = new Set((parents[n.id] || []).map((p) => p.type));
      const options = [['fight', 46], ['event', 22]];
      if (row >= 4) options.push(['elite', act === 1 ? 8 : 11]);
      if (row >= 3 && row !== ROWS - 2) options.push(['hearth', 12]);
      if (row >= 2) options.push(['shop', 7]);
      const allowed = options.filter(([t]) => t === 'fight' || t === 'event' || !before.has(t));
      n.type = weighted(rng, allowed);
    }
  }
  // at least one elite and one shop on the map, so every map offers them
  for (const t of ['elite', 'shop']) {
    if (Object.values(nodes).some((n) => n.type === t)) continue;
    const spots = Object.values(nodes).filter((n) => n.type === 'fight' && n.row >= 4 && n.row < ROWS - 2);
    if (spots.length) pick(rng, spots).type = t;
  }
  return { act, nodes, starts: Object.values(nodes).filter((n) => n.row === 0).map((n) => n.id) };
}

/** The stops Maren can go to next: the top row at the start, then the stops below her */
export function reachable(map, pos) {
  if (!pos) return map.starts;
  return map.nodes[pos]?.next || [];
}
