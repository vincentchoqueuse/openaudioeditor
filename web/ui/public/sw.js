// sw.js — the service worker: once the page has been opened, it opens again with no network (and can be installed
// as an app). The build writes into BUILD every file of the site and a version made from their contents
// (vite.config.js `offline`); they are all fetched into one cache named after that version, and the page is then
// served from it alone, so a visit never mixes two versions (the workers and the .wasm keep their names from one
// build to the next). A new build is a new sw.js: it fills its own cache and waits; the page offers to reload
// (lib/offline.js), which makes it take over and removes the old cache. Not registered by the dev server.
const BUILD = { version: 'dev', files: [] };
const CACHE = `oaeditor-${BUILD.version}`;
const FILES = new Set(BUILD.files);
const scope = self.registration.scope;

self.addEventListener('install', (e) => {
  // past the browser's own HTTP cache: the files of this build, not what a server said could be kept ten minutes
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(BUILD.files.map((f) => new Request(f, { cache: 'reload' })))));
});

self.addEventListener('activate', (e) => {
  e.waitUntil((async () => {
    for (const k of await caches.keys()) if (k.startsWith('oaeditor-') && k !== CACHE) await caches.delete(k);
    await self.clients.claim();
  })());
});

// the page's Reload on "A new version is ready"
self.addEventListener('message', (e) => { if (e.data === 'update') self.skipWaiting(); });

self.addEventListener('fetch', (e) => {
  const req = e.request;
  if (req.method !== 'GET' || !req.url.startsWith(scope)) return;
  const path = req.url.slice(scope.length).split(/[?#]/)[0] || 'index.html';
  if (!FILES.has(path)) return; // not a file of the site: the network's
  e.respondWith(caches.open(CACHE).then((c) => c.match(path)).then((r) => r ?? fetch(req)));
});
