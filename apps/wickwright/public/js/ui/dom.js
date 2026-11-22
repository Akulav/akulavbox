// Small helpers for the page: escaping, one tooltip for everything (data-tip, on hover or a long
// press), and toasts.
export const $ = (sel, root = document) => root.querySelector(sel);
export const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];
export const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

let tip;
let tipFor = null;
let pressTimer = 0;

/** Tooltips: any element with data-tip (text, may hold simple HTML we wrote) gets one */
export function initTips() {
  tip = document.createElement('div');
  tip.className = 'tip';
  tip.setAttribute('role', 'tooltip');
  tip.hidden = true;
  document.body.appendChild(tip);
  document.addEventListener('pointerover', (e) => {
    if (e.pointerType === 'touch') return;
    const el = e.target.closest?.('[data-tip]');
    if (el && el !== tipFor) showTip(el);
    else if (!el) hideTip();
  });
  document.addEventListener('pointerdown', (e) => {
    hideTip();
    const el = e.target.closest?.('[data-tip]');
    if (e.pointerType !== 'touch' || !el) return;
    clearTimeout(pressTimer);
    pressTimer = setTimeout(() => showTip(el), 420);
  });
  for (const ev of ['pointerup', 'pointercancel', 'scroll']) document.addEventListener(ev, () => clearTimeout(pressTimer), true);
  document.addEventListener('focusin', (e) => { const el = e.target.closest?.('[data-tip]'); if (el) showTip(el); });
  document.addEventListener('focusout', hideTip);
}

export function showTip(el) {
  tipFor = el;
  tip.innerHTML = el.dataset.tip;
  tip.hidden = false;
  const r = el.getBoundingClientRect();
  const t = tip.getBoundingClientRect();
  let x = r.left + r.width / 2 - t.width / 2;
  let y = r.top - t.height - 8;
  if (y < 6) y = r.bottom + 8;
  x = Math.max(6, Math.min(window.innerWidth - t.width - 6, x));
  y = Math.max(6, Math.min(window.innerHeight - t.height - 6, y));
  tip.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`;
}

export function hideTip() { if (tip) { tip.hidden = true; tipFor = null; } }

let toastTimer = 0;
export function toast(text, kind = '') {
  let el = $('#toast');
  if (!el) { el = document.createElement('div'); el.id = 'toast'; el.setAttribute('role', 'status'); document.body.appendChild(el); }
  el.textContent = text;
  el.className = `toast show ${kind}`;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.className = 'toast'; }, 2600);
}
