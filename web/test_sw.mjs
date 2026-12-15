// test_sw.mjs — the service worker (ui/public/sw.js) run under Node with a cache storage in memory: a build's files
// are all fetched at install (past the HTTP cache), the page and its files are then answered from the cache alone,
// what is not a file of the site is left to the network, and a new build removes the old one's cache. Then the
// page's side (ui/src/lib/offline.js `watch`) on a registration made by hand: a new build offered, or taken.
//   node web/test_sw.mjs
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';
import assert from 'node:assert/strict';

const SCOPE = 'https://example.test/app/';
const source = readFileSync(fileURLToPath(new URL('./ui/public/sw.js', import.meta.url)), 'utf8');
const BLANK = "const BUILD = { version: 'dev', files: [] };";
assert.ok(source.includes(BLANK), 'the line the build fills in (vite.config.js `offline`) is there');

const store = new Map(); // cache name → Map(url → body): the browser's, shared by the builds
const caches = {
  open: async (name) => {
    if (!store.has(name)) store.set(name, new Map());
    const c = store.get(name);
    return {
      addAll: async (reqs) => { for (const r of reqs) { assert.equal(r.cache, 'reload'); c.set(new URL(r.url, SCOPE).href, `body of ${r.url}`); } },
      match: async (path) => c.get(new URL(path, SCOPE).href),
    };
  },
  keys: async () => [...store.keys()],
  delete: async (name) => store.delete(name),
};

// a build of the site: its worker, with the events it listens to
function build(version, files) {
  const on = {}, asked = [];
  const self = {
    registration: { scope: SCOPE },
    addEventListener: (type, f) => { on[type] = f; },
    clients: { claim: async () => { asked.push('claim'); } },
    skipWaiting: () => { asked.push('skipWaiting'); },
  };
  class Request { constructor(url, init = {}) { this.url = url; this.cache = init.cache; } }
  const fetch = async (req) => `network: ${req.url}`;
  vm.runInNewContext(source.replace(BLANK, `const BUILD = ${JSON.stringify({ version, files })};`), { self, caches, Request, fetch, URL });
  const settle = async (type, ev = {}) => { let p; on[type]({ ...ev, waitUntil: (x) => { p = x; } }); await p; };
  // what a request gets: the worker's answer, or undefined when it leaves it to the network
  const get = async (url, method = 'GET') => { let r; on.fetch({ request: { url, method }, respondWith: (x) => { r = x; } }); return r; };
  return { install: () => settle('install'), activate: () => settle('activate'), get, asked, message: (data) => on.message({ data }) };
}

const one = build('aaa', ['index.html', 'assets/app-1.js', 'editor.wasm', 'engine-worker.js']);
await one.install();
assert.deepEqual([...store.keys()], ['oaeditor-aaa']);
assert.equal(store.get('oaeditor-aaa').size, 4, 'every file of the build is fetched');
await one.activate();
assert.deepEqual(one.asked, ['claim'], 'the page that installed it is served by it at once');

// the page (the folder itself, with or without a query or a hash) and its files: from the cache
assert.equal(await one.get(SCOPE), 'body of index.html');
assert.equal(await one.get(`${SCOPE}?x=1#f=abc`), 'body of index.html');
assert.equal(await one.get(`${SCOPE}editor.wasm`), 'body of editor.wasm');
assert.equal(await one.get(`${SCOPE}assets/app-1.js`), 'body of assets/app-1.js');
// not a file of the site, another site, or not a GET: left alone
assert.equal(await one.get(`${SCOPE}assets/app-0.js`), undefined);
assert.equal(await one.get('https://example.test/other/index.html'), undefined);
assert.equal(await one.get('https://elsewhere.test/app/index.html'), undefined);
assert.equal(await one.get(`${SCOPE}index.html`, 'POST'), undefined);

// a new build: its own cache beside the old one while it waits, alone once it has taken over
const two = build('bbb', ['index.html', 'assets/app-2.js', 'editor.wasm', 'engine-worker.js']);
await two.install();
assert.deepEqual([...store.keys()].sort(), ['oaeditor-aaa', 'oaeditor-bbb']);
assert.equal(await one.get(`${SCOPE}assets/app-1.js`), 'body of assets/app-1.js', 'the page open goes on with its own files');
two.message('something else');
assert.deepEqual(two.asked, []);
two.message('update');
assert.deepEqual(two.asked, ['skipWaiting'], 'it takes over when the page says so, not before');
store.set('someone-elses', new Map());
await two.activate();
assert.deepEqual([...store.keys()].sort(), ['oaeditor-bbb', 'someone-elses'], 'the old cache goes, another site\'s stays');
assert.equal(await two.get(`${SCOPE}assets/app-2.js`), 'body of assets/app-2.js');
assert.equal(await two.get(`${SCOPE}assets/app-1.js`), undefined);

// a file missing from the cache (the browser cleared it): the network
store.get('oaeditor-bbb').delete(`${SCOPE}editor.wasm`);
assert.equal(await two.get(`${SCOPE}editor.wasm`), `network: ${SCOPE}editor.wasm`);

// ---- the page's side (ui/src/lib/offline.js `watch`): when a new build is offered, and when it is simply taken ----
{
  const { watch } = await import('./ui/src/lib/offline.js');
  const tick = (ms = 0) => new Promise((r) => setTimeout(r, ms));
  const target = () => { const on = {}; return { on, addEventListener: (t, f) => (on[t] = f) }; };
  // a page: `controller` (a worker serves it), `waiting` (a build downloaded earlier waits)
  const page = ({ controller, waiting = null }) => {
    const reg = { ...target(), waiting, installing: null }, sw = { ...target(), controller, register: async () => reg };
    const seen = { offers: [], reloads: 0 };
    watch(sw, (reload) => seen.offers.push(reload), () => seen.reloads++, 20);
    return { sw, reg, seen };
  };
  const worker = () => { const w = { ...target(), state: 'installing', posted: [] }; w.postMessage = (m) => w.posted.push(m); return w; };

  // the very first visit: the worker takes the page; nothing offered, nothing reloaded
  let p = page({ controller: null });
  await tick();
  let w = worker();
  p.reg.installing = w; p.reg.on.updatefound(); w.state = 'installed'; w.on.statechange();
  p.sw.on.controllerchange();
  assert.deepEqual([p.seen.offers.length, p.seen.reloads, w.posted.length], [0, 0, 0], 'a first visit');

  // a build that arrives while the page is open: offered, and taken only when the page says so
  p = page({ controller: {} });
  await tick();
  w = worker();
  p.reg.installing = w; p.reg.on.updatefound();
  w.on.statechange();
  assert.equal(p.seen.offers.length, 0, 'not while it installs');
  w.state = 'installed'; w.on.statechange();
  assert.deepEqual([p.seen.offers.length, w.posted.length, p.seen.reloads], [1, 0, 0], 'offered, not taken');
  p.seen.offers[0]();
  assert.deepEqual(w.posted, ['update']);
  p.sw.on.controllerchange();
  assert.equal(p.seen.reloads, 1, 'the page loads again once it has taken over');

  // a build already downloaded when the page loads (it was reloaded): taken at once, nothing to click
  w = worker(); w.state = 'installed';
  p = page({ controller: {}, waiting: w });
  await tick();
  assert.deepEqual([w.posted, p.seen.offers.length, p.seen.reloads], [['update'], 0, 0]);
  p.sw.on.controllerchange();
  assert.equal(p.seen.reloads, 1);
  await tick(40);
  assert.equal(p.seen.offers.length, 0, 'taken: not offered afterwards');

  // …and if it does not take over in time, it is offered as before
  w = worker(); w.state = 'installed';
  p = page({ controller: {}, waiting: w });
  await tick(40);
  assert.deepEqual([p.seen.offers.length, p.seen.reloads], [1, 0]);

  // a build waiting on a first visit (no worker serves the page yet): left alone
  w = worker(); w.state = 'installed';
  p = page({ controller: null, waiting: w });
  await tick(40);
  assert.deepEqual([w.posted.length, p.seen.offers.length], [0, 0]);

  // another tab made a build take over: this one is an old page on new files, and says so; its Reload only reloads
  p = page({ controller: {} });
  await tick();
  p.sw.on.controllerchange();
  assert.deepEqual([p.seen.offers.length, p.seen.reloads], [1, 0]);
  p.seen.offers[0]();
  assert.equal(p.seen.reloads, 1);

  // no service worker to register (a private window): the page goes on
  const sw = { ...target(), controller: null, register: async () => { throw new Error('no'); } };
  watch(sw, () => assert.fail('nothing to offer'), () => assert.fail('nothing to reload'), 20);
  await tick(40);
}

console.log('service worker ok: a build cached whole, served from it alone, the network for the rest, the old cache removed; a new build offered to an open page, taken by a reload');
