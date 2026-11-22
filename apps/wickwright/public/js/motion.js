// Motion is on unless the account turned it off (html[data-motion="off"], AkulavBox's setting) or the
// system asks for less (prefers-reduced-motion). Then nothing moves on its own: the backdrop is drawn
// once, particles and shakes are skipped, and one-off animations take no time.
const reduce = window.matchMedia('(prefers-reduced-motion: reduce)');

export const motionOn = () => document.documentElement.dataset.motion !== 'off' && !reduce.matches;

/** Wait, unless motion is off */
export const wait = (ms) => (motionOn() && ms > 0 ? new Promise((r) => setTimeout(r, ms)) : Promise.resolve());

/** Element.animate, finished at once when motion is off */
export function animate(el, frames, opts) {
  if (!el || !motionOn()) return Promise.resolve();
  try { return el.animate(frames, opts).finished.catch(() => {}); } catch (e) { return Promise.resolve(); }
}

const listeners = new Set();
export const onMotionChange = (fn) => listeners.add(fn);
const fire = () => listeners.forEach((fn) => fn(motionOn()));
reduce.addEventListener?.('change', fire);
new MutationObserver(fire).observe(document.documentElement, { attributes: true, attributeFilter: ['data-motion'] });
