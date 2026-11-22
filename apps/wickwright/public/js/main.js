// Wickwright's page: loads the saves, shows the right screen, turns clicks into moves of the engine,
// and saves after every step (the descent and the progress, each with its version: see api.js).
import { loadState, putSave, deleteRun } from './api.js';
import { initBackdrop, setScene } from './gfx/backdrop.js';
import { initFx } from './gfx/fx.js';
import { loadMeta, reach, markRead } from './engine/meta.js';
import * as R from './engine/run.js';
import { drinkTincture } from './engine/combat.js';
import { MAX_GLOOM } from './data/story.js';
import { hudHtml } from './ui/hud.js';
import { mapHtml, focusMap } from './ui/map-view.js';
import { mountCombat, unmountCombat, useTinctureInFight, relayout } from './ui/combat-view.js';
import * as S from './ui/screens.js';
import { $, initTips, hideTip, toast } from './ui/dom.js';
import { motionOn } from './motion.js';

const state = { run: null, meta: null, runRev: 0, metaRev: 0, view: 'title', gloom: 0, overlay: null, journalTab: 'story', stopped: false };
const app = document.getElementById('app');

// ---------- saving ----------

function saver(key) {
  let timer = 0;
  let busy = false;
  let again = false;
  const data = () => {
    if (key === 'meta') return state.meta;
    const r = state.run;
    return r.combat ? { ...r, combat: { ...r.combat, fx: [] } } : r;
  };
  async function flush({ keepalive = false } = {}) {
    clearTimeout(timer); timer = 0;
    if (state.stopped || (key === 'run' && !state.run)) return;
    if (busy) { again = true; return; }
    busy = true;
    try {
      const res = await putSave(key, key === 'run' ? state.runRev : state.metaRev, data(), { keepalive });
      if (key === 'run') state.runRev = res.rev; else state.metaRev = res.rev;
    } catch (e) {
      if (e.status === 409) conflict();
      else if (e.status !== 401) toast(`Couldn’t save: ${e.message}`, 'warn');
    }
    busy = false;
    if (again) { again = false; flush(); }
  }
  return { soon: () => { clearTimeout(timer); timer = setTimeout(flush, 300); }, flush, pending: () => !!timer };
}
const runSave = saver('run');
const metaSave = saver('meta');
const saveAll = () => { runSave.soon(); metaSave.soon(); };

window.addEventListener('pagehide', () => {
  if (runSave.pending()) runSave.flush({ keepalive: true });
  if (metaSave.pending()) metaSave.flush({ keepalive: true });
});

function conflict() {
  if (state.stopped) return;
  state.stopped = true;
  openOverlay(S.overlayHtml('Played on elsewhere', `<p class="prose">This game moved on in another tab or on another device. Reload to carry on from there.</p><div class="row-center"><button class="btn primary" data-act="reload"><span>Reload</span></button></div>`, { closable: false }));
}

// ---------- drawing ----------

function openOverlay(html) {
  closeOverlay();
  const host = document.getElementById('overlay-host');
  host.innerHTML = html;
  state.overlay = host.firstElementChild;
  state.overlay.querySelector('button, [tabindex]')?.focus({ preventScroll: true });
}
function closeOverlay() {
  document.getElementById('overlay-host').innerHTML = '';
  state.overlay = null;
}

function render() {
  hideTip();
  if (state.view !== 'run' || state.run?.screen !== 'combat') unmountCombat();
  const run = state.run;
  if (state.view === 'story') {
    setScene('title', { darker: 0.35 });
    app.innerHTML = S.storyHtml(state.meta);
    return;
  }
  if (state.view === 'title' || !run) {
    setScene('title');
    app.innerHTML = S.titleHtml(state.meta, !!run && run.screen !== 'over', state.gloom);
    return;
  }
  setScene(run.act, { darker: run.screen === 'combat' ? 0 : run.screen === 'map' ? 0.25 : 0.4, seed: run.seed + run.act });
  const hud = hudHtml(run);
  if (run.screen === 'combat') {
    app.innerHTML = `${hud}<div id="fight"></div>`;
    mountCombat(document.getElementById('fight'), run, {
      onChange: () => runSave.soon(),
      onOver: () => setTimeout(endFight, motionOn() ? 350 : 0),
      onHud: refreshHud,
      showPile: (pile) => openOverlay(S.overlayHtml({ draw: 'Draw pile', discard: 'Discard pile', burnt: 'Burnt' }[pile], S.deckBody(run.combat[pile], { run, empty: 'Empty.' }), { wide: true })),
    });
  } else {
    const keep = app.querySelector('.screen')?.scrollTop || 0;
    const same = app.dataset.screen === run.screen;
    const body = {
      map: () => mapHtml(run), reward: () => S.rewardHtml(run), event: () => S.eventHtml(run, state.meta), hearth: () => S.hearthHtml(run),
      shop: () => S.shopHtml(run), cache: () => S.cacheHtml(run), act: () => S.actHtml(run), over: () => S.overHtml(run, state.meta),
    }[run.screen]?.() || '';
    app.innerHTML = hud + body;
    if (run.screen === 'map') focusMap(run);
    if (same) { const sc = app.querySelector('.screen'); if (sc) sc.scrollTop = keep; app.querySelectorAll('.rise').forEach((el) => el.classList.remove('rise')); }
  }
  app.dataset.screen = run.screen;
  if (run.queue?.length && !state.stopped) openOverlay(S.choiceOverlay(run));
  else if (state.overlay?.querySelector('[data-act="pick"], [data-act="choose-card"]')) closeOverlay();
}

function refreshHud(hp) {
  const el = app.querySelector('.hud');
  if (!el || !state.run) return;
  el.outerHTML = hudHtml(state.run);
  if (hp !== undefined) { const b = app.querySelector('[data-hud="hp"] b'); if (b) b.textContent = hp; }
}

function endFight() {
  const run = state.run;
  if (!run?.combat?.over) return;
  R.finishCombat(run, state.meta);
  saveAll();
  render();
}

// ---------- moves ----------

const did = (res) => {
  if (res?.error) { toast(res.error); return false; }
  saveAll();
  render();
  return true;
};

async function startDescent() {
  markRead(state.meta);
  state.meta.lastGloom = state.gloom;
  state.run = R.newRun(state.meta, { gloom: state.gloom });
  state.view = 'run';
  await metaSave.flush();
  await runSave.flush();
  render();
}

async function backToWorkshop() {
  const rev = state.runRev;
  state.run = null;
  state.runRev = 0;
  state.view = 'title';
  render();
  try { await deleteRun(rev); } catch (e) { if (e.status === 409) conflict(); }
}

const ACTIONS = {
  reload: () => location.reload(),
  continue: () => { state.view = 'run'; render(); },
  new: () => {
    if (state.run && state.run.screen !== 'over') {
      openOverlay(S.overlayHtml('A new descent?', '<p class="prose">Your descent in progress will end here, as if you fell.</p><div class="row-center"><button class="btn danger" data-act="confirm-new"><span>End it and begin again</span></button></div>'));
      return;
    }
    state.view = 'story'; render();
  },
  'confirm-new': () => {
    closeOverlay();
    R.abandon(state.run, state.meta);
    state.run = null;
    metaSave.flush();
    deleteRun(state.runRev).catch(() => {});
    state.runRev = 0;
    state.view = 'story';
    render();
  },
  descend: () => startDescent(),
  journal: () => openOverlay(S.journalOverlay(state.meta, state.journalTab)),
  'journal-tab': (el) => { state.journalTab = el.dataset.tab; openOverlay(S.journalOverlay(state.meta, state.journalTab)); },
  howto: () => openOverlay(S.howtoOverlay()),
  menu: () => openOverlay(S.menuOverlay(state.run)),
  close: () => closeOverlay(),
  'to-title': () => { closeOverlay(); runSave.flush(); state.view = 'title'; render(); },
  abandon: () => openOverlay(S.overlayHtml('Give up?', '<p class="prose">The descent ends here, as if you fell.</p><div class="row-center"><button class="btn danger" data-act="confirm-abandon"><span>Give up the descent</span></button></div>')),
  'confirm-abandon': () => { closeOverlay(); did(R.abandon(state.run, state.meta)); },
  deck: () => openOverlay(S.overlayHtml(`Your deck (${state.run.deck.length})`, S.deckBody(state.run.deck), { wide: true })),
  go: (el) => did(R.enterNode(state.run, state.meta, el.dataset.id)),
  take: (el) => did(R.takeReward(state.run, el.dataset.what, Number(el.dataset.i || 0))),
  'leave-reward': () => did(R.leaveReward(state.run, state.meta)),
  choose: (el) => did(R.chooseEvent(state.run, state.meta, Number(el.dataset.i))),
  leave: () => did(R.leaveStop(state.run)),
  'leave-hearth': () => { state.run.hearth.done = { skipped: true }; did(R.leaveStop(state.run)); },
  rest: () => did(R.rest(state.run)),
  temper: () => openOverlay(S.temperOverlay(state.run)),
  'temper-card': (el) => { closeOverlay(); did(R.temper(state.run, el.dataset.uid)); },
  buy: (el) => did(R.buy(state.run, el.dataset.what, Number(el.dataset.i))),
  'shop-remove': () => did(R.shopRemove(state.run)),
  pick: (el) => { closeOverlay(); did(R.resolveChoice(state.run, Number(el.dataset.i))); },
  'pick-skip': () => { closeOverlay(); did(R.resolveChoice(state.run, null)); },
  'choose-card': (el) => { closeOverlay(); did(R.resolveChoice(state.run, el.dataset.uid)); },
  'act-continue': () => did(R.continueFromAct(state.run)),
  home: () => backToWorkshop(),
  tincture: async (el) => {
    const slot = Number(el.dataset.slot);
    const run = state.run;
    if (run.screen === 'combat' && run.combat && !run.combat.over) { await useTinctureInFight(slot); refreshHud(); return; }
    did(drinkTincture(run, slot));
  },
};

function onAct(el) {
  const act = el.dataset.act;
  if (act === 'end-turn' || !ACTIONS[act]) return;
  if (state.stopped && act !== 'reload') return;
  ACTIONS[act](el);
}

document.addEventListener('click', (e) => {
  const el = e.target.closest('[data-act]');
  if (el && !el.disabled && !el.hasAttribute('disabled')) { onAct(el); return; }
  // a click on the dark around a dialog closes it
  if (e.target.classList?.contains('overlay') && state.overlay?.querySelector('[data-act="close"]')) closeOverlay();
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && state.overlay?.querySelector('[data-act="close"]')) { closeOverlay(); return; }
  if ((e.key === 'Enter' || e.key === ' ') && e.target.matches?.('[role="button"][data-act]')) { e.preventDefault(); onAct(e.target); }
});
document.addEventListener('change', (e) => {
  if (e.target.matches('[data-gloom]')) state.gloom = Math.max(0, Math.min(MAX_GLOOM, Number(e.target.value) || 0));
});
let resizeTimer = 0;
window.addEventListener('resize', () => {
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => { if (state.run?.screen === 'map' && state.view === 'run') render(); else relayout(); }, 150);
});

// ---------- start ----------

async function boot() {
  initTips();
  initBackdrop(document.getElementById('backdrop'));
  initFx(document.getElementById('fx'));
  let s;
  try { s = await loadState(); } catch (e) {
    if (e.status === 401) return;
    app.innerHTML = `<section class="screen title-screen"><div class="panel center"><h2>The lantern won’t light</h2><p class="prose">${e.message}</p><button class="btn primary" data-act="reload"><span>Try again</span></button></div></section>`;
    return;
  }
  state.meta = loadMeta(s.meta);
  state.metaRev = s.meta_rev;
  state.runRev = s.run_rev;
  state.run = s.run && s.run.v === 1 && s.run.map ? s.run : null;
  state.gloom = Math.min(state.meta.gloomUnlocked, state.meta.lastGloom || 0);
  if (!s.meta) { reach(state.meta, 'first'); metaSave.flush(); }
  // a finished descent stays on its last screen until the player leaves it
  state.view = state.run && state.run.screen === 'over' ? 'run' : 'title';
  render();
}

boot();
