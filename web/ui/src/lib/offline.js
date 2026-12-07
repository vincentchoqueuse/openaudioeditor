// offline.js — registers the service worker (public/sw.js) on the built site, so the page opens with no network and
// can be installed. A new version waits until the page says so: `onUpdate(reload)` is called when one is ready
// (`reload()` makes it take over, then loads the page again), and when another tab made it take over (this tab is
// then an old page on new files: `reload()` loads it again). The dev server registers nothing.
export function offline(onUpdate) {
  const sw = globalThis.navigator?.serviceWorker;
  if (!import.meta.env.PROD || !sw) return;
  const had = !!sw.controller; // false on the very first visit, when the worker takes the page without a reload
  let asked = false;
  const ready = (w) => onUpdate(() => { asked = true; w.postMessage('update'); });
  sw.register('sw.js').then((reg) => {
    if (reg.waiting && sw.controller) ready(reg.waiting);
    reg.addEventListener('updatefound', () => {
      const w = reg.installing;
      w?.addEventListener('statechange', () => { if (w.state === 'installed' && sw.controller) ready(w); });
    });
  }).catch(() => { /* no service worker here (a private window, a file:// page): the page works as before */ });
  sw.addEventListener('controllerchange', () => {
    if (asked) location.reload();
    else if (had) onUpdate(() => location.reload());
  });
}
