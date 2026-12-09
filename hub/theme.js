// Every app is dark (the light theme went in 10.0): <script src="/hub/theme.js"></script> in the
// <head>, before the page paints. Sets <html data-theme="dark"> and, for Tailwind's dark: variant, the
// "dark" class, which the apps' styles still key on.
(function () {
  document.documentElement.dataset.theme = 'dark';
  document.documentElement.classList.add('dark');
  // the choice older versions saved, no longer read
  try { localStorage.removeItem('akulavTheme'); } catch (e) { /* storage unavailable */ }
})();

// The backdrop every page shares, behind its content: a soft wash of the app's colour at the top and
// of teal at the bottom, and a faint dot grid that fades out down the page. Painted once and left
// still: no animation and no pointer tracking, so an open tab costs the GPU nothing after it loads.
(function () {
  var path = location.pathname;
  var ACCENT = { '/box': '232 163 61', '/docs': '59 130 246', '/budget': '27 175 122', '/tasks': '139 92 246' };
  var accent = '232 163 61';
  for (var p in ACCENT) if (path.indexOf(p) === 0) accent = ACCENT[p];

  var css =
    '.akb-backdrop{position:fixed;inset:0;z-index:-1;pointer-events:none;--a:' + accent + ';--t:95 179 161;--o:1;' +
      'background:radial-gradient(70vmax 70vmax at 8% -18%,rgb(var(--a)/calc(.15*var(--o))),transparent 62%),' +
      'radial-gradient(60vmax 60vmax at 100% 112%,rgb(var(--t)/calc(.10*var(--o))),transparent 62%)}' +
    '.akb-backdrop::after{content:"";position:absolute;inset:0;opacity:calc(.5*var(--o));' +
      'background-image:radial-gradient(rgb(var(--fg-dot,255 255 255)/.09) 1px,transparent 1.4px);background-size:24px 24px;' +
      '-webkit-mask-image:radial-gradient(120% 70% at 50% 0%,#000 10%,transparent 70%);mask-image:radial-gradient(120% 70% at 50% 0%,#000 10%,transparent 70%)}' +
    '@media print{.akb-backdrop{display:none}}';
  var style = document.createElement('style');
  style.textContent = css;
  document.head.appendChild(style);

  function mount() {
    if (document.querySelector('.akb-backdrop')) return;
    var bd = document.createElement('div');
    bd.className = 'akb-backdrop';
    bd.setAttribute('aria-hidden', 'true');
    document.body.insertBefore(bd, document.body.firstChild);
  }
  if (document.body) mount(); else document.addEventListener('DOMContentLoaded', mount);
})();
