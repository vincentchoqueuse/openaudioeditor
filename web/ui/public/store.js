// store.js — what is kept for the next visit, in the browser's own storage for this site (the origin private file
// system: nothing leaves the machine). Used by the engine worker, which owns the audio: each open sound is its
// project as the engine writes it down (`p-<key>.bin`: the file as opened, the crop, the operations; store.rs),
// what the page says of it (`p-<key>.json`: its name, markers, view…), and the audio of the sources it stands on
// (`s-<uid>.f32`: planar f32, written once — a source never changes — and shared by the projects that use it);
// `index.json` holds their order. Effects are not stored: bringing a project back does its operations again.
// Every action runs after the one before. The directory is anything with the file system's interface
// (getFileHandle → createSyncAccessHandle, removeEntry, keys): the Node test gives one in memory.
import { Editor } from './wasm-api.js';

const enc = new TextEncoder(), dec = new TextDecoder();
const CHUNK = 1 << 22; // bytes written at a time, the worker free in between (the sound goes on)
const pause = () => new Promise((r) => setTimeout(r));

export class Store {
  constructor(dir, ed) {
    this.dir = dir;
    this.ed = ed;
    this.keys = new Set(); // the open projects
    this.tables = new Map(); // key → the uids of the sources its saved state stands on
    this.onDisk = new Set(); // the uids whose audio is written, whole
    this.said = new Map(); // key → the page's words as written (not written again when the same)
    this.index = '';
    this.full = false; // no room left: the audio of new sources is not attempted until something is forgotten
    this.queue = Promise.resolve();
  }

  // the site's own storage, if this tab may have it: one tab at a time keeps (a lock held for the worker's life)
  // `wait` ms at most, for the lock, the directory and a file written in it and removed: a browser whose storage does
  // not answer (Safari's private windows) must not hold the page's start, nor be written to later; it is no storage
  static async open(ed, wait = 1500) {
    const dir = (async () => {
      if (!globalThis.navigator?.storage?.getDirectory || !navigator.locks) return null;
      const mine = await new Promise((res) => {
        navigator.locks.request('oaeditor-store', { ifAvailable: true }, (lock) => { res(!!lock); return lock ? new Promise(() => {}) : undefined; }).catch(() => res(false));
      });
      if (!mine) return null;
      const root = await navigator.storage.getDirectory();
      const d = await root.getDirectoryHandle('oaeditor', { create: true });
      (await (await d.getFileHandle('probe', { create: true })).createSyncAccessHandle()).close();
      await d.removeEntry('probe');
      return d;
    })().catch(() => null);
    const d = await Promise.race([dir, new Promise((res) => setTimeout(res, wait, null))]);
    return d ? new Store(d, ed) : null;
  }

  #then(f) {
    const p = this.queue.then(f);
    this.queue = p.catch(() => {});
    return p;
  }

  async #handle(name, create = false) {
    const fh = await this.dir.getFileHandle(name, { create });
    return fh.createSyncAccessHandle();
  }
  async #write(name, bytes) {
    const h = await this.#handle(name, true);
    try { h.truncate(0); h.write(bytes, { at: 0 }); h.flush(); } finally { h.close(); }
  }
  async #read(name) {
    let h;
    try { h = await this.#handle(name); } catch { return null; }
    try { const b = new Uint8Array(h.getSize()); h.read(b, { at: 0 }); return b; } finally { h.close(); }
  }
  async #json(name) {
    const b = await this.#read(name);
    try { return b ? JSON.parse(dec.decode(b)) : null; } catch { return null; }
  }
  async #remove(name) { try { await this.dir.removeEntry(name); } catch { /* not there */ } }
  async #names() {
    const out = [];
    for await (const k of this.dir.keys()) out.push(k);
    return out;
  }

  // a source's audio, channel after channel, read where it lies in the engine; the worker is free between chunks,
  // so the source is looked up again each time (the engine's memory may have moved, the source may be gone)
  async #writeSource(t) {
    const name = `s-${t.uid}.f32`, h = await this.#handle(name, true);
    let whole = false;
    try {
      h.truncate(0);
      for (let c = 0; c < t.channels; c++) {
        for (let at = 0; at < t.frames * 4; at += CHUNK) {
          if (this.ed.sourceUid(t.id) !== t.uid) throw new Error('the sound is gone');
          h.write(this.ed.sourceBytes(t.id, c, t.frames).subarray(at, Math.min(at + CHUNK, t.frames * 4)), { at: c * t.frames * 4 + at });
          if (at + CHUNK < t.frames * 4) await pause();
        }
      }
      h.flush();
      whole = true;
    } finally {
      h.close();
      if (!whole) await this.#remove(name);
    }
    this.onDisk.add(t.uid);
  }

  // a source read straight into the engine, under the uid it was saved with → its id
  async #readSource(t) {
    const h = await this.#handle(`s-${t.uid}.f32`);
    try {
      if (h.getSize() !== t.channels * t.frames * 4) throw new Error('a saved sound is not whole');
      const id = this.ed.sourceFilled(t.rate, t.channels, t.frames, (bytes) => h.read(bytes, { at: 0 }));
      this.ed.setSourceUid(id, t.uid);
      this.onDisk.add(t.uid);
      return id;
    } finally { h.close(); }
  }

  // what no open project needs any more: the audio of sources none stands on, the files of closed projects
  async #sweep() {
    const used = new Set([...this.tables.values()].flat());
    for (const name of await this.#names()) {
      const s = /^s-(\d+)\.f32$/.exec(name), p = /^p-(.+)\.(bin|json)$/.exec(name);
      if (s && !used.has(+s[1])) { await this.#remove(name); this.onDisk.delete(+s[1]); this.full = false; }
      else if (p && !this.keys.has(p[1])) await this.#remove(name);
    }
  }

  // the projects kept, brought back in their order → { kept: [{ key, pid, ui }], active (a key) }. One that cannot
  // be (a file missing or damaged) is forgotten.
  restore() {
    return this.#then(async () => {
      const idx = (await this.#json('index.json')) ?? {}, kept = [], loaded = new Map();
      for (const key of Array.isArray(idx.order) ? idx.order : []) {
        let table = [];
        try {
          const state = await this.#read(`p-${key}.bin`);
          if (!state) continue;
          table = Editor.stateSources(state);
          const ids = [];
          for (const t of table) {
            if (!loaded.has(t.uid)) loaded.set(t.uid, await this.#readSource(t));
            ids.push(loaded.get(t.uid));
          }
          const pid = this.ed.projectRestore(state, ids);
          this.keys.add(key);
          this.tables.set(key, table.map((t) => t.uid));
          kept.push({ key, pid, ui: await this.#json(`p-${key}.json`) });
        } catch {
          // the engine frees what only this project stood on: those are no longer loaded
          const used = new Set([...this.tables.values()].flat());
          for (const t of table) if (!used.has(t.uid)) loaded.delete(t.uid);
        }
      }
      this.ed.gc();
      await this.#sweep();
      return { kept, active: idx.active ?? null };
    });
  }

  // project `pid` as it is now, under `key`; `alive()`: it is still that project when its turn comes
  save(key, pid, alive = () => true) {
    return this.#then(async () => {
      if (!alive()) return;
      const state = this.ed.projectState(pid), table = Editor.stateSources(state);
      this.keys.add(key);
      for (const t of table) {
        if (this.onDisk.has(t.uid)) continue;
        if (this.full) throw new DOMException('no room left', 'QuotaExceededError');
        try { await this.#writeSource(t); } catch (e) { if (e?.name === 'QuotaExceededError') this.full = true; throw e; }
      }
      if (!alive()) return this.#sweep();
      await this.#write(`p-${key}.bin`, state);
      this.tables.set(key, table.map((t) => t.uid));
      await this.#sweep();
    });
  }

  // what the page says of its sounds ({ key, ui }, in their order) and which one is shown
  keep(list, active) {
    return this.#then(async () => {
      for (const { key, ui } of list) {
        const text = JSON.stringify(ui);
        this.keys.add(key);
        if (this.said.get(key) === text) continue;
        await this.#write(`p-${key}.json`, enc.encode(text));
        this.said.set(key, text);
      }
      const index = JSON.stringify({ order: list.map((x) => x.key), active });
      if (index !== this.index) { await this.#write('index.json', enc.encode(index)); this.index = index; }
    });
  }

  // a closed project: its files, and the audio nothing else stands on
  forget(key) {
    return this.#then(async () => {
      this.keys.delete(key);
      this.tables.delete(key);
      this.said.delete(key);
      await this.#sweep();
    });
  }

  // nothing kept any more
  clear() {
    return this.#then(async () => {
      this.keys.clear(); this.tables.clear(); this.said.clear(); this.onDisk.clear();
      this.index = '';
      this.full = false;
      for (const name of await this.#names()) await this.#remove(name);
    });
  }
}
