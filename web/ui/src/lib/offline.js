// offline.js — registers the service worker (public/sw.js) on the built site, so the page opens with no network and
// can be installed, and brings a new version in (`watch`, tested by web/test_sw.mjs). A version that arrives while
// the page is open waits until the page says so: `onUpdate(reload)` is called when it is ready (`reload()` makes it
// take over, then loads the page again), and when another tab made it take over (this tab is then an old page on
// new files: `reload()` loads it again). A version already there when the page loads — it was reloaded, or opened
// again — takes over at once, and the page loads once more on it: nothing to click. The dev server registers nothing.
export function offline(onUpdate) {
  const sw = globalThis.navigator?.serviceWorker;
  if (!import.meta.env.PROD || !sw) return;
  watch(sw, onUpdate);
}

// `sw`: the page's ServiceWorkerContainer; `reload`: loads the page again; `patience` (ms): how long a version told
// to take over at the page's start may take before the page offers it instead
export function watch(sw, onUpdate, reload = () => location.reload(), patience = 3000) {
  const had = !!sw.controller; // false on the very first visit, when the worker takes the page without a reload
  let asked = false, changed = false;
  const take = (w) => { asked = true; w.postMessage('update'); };
  const ready = (w) => onUpdate(() => take(w));
  sw.register('sw.js').then((reg) => {
    // downloaded during an earlier visit: this load is the reload, and the page has nothing to lose yet
    if (reg.waiting && sw.controller) {
      const w = reg.waiting;
      take(w);
      setTimeout(() => { if (!changed) ready(w); }, patience);
    }
    reg.addEventListener('updatefound', () => {
      const w = reg.installing;
      w?.addEventListener('statechange', () => { if (w.state === 'installed' && sw.controller) ready(w); });
    });
  }).catch(() => { /* no service worker here (a private window, a file:// page): the page works as before */ });
  sw.addEventListener('controllerchange', () => {
    changed = true;
    if (asked) reload();
    else if (had) onUpdate(() => reload());
  });
}
