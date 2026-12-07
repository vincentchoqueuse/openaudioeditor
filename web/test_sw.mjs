// test_sw.mjs — the service worker (ui/public/sw.js) run under Node with a cache storage in memory: a build's files
// are all fetched at install (past the HTTP cache), the page and its files are then answered from the cache alone,
// what is not a file of the site is left to the network, and a new build removes the old one's cache.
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

console.log('service worker ok: a build cached whole, served from it alone, the network for the rest, the old cache removed');
