// test_store.mjs — what is kept for the next visit (ui/public/store.js) on the real editor.wasm, with a directory
// in memory in place of the browser's storage: sounds saved and brought back by a fresh engine the same to the
// sample, in their order, with what the page said of them; a source's audio written once and shared; a closed
// sound's files removed, the audio only when nothing else stands on it; a damaged file costs its sound, not the
// others; no room left is said and does not lose what was kept. Run: node web/test_store.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Editor } from './ui/public/wasm-api.js';
import { Store } from './ui/public/store.js';

const here = dirname(fileURLToPath(import.meta.url));
const wasm = readFileSync(resolve(here, '../target/wasm32-unknown-unknown/release/editor.wasm'));
const engine = async () => new Editor(await instantiate(wasm));

// a directory as the origin private file system gives one: files as byte arrays; `room`: bytes it may hold
class Dir {
  constructor(room = Infinity) { this.files = new Map(); this.room = room; this.writes = []; }
  get used() { let n = 0; for (const f of this.files.values()) n += f.length; return n; }
  async getFileHandle(name, { create = false } = {}) {
    if (!this.files.has(name)) {
      if (!create) throw new DOMException('not found', 'NotFoundError');
      this.files.set(name, new Uint8Array(0));
    }
    const dir = this;
    return {
      async createSyncAccessHandle() {
        return {
          getSize: () => dir.files.get(name).length,
          truncate: (n) => dir.files.set(name, dir.files.get(name).slice(0, n)),
          read: (buf, { at = 0 } = {}) => { const src = dir.files.get(name).subarray(at, at + buf.byteLength); new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength).set(src); return src.length; },
          write: (buf, { at = 0 } = {}) => {
            const cur = dir.files.get(name), end = at + buf.byteLength;
            if (dir.used - cur.length + Math.max(cur.length, end) > dir.room) throw new DOMException('no room', 'QuotaExceededError');
            const next = end > cur.length ? new Uint8Array(end) : cur;
            if (next !== cur) next.set(cur);
            next.set(new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength), at);
            dir.files.set(name, next);
            dir.writes.push(name);
            return buf.byteLength;
          },
          flush() {}, close() {},
        };
      },
    };
  }
  async removeEntry(name) { if (!this.files.delete(name)) throw new DOMException('not found', 'NotFoundError'); }
  async *keys() { yield* [...this.files.keys()]; }
}

const rate = 8000, tone = (n, f) => Float32Array.from({ length: n }, (_, i) => 0.5 * Math.sin(i * f));
const open = (ed, chans) => { const pid = ed.projectNew(rate, chans.length); ed.load(pid, ed.sourcePcm(rate, chans)); return pid; };
const sound = (ed, pid) => ed.render(pid, 0, ed.len(pid), ed.info(pid).channels);

// ---- a visit: two sounds worked on, one pasted into from the other ----
const dir = new Dir(), ed = await engine(), store = new Store(dir, ed);
assert.deepEqual(await store.restore(), { kept: [], active: null }); // a first visit: nothing
const a = open(ed, [tone(6000, 0.05), tone(6000, 0.07)]), b = open(ed, [tone(3000, 0.31)]);
ed.effect(a, 1000, 4000, 'gain', [-6]);
ed.setCrop(a, 500, 5500, true);
ed.cut(a, 2000, 2500);
ed.copy(a, 0, 800);
ed.paste(b, 1000, 1000); // b now stands on a's audio too (made mono for it)
ed.effect(b, 0, ed.len(b), 'fade_in', []);
await store.save('A', a);
await store.save('B', b);
await store.keep([{ key: 'B', ui: { name: 'second', markers: [{ id: 3, kind: 'time', at: 0.2 }] } }, { key: 'A', ui: { name: 'first' } }], 'A');
const audio = () => [...dir.files.keys()].filter((n) => n.startsWith('s-')).sort();
assert.equal(audio().length, 3, `the two files and what was pasted: ${audio()}`);
assert.ok(dir.files.has('p-A.bin') && dir.files.has('p-B.json') && dir.files.has('index.json'));

// a source's audio is written once: saving again after a change writes the project only
dir.writes.length = 0;
ed.effect(a, 0, 500, 'invert', []);
await store.save('A', a);
await store.keep([{ key: 'B', ui: { name: 'second', markers: [{ id: 3, kind: 'time', at: 0.2 }] } }, { key: 'A', ui: { name: 'first' } }], 'A');
assert.deepEqual([...new Set(dir.writes)], ['p-A.bin'], 'only the project changed');
// a save whose project is gone when its turn comes does nothing
await store.save('A', a, () => false);
const [wantA, wantB, recipeA] = [sound(ed, a), sound(ed, b), ed.recipe(a)];

// ---- the next visit: a fresh engine on the same storage ----
const ed2 = await engine(), store2 = new Store(dir, ed2);
const back = await store2.restore();
assert.deepEqual(back.kept.map((k) => [k.key, k.ui.name]), [['B', 'second'], ['A', 'first']], 'in the page\'s order');
assert.equal(back.active, 'A');
assert.deepEqual(back.kept[0].ui.markers, [{ id: 3, kind: 'time', at: 0.2 }]);
const [b2, a2] = back.kept.map((k) => k.pid);
assert.deepEqual(sound(ed2, a2), wantA);
assert.deepEqual(sound(ed2, b2), wantB);
assert.deepEqual(ed2.recipe(a2), recipeA);
assert.equal(ed2.info(a2).canUndo, false);
// it goes on: an edit there, saved, writes no audio again (the sources kept their uids)
dir.writes.length = 0;
ed2.effect(a2, 0, 100, 'silence', []);
await store2.save('A', a2);
assert.deepEqual([...new Set(dir.writes)], ['p-A.bin']);
// a new sound gets a uid of its own, after those brought back
const c2 = open(ed2, [tone(500, 0.2)]);
await store2.save('C', c2);
assert.equal(audio().length, 4);

// closing a sound removes its files; the audio stays while another stands on it
await store2.forget('C');
assert.equal(audio().length, 3);
await store2.forget('A');
assert.ok(!dir.files.has('p-A.bin') && !dir.files.has('p-A.json'));
assert.equal(audio().length, 2, 'B still stands on what was pasted from A, not on A\'s file');
await store2.keep([{ key: 'B', ui: { name: 'second' } }], 'B');

// ---- a damaged project costs itself only ----
const ed3 = await engine(), store3 = new Store(dir, ed3);
const d = open(ed3, [tone(700, 0.11)]);
await store3.restore();
await store3.save('D', d);
await store3.keep([{ key: 'B', ui: { name: 'second' } }, { key: 'D', ui: { name: 'fourth' } }], 'D');
dir.files.set('p-B.bin', dir.files.get('p-B.bin').slice(0, 30)); // cut short
const ed4 = await engine(), store4 = new Store(dir, ed4), back4 = await store4.restore();
assert.deepEqual(back4.kept.map((k) => k.key), ['D']);
assert.deepEqual(sound(ed4, back4.kept[0].pid), sound(ed3, d));
assert.deepEqual([...dir.files.keys()].sort(), ['index.json', 'p-D.bin', 'p-D.json', audio()[0]].sort(), 'what B left is swept');
// a sound whose audio is not whole (the tab closed while it was written) is not brought back
dir.files.set(audio()[0], dir.files.get(audio()[0]).slice(0, 100));
const back5 = await new Store(dir, await engine()).restore();
assert.deepEqual(back5.kept, []);

// ---- no room left: said, and what was kept stays ----
{
  const small = new Dir(40000), e = await engine(), st = new Store(small, e);
  const p = open(e, [tone(2000, 0.1)]), q = open(e, [tone(20000, 0.1)]);
  await st.save('P', p);
  await assert.rejects(st.save('Q', q), { name: 'QuotaExceededError' });
  assert.deepEqual([...small.files.keys()].filter((n) => n.startsWith('s-')).length, 1, 'no half-written audio left');
  await assert.rejects(st.save('Q', q), { name: 'QuotaExceededError' }); // not attempted again
  e.effect(p, 0, 100, 'invert', []);
  await st.save('P', p); // what fits still saves
  await st.keep([{ key: 'P', ui: { name: 'p' } }], 'P');
  const back6 = await new Store(small, await engine()).restore();
  assert.deepEqual(back6.kept.map((k) => k.key), ['P']);
  await st.clear();
  assert.equal(small.files.size, 0);
}

// opening the browser's storage: given when it answers, and no storage (null, within the wait) when the lock, the
// directory or a file in it never answers (a private window) or when another tab has it: the page starts all the same
{
  const never = new Promise(() => {});
  const browser = ({ lock = true, dir = new Dir(), locks = true } = {}) => Object.defineProperty(globalThis, 'navigator', { configurable: true, value: {
    locks: locks && { request: (name, opts, f) => (lock === never ? never : Promise.resolve(f(lock ? {} : null))) },
    storage: { getDirectory: async () => ({ getDirectoryHandle: () => dir }) },
  } });
  const e = await engine(), had = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  const d = new Dir();
  browser({ dir: d });
  const st = await Store.open(e, 200);
  assert.ok(st instanceof Store, 'a storage that answers is opened');
  assert.equal(d.files.size, 0, 'the file written to try it is removed');
  browser({ lock: false });
  assert.equal(await Store.open(e, 200), null, 'another tab has it');
  browser({ locks: false });
  assert.equal(await Store.open(e, 200), null, 'no locks in this browser');
  const stuck = new Dir();
  stuck.getFileHandle = () => never;
  for (const b of [{ lock: never }, { dir: never }, { dir: stuck }]) {
    browser(b);
    const t0 = performance.now();
    assert.equal(await Store.open(e, 60), null, 'a storage that never answers is no storage');
    assert.ok(performance.now() - t0 < 500, 'and the wait for it is bounded');
  }
  if (had) Object.defineProperty(globalThis, 'navigator', had); else delete globalThis.navigator;
}

console.log('store ok: saved and brought back to the sample, audio written once and shared, closed and damaged sounds, no room, a storage that never answers');
