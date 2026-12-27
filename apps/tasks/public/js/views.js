// The views: smart ones (Inbox, Today, Upcoming, Flagged, All, Completed), one per list, one per
// group of lists, one per tag, and search. Each says which open tasks it shows and what a task added there gets.
import { computed } from 'vue';
import { store, listById } from './store.js';

export const SMART = [
  { id: 'inbox', name: 'Inbox', icon: 'inbox', color: '#3b82f6' },
  { id: 'today', name: 'Today', icon: 'sun', color: '#e7a727' },
  { id: 'upcoming', name: 'Upcoming', icon: 'calendar-days', color: '#f97316' },
  { id: 'flagged', name: 'Flagged', icon: 'flag', color: '#e5484d' },
  { id: 'all', name: 'All tasks', icon: 'layers', color: '#64748b' },
  { id: 'done', name: 'Completed', icon: 'circle-check', color: '#22a06b' },
];

const FILTERS = {
  inbox: (t) => t.listId === null,
  today: (t) => t.dueDate && t.dueDate <= store.today,
  upcoming: (t) => t.dueDate && t.dueDate >= store.today,
  flagged: (t) => t.flagged,
  all: () => true,
};

/** Open and done tasks of some lists together, as the server counts them */
export const totalsOf = (lists) => lists.reduce((n, l) => ({ open: n.open + l.open, done: n.done + l.done }), { open: 0, done: 0 });

/** The lists in sections: the ones in no group first, then each group with its own */
export const sections = computed(() => [null, ...store.groups].map((group) => {
  const lists = store.lists.filter((l) => l.groupId === (group?.id ?? null));
  return { key: group?.id ?? 'none', group, lists, totals: totalsOf(lists) };
}));

/** What a path shows: { kind, key, title, icon, color, filter, defaults, totals?, list?, group? } */
export function viewOf(path, query) {
  const [, a, b] = path.split('/');
  if (a === 'list' && b) {
    const list = listById(Number(b));
    if (list) return { kind: 'list', key: `list:${list.id}`, title: list.name, icon: list.icon, color: list.color, list, totals: totalsOf([list]), filter: (t) => t.listId === list.id, defaults: { listId: list.id } };
  }
  if (a === 'group' && b) {
    const group = store.groups.find((g) => g.id === Number(b));
    if (group) {
      const lists = store.lists.filter((l) => l.groupId === group.id);
      const ids = new Set(lists.map((l) => l.id));
      // a task added here goes to the group's first list, so it stays in sight
      return { kind: 'group', key: `group:${group.id}`, title: group.name, icon: 'folder', color: '#8b5cf6', group, totals: totalsOf(lists), filter: (t) => ids.has(t.listId), defaults: lists.length ? { listId: lists[0].id } : {} };
    }
  }
  if (a === 'tag' && b) {
    const tag = decodeURIComponent(b);
    return { kind: 'tag', key: `tag:${tag.toLowerCase()}`, title: `#${tag}`, icon: 'hash', color: '#8b5cf6', tag, filter: (t) => t.tags.some((x) => x.toLowerCase() === tag.toLowerCase()), defaults: { tags: [tag] } };
  }
  if (a === 'search') {
    const q = (query.get('q') || '').trim().toLowerCase();
    const words = q.split(/\s+/).filter(Boolean);
    const hay = (t) => `${t.title} ${t.notes} ${t.tags.map((x) => `#${x}`).join(' ')} ${t.checklist.map((i) => i.text).join(' ')}`.toLowerCase();
    return { kind: 'search', key: 'search', title: q ? `“${query.get('q')}”` : 'Search', icon: 'search', color: '#64748b', q, filter: (t) => words.every((w) => hay(t).includes(w)), defaults: {} };
  }
  const smart = SMART.find((s) => s.id === a) || SMART.find((s) => s.id === store.prefs.startView) || SMART[1];
  const defaults = smart.id === 'today' ? { dueDate: store.today } : smart.id === 'flagged' ? { flagged: true } : {};
  return { kind: 'smart', key: smart.id, title: smart.name, icon: smart.icon, color: smart.color, filter: FILTERS[smart.id] || (() => false), defaults };
}

/* ───────────── sorting ───────────── */
const byPosition = (a, b) => a.position - b.position || b.id - a.id;
const byDue = (a, b) => (a.dueDate || '9999') .localeCompare(b.dueDate || '9999') || (a.dueTime || '99').localeCompare(b.dueTime || '99') || b.priority - a.priority || byPosition(a, b);
export const SORTS = {
  manual: { label: 'Manual (drag to order)', fn: byPosition },
  due: { label: 'Due date', fn: byDue },
  priority: { label: 'Priority', fn: (a, b) => b.priority - a.priority || byDue(a, b) },
  title: { label: 'Title', fn: (a, b) => a.title.localeCompare(b.title, undefined, { sensitivity: 'base' }) || byPosition(a, b) },
  created: { label: 'Newest first', fn: (a, b) => (b.createdAt || '').localeCompare(a.createdAt || '') || b.id - a.id },
};
export const sortTasks = (tasks, sort) => [...tasks].sort((SORTS[sort] || SORTS.manual).fn);

/* ───────────── counts for the sidebar ───────────── */
export const counts = computed(() => {
  const c = { inbox: 0, today: 0, overdue: 0, upcoming: 0, flagged: 0, all: store.tasks.length, done: store.done.total };
  for (const t of store.tasks) {
    if (t.listId === null) c.inbox++;
    if (t.dueDate && t.dueDate <= store.today) c.today++;
    if (t.dueDate && t.dueDate < store.today) c.overdue++;
    if (t.dueDate && t.dueDate >= store.today) c.upcoming++;
    if (t.flagged) c.flagged++;
  }
  return c;
});

export const tagCounts = computed(() => {
  const m = new Map();
  for (const t of store.tasks) for (const tag of t.tags) {
    const k = tag.toLowerCase();
    const e = m.get(k) || { name: tag, count: 0 };
    e.count++;
    m.set(k, e);
  }
  return [...m.values()].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
});

/** Tasks done today (for Today's progress ring) */
export const doneToday = computed(() => store.done.items.filter((t) => t.completedAt && localDay(t.completedAt) === store.today).length);
const localDay = (utc) => {
  const d = new Date(`${utc.replace(' ', 'T')}Z`);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
};
export { localDay };
