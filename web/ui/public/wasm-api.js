// wasm-api.js — JavaScript side of the two raw C ABIs: Editor wraps editor.wasm (w_*), Analysis wraps
// analysis.wasm (a_*). Pure functions over a WebAssembly.Instance, no DOM: used by the engine worker and by the Node
// smoke tests (web/test_wasm.mjs), so the tests exercise exactly what the page runs. Errors throw.

const dec = new TextDecoder();
const enc = new TextEncoder();

// the exports, each call turning a trap (a Rust panic: "unreachable code should not be executed") into an Error that
// says which panic and where; after one the instance is not to be trusted (`broken`)
// Pointers past 2 GB come back as negative i32: the exports that return one are read unsigned.
const POINTER = /_(alloc|ptr|panic|last_error|emd)$/;
function guarded(exports, panic) {
  const out = { broken: false };
  for (const [k, f] of Object.entries(exports)) {
    if (typeof f !== 'function') { Object.defineProperty(out, k, { get: () => exports[k] }); continue; }
    const unsigned = POINTER.test(k);
    out[k] = (...a) => {
      try { const r = f(...a); return unsigned ? r >>> 0 : r; } catch (err) {
        if (!(err instanceof WebAssembly.RuntimeError)) throw err;
        out.broken = true;
        let why = '';
        try { const b = new Uint8Array(exports.memory.buffer, exports[panic]() >>> 0); let n = 0; while (b[n]) n++; why = dec.decode(b.subarray(0, n)); } catch { /* no message */ }
        throw new Error(`internal error in ${k}: ${why || err.message}`);
      }
    };
  }
  return out;
}

// the versions of the exports this file speaks (editor and analysis crates' ABI); a .wasm built from older sources
// is refused with what to do, rather than called with arguments it reads wrong
const W_ABI = 5, A_ABI = 9;
function checkAbi(exports, name, want, crate) {
  const have = exports[name]?.() ?? 0;
  if (have !== want) throw new Error(`${crate}.wasm is ${have < want ? 'older' : 'newer'} than the page (ABI ${have}, page ${want}): run \`just wasm\` and reload`);
}

// ---- a tile shared between workers ----
// The columns a reassigned view (methods 1, 2) can move energy across: half a window, in columns of `step` samples,
// and one more; the other methods compute each column on its own
export const tileHalo = (method, len, step) => (method === 1 || method === 2 ? Math.ceil(len / 2 / Math.max(step, 1e-9)) + 1 : 0);
// `cols` columns in at most `k` parts { c0, c1 (the columns it gives), e0, e1 (those it computes: `halo` more on
// each side, within the tile) }; fewer parts when they would be under 64 columns, or mostly halo
export function tileParts(cols, k, halo = 0) {
  k = Math.max(1, Math.min(k, Math.floor(cols / Math.max(64, 4 * halo))));
  return Array.from({ length: k }, (_, i) => {
    const c0 = Math.floor((i * cols) / k), c1 = Math.floor(((i + 1) * cols) / k);
    return { c0, c1, e0: Math.max(0, c0 - halo), e1: Math.min(cols, c1 + halo) };
  });
}
// the parts' levels (each (e1 − e0) wide, row 0 = top) → the tile's, `cols` wide
export function joinParts(parts, levels, cols, height) {
  const out = new Uint8Array(cols * height);
  parts.forEach((q, i) => {
    const w = q.e1 - q.e0, lv = levels[i];
    for (let y = 0; y < height; y++) out.set(lv.subarray(y * w + q.c0 - q.e0, y * w + q.c1 - q.e0), y * cols + q.c0);
  });
  return out;
}

export async function instantiate(moduleOrBytes) {
  const module = moduleOrBytes instanceof WebAssembly.Module ? moduleOrBytes : await WebAssembly.compile(moduleOrBytes);
  return new WebAssembly.Instance(module, {}); // no imports: nothing to provide
}

export class Editor {
  constructor(instance) {
    checkAbi(instance.exports, 'w_abi', W_ABI, 'editor');
    this.w = guarded(instance.exports, 'w_panic');
  }

  get mem() { return this.w.memory.buffer; } // fresh after every call: memory may grow

  str(ptr) {
    const b = new Uint8Array(this.mem, ptr >>> 0);
    let n = 0;
    while (b[n]) n++;
    return dec.decode(b.subarray(0, n));
  }
  error() { return this.str(this.w.w_last_error()); }
  check(r) { if (r < 0) throw new Error(this.error() || 'engine error'); return r; }

  // copies `data` (Uint8Array or Float32Array) into wasm memory, runs fn(ptr), frees
  withBytes(data, fn) {
    const bytes = data.byteLength;
    const ptr = this.w.w_alloc(bytes);
    new Uint8Array(this.mem, ptr, bytes).set(new Uint8Array(data.buffer, data.byteOffset, bytes));
    try { return fn(ptr); } finally { this.w.w_free(ptr, bytes); }
  }
  // an output buffer of `n` f32, read back as a copy
  withOut(n, fn) {
    const bytes = Math.max(4, n * 4);
    const ptr = this.w.w_alloc(bytes);
    try {
      fn(ptr);
      return new Float32Array(this.mem, ptr, n).slice();
    } finally { this.w.w_free(ptr, bytes); }
  }
  takeResult() {
    const n = this.w.w_result_len();
    const out = new Uint8Array(this.mem, this.w.w_result_ptr(), n).slice();
    this.w.w_result_free();
    return out;
  }

  catalog() { return JSON.parse(this.str(this.w.w_catalog())); }

  sourceWav(bytes) { return this.check(this.withBytes(new Uint8Array(bytes), (p) => this.w.w_source_wav(p, bytes.byteLength))); }
  sourcePcm(rate, chans) {
    const frames = chans[0].length, all = new Float32Array(frames * chans.length);
    chans.forEach((c, i) => all.set(c, i * frames));
    return this.check(this.withBytes(all, (p) => this.w.w_source_pcm(rate, chans.length, frames, p)));
  }
  // a source of `frames` × `nch` planar f32 that `fill(bytes)` writes where the engine reads it (a file read
  // straight into the engine's memory: no copy on the way)
  sourceFilled(rate, nch, frames, fill) {
    const bytes = Math.max(4, nch * frames * 4), ptr = this.w.w_alloc(bytes);
    try {
      fill(new Uint8Array(this.mem, ptr, nch * frames * 4));
      return this.check(this.w.w_source_pcm(rate, nch, frames, ptr));
    } finally { this.w.w_free(ptr, bytes); }
  }
  sourceRate(sid) { return this.w.w_source_rate(sid); }

  // ---- kept for the next visit (engine/src/store.rs) ----
  // a source's uid: its number for the life of the engine (ids are reused), what its audio is filed under
  sourceUid(sid) { return this.w.w_source_uid(sid) >>> 0; }
  setSourceUid(sid, uid) { this.check(this.w.w_source_set_uid(sid, uid)); }
  // channel `ch` of a source as it lies in the engine's memory: a view, to use before the next call
  sourceBytes(sid, ch, frames) {
    const p = this.w.w_source_ptr(sid, ch);
    if (!p) throw new Error(`no source ${sid}`);
    return new Uint8Array(this.mem, p, frames * 4);
  }
  // a project written down: its bytes; the sources it stands on are listed at their start (stateSources)
  projectState(pid) { this.check(this.w.w_project_state(pid)); return this.takeResult(); }
  // [{ uid, id, rate, channels, frames }]: the sources of a saved project, in its order
  static stateSources(bytes) {
    const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    if (bytes.byteLength < 20 || v.getUint32(0, false) !== 0x4f414550) throw new Error('not a saved project'); // "OAEP"
    const n = v.getUint32(16, true);
    if (20 + n * 20 > bytes.byteLength) throw new Error('the saved project is cut short');
    return Array.from({ length: n }, (_, k) => {
      const u = (i) => v.getUint32(20 + k * 20 + i * 4, true);
      return { uid: u(0), id: u(1), rate: u(2), channels: u(3), frames: u(4) };
    });
  }
  // a saved project brought back (its operations done again); ids: its sources loaded again, in its order → pid
  projectRestore(bytes, ids) {
    const list = Uint32Array.from(ids), lp = this.w.w_alloc(Math.max(4, list.byteLength));
    try {
      new Uint32Array(this.mem, lp, list.length).set(list);
      return this.check(this.withBytes(bytes, (p) => this.w.w_project_restore(p, bytes.byteLength, lp, list.length)));
    } finally { this.w.w_free(lp, Math.max(4, list.byteLength)); }
  }
  sourceChannels(sid) { return this.w.w_source_channels(sid); }

  projectNew(rate, nch) { return this.check(this.w.w_project_new(rate, nch)); }
  projectClose(pid) { this.w.w_project_close(pid); }
  insert(pid, at, sid, kind = 0) { this.check(this.w.w_insert(pid, at, sid, kind)); }
  load(pid, sid) { this.check(this.w.w_load(pid, sid)); }
  len(pid) { return this.w.w_len(pid) >>> 0; }
  info(pid) { return JSON.parse(this.str(this.w.w_info(pid))); }
  recipe(pid) { return JSON.parse(this.str(this.w.w_recipe(pid))); }

  // Float32Array of nch * bins * 2: [ch][bin][min, max]
  peaks(pid, a, b, bins, nch) { return this.withOut(nch * bins * 2, (p) => this.check(this.w.w_peaks(pid, a, b, bins, p))); }
  // planar nch * frames, zero past the end; .got = frames of audio there
  render(pid, at, frames, nch) {
    let got = 0;
    const out = this.withOut(nch * frames, (p) => { got = this.check(this.w.w_render(pid, at, frames, p)); });
    out.got = got;
    return out;
  }
  // which: -1 the channels' mean, -2 their side (half the difference of the first two), else that channel
  signal(pid, at, frames, which = -1) { return this.withOut(frames, (p) => this.check(this.w.w_signal(pid, at, frames, which, p))); }
  columns(pid, a, b, cols, win, which = -1) { return this.withOut(cols * win, (p) => this.check(this.w.w_columns(pid, a, b, cols, win, which, p))); }

  copy(pid, a, b) { this.check(this.w.w_copy(pid, a, b)); }
  cut(pid, a, b) { this.check(this.w.w_cut(pid, a, b)); }
  paste(pid, a, b) { this.check(this.w.w_paste(pid, a, b)); }
  delete(pid, a, b) { this.check(this.w.w_delete(pid, a, b)); }
  trim(pid, a, b) { this.check(this.w.w_trim(pid, a, b)); }
  effect(pid, a, b, id, params = []) {
    const idb = enc.encode(id);
    const pf = new Float32Array(params.length ? params : [0]);
    this.withBytes(idb.length ? idb : new Uint8Array(1), (ip) =>
      this.withBytes(pf, (pp) => this.check(this.w.w_effect(pid, a, b, ip, idb.length, pp, params.length))));
  }
  setEffect(pid, k, a, b, on, params, checkpoint) {
    const pf = new Float32Array(params.length ? params : [0]);
    this.withBytes(pf, (pp) => this.check(this.w.w_set_effect(pid, k, a, b, on ? 1 : 0, pp, params.length, checkpoint ? 1 : 0)));
  }
  loudness(pid, a, b) { return this.w.w_loudness(pid, a, b); }
  // the Filter effect's design for these parameters (in the catalog's order) at this rate: JSON, or {error}
  filterDesign(params, rate) {
    const pf = new Float32Array(params.length ? params : [0]);
    return JSON.parse(this.withBytes(pf, (pp) => this.str(this.w.w_filter_design(pp, params.length, rate))));
  }
  removeOp(pid, k) { this.check(this.w.w_remove_op(pid, k)); }
  // what is heard and drawn, to compare: -1 as it is, -2 every effect off, k effect operation k alone
  setMonitor(pid, which) { this.check(this.w.w_set_monitor(pid, which)); }
  // keeps [a, b) of the file as opened (its own frames; all of it: no crop), the operations done again on it
  setCrop(pid, a, b, checkpoint = true) { this.check(this.w.w_set_crop(pid, a, b, checkpoint ? 1 : 0)); }
  // min/max of the whole file as opened, whatever the crop (as peaks)
  basePeaks(pid, a, b, bins, nch) { return this.withOut(nch * bins * 2, (p) => this.check(this.w.w_base_peaks(pid, a, b, bins, p))); }
  undo(pid) { return this.check(this.w.w_undo(pid)) === 1; }
  redo(pid) { return this.check(this.w.w_redo(pid)) === 1; }
  gc() { this.w.w_gc(); }

  // [a, b) rendered (effects included) and resampled to `to` Hz, as a new source: its id
  resampled(pid, a, b, to) { return this.check(this.w.w_resampled(pid, a, b, to)); }
  exportWav(pid, a, b, bits) { this.check(this.w.w_export_wav(pid, a, b, bits)); return this.takeResult(); }
  // planar channels at 48 kHz
  render48k(pid, a, b, nch) {
    const frames = this.check(this.w.w_render48k(pid, a, b));
    const bytes = this.takeResult();
    const all = new Float32Array(bytes.buffer);
    return Array.from({ length: nch }, (_, c) => all.subarray(c * frames, (c + 1) * frames));
  }
  oggBegin(channels, inputRate, preskip) { this.w.w_ogg_begin(channels, inputRate, preskip); }
  oggPacket(bytes, samples48) { this.check(this.withBytes(bytes, (p) => this.w.w_ogg_packet(p, bytes.byteLength, samples48))); }
  oggFinish(total48) { this.check(this.w.w_ogg_finish(total48)); return this.takeResult(); }
}

export class Analysis {
  constructor(instance) {
    checkAbi(instance.exports, 'a_abi', A_ABI, 'analysis');
    this.a = guarded(instance.exports, 'a_panic');
  }
  get mem() { return this.a.memory.buffer; }

  // samples each column's segment needs (w_columns cuts them), for a method and its analysis length
  segment(method, p, len) { return this.a.a_segment(method, p, len) >>> 0; }
  // the reach R of a packed wavelet (tfr cwt::Wavelet::unpack): the lowest frequency a frame of N samples analyses is 2R/N rad/sample
  waveletReach(p) { return this.a.a_wavelet_reach(p); }

  // the pre-diagnosis: estimated operations of a tile (tfr::cost)
  cost(method, p, len, cols, rows, { rate, fmin = 20, fmax = rate / 2, scale = 1 }) {
    return this.a.a_cost(method, p, len, cols, rows, rate, fmin, fmax, scale);
  }

  // frames: Float32Array(cols * segment(method, p, len)), centred on the columns of [t0, t1)
  //   → Uint8Array(height * cols), row 0 = top.
  // method (analysis::method): 0 spectrogram, 1 reassigned, 2 Levenberg-Marquardt (p = μ),
  //   3 synchrosqueezed STFT, 4 scalogram (p = ω0), 5 synchrosqueezed CWT (p = ω0), 6 pseudo Wigner-Ville,
  //   7 smoothed pseudo Wigner-Ville (p = time smoothing, samples)
  // window: 0 Hann, 1 Hamming, 2 Blackman-Harris, 3 rectangular, 4 Gaussian
  // A part of a tile (tileParts below): with `total`, [t0, t1) is the range of a tile of `total` columns and
  //   `frames` holds its columns c0 … c0 + cols only
  tile(frames, cols, len, { t0, t1, rate, height, fmin = 20, fmax = rate / 2, scale = 1, floorDb = -110, topDb = -10, window = 0, method = 0, p = 0, c0 = 0, total = 0 }) {
    const outBytes = cols * height;
    const ip = this.a.a_alloc(frames.byteLength), op = this.a.a_alloc(outBytes);
    try {
      new Float32Array(this.mem, ip, frames.length).set(frames);
      if (this.a.a_tile(ip, cols, len, t0, t1, rate, height, fmin, fmax, scale, floorDb, topDb, window, method, p, c0, total, op) < 0) throw new Error('bad time-frequency settings');
      return new Uint8Array(this.mem, op, outBytes).slice();
    } finally {
      this.a.a_free(ip, frames.byteLength);
      this.a.a_free(op, outBytes);
    }
  }

  // ---- empirical modes (analysis/src/modes.rs) ----
  // o: { kind: 0 EMD | 1 EEMD | 2 CEEMDAN, sift: 0 Rilling | 1 fixed | 2 S-number, k, maxModes (0: all), trials, noise }
  static emdArgs(o) { return [o.kind ?? 0, o.sift ?? 1, o.k ?? 10, o.maxModes ?? 0]; }

  // estimated work of a decomposition of n samples (samples × siftings)
  emdWork(n, o) { return this.a.a_emd_work(n, ...Analysis.emdArgs(o), o.trials ?? 20); }

  // the modes of x → { rows, modes: Float32Array(rows * n) }: the IMFs, fastest first, then the residue
  emd(x, o) {
    const n = x.length, inBytes = Math.max(4, x.byteLength);
    const ip = this.a.a_alloc(inBytes), rp = this.a.a_alloc(4);
    try {
      new Float32Array(this.mem, ip, n).set(x);
      const mp = this.a.a_emd(ip, n, ...Analysis.emdArgs(o), o.trials ?? 20, o.noise ?? 0.2, rp);
      const rows = new Uint32Array(this.mem, rp, 1)[0];
      const modes = new Float32Array(this.mem, mp, rows * n).slice();
      this.a.a_free(mp, rows * n * 4);
      return { rows, modes };
    } finally {
      this.a.a_free(ip, inBytes);
      this.a.a_free(rp, 4);
    }
  }

  // copies a block of modes in, runs f(pointer), frees it
  withModes(modes, f) {
    const bytes = Math.max(4, modes.byteLength), mp = this.a.a_alloc(bytes);
    try {
      new Float32Array(this.mem, mp, modes.length).set(modes);
      return f(mp);
    } finally {
      this.a.a_free(mp, bytes);
    }
  }

  // per mode, over [a, a + len): [rms, mean instantaneous frequency in Hz (0 for the residue)] → Float32Array(2 rows)
  emdInfo(modes, rows, n, a, len, rate) {
    return this.withModes(modes, (mp) => {
      const op = this.a.a_alloc(rows * 8);
      try {
        this.a.a_emd_info(mp, rows, n, a, len, rate, op);
        return new Float32Array(this.mem, op, rows * 2).slice();
      } finally {
        this.a.a_free(op, rows * 8);
      }
    });
  }

  // the instantaneous amplitude and frequency of x (one component: `lo`–`hi`, cycles / sample, picks it; 0–0.5: all
  // of x), from sample `off` for `len` samples on `bins` columns: { v: Float32Array(bins × 4) [signal min, signal
  // max, amplitude max, frequency in cycles / sample or NaN], peak }. method: 0 the analytic signal (Hilbert),
  // 1 the Teager-Kaiser operator (DESA-1)
  inst(x, { method = 0, lo = 0, hi = 0.5, off = 0, len = x.length, bins = 512 } = {}) {
    const inBytes = Math.max(4, x.byteLength);
    const ip = this.a.a_alloc(inBytes), op = this.a.a_alloc(bins * 16), pp = this.a.a_alloc(4);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      if (this.a.a_inst(ip, x.length, method, lo, hi, off, len, bins, op, pp) < 0) throw new Error('nothing to demodulate');
      return { v: new Float32Array(this.mem, op, bins * 4).slice(), peak: new Float32Array(this.mem, pp, 1)[0] };
    } finally {
      this.a.a_free(ip, inBytes); this.a.a_free(op, bins * 16); this.a.a_free(pp, 4);
    }
  }

  // the Hilbert-Huang spectrum of the first `rows` modes (whose sample 0 is at `start`) on the grid of a tile
  hht(modes, rows, n, start, cols, { t0, t1, rate, height, fmin = 20, fmax = rate / 2, scale = 1, floorDb = -110, topDb = -10 }) {
    return this.withModes(modes.subarray(0, rows * n), (mp) => {
      const op = this.a.a_alloc(cols * height);
      try {
        if (this.a.a_hht(mp, rows, n, start, t0, t1, cols, rate, height, fmin, fmax, scale, floorDb, topDb, op) < 0) throw new Error('bad Hilbert-Huang grid');
        return new Uint8Array(this.mem, op, cols * height).slice();
      } finally {
        this.a.a_free(op, cols * height);
      }
    });
  }

  // high-resolution lines of x (subspace methods), band by band, each band decimated by d (a power of two; less
  // when x is short; 1: on x itself): { pseudo: Float32Array(points) dB on a log grid from w0 to π, lines: [{ omega,
  //   damping, amplitude, phase }] by frequency (the strongest `cap`), r: 2 × the lines of the model, start, len:
  //   the stretch of x they are fitted on (the amplitudes are those at `start`), d: the decimation used }.
  // order: 0 MDL, 1 AIC, k ≥ 2: k − 1 sinusoids
  subspace(x, { m = 64, order = 0, esprit = false, d = 1, w0 = 0.002, points = 1024, cap = 256 } = {}) {
    const inBytes = Math.max(4, x.byteLength);
    const ip = this.a.a_alloc(inBytes), pp = this.a.a_alloc(points * 4), lp = this.a.a_alloc(cap * 16), rp = this.a.a_alloc(16);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      const n = this.a.a_subspace(ip, x.length, m, order, esprit ? 1 : 0, d, w0, pp, points, lp, cap, rp);
      if (n < 0) throw new Error('too short for a subspace analysis');
      const pseudo = new Float32Array(this.mem, pp, points).slice();
      const l = new Float32Array(this.mem, lp, n * 4);
      const lines = Array.from({ length: n }, (_, i) => ({ omega: l[4 * i], damping: l[4 * i + 1], amplitude: l[4 * i + 2], phase: l[4 * i + 3] }));
      const [r, start, len, used] = new Uint32Array(this.mem, rp, 4);
      return { pseudo, lines, r, start, len, d: used };
    } finally {
      this.a.a_free(ip, inBytes); this.a.a_free(pp, points * 4); this.a.a_free(lp, cap * 16); this.a.a_free(rp, 16);
    }
  }

  // the tempo and the beats of a mono signal (a_beats): { tempo, bpm (beats per minute: the one the beats were sought
  // at, the one of the beats found; 0: none), beats: Uint32Array of samples }. The frame is a power of two.
  beats(x, rate, { frame = 2048, hop = frame / 4, startBpm = 120 } = {}) {
    const inBytes = Math.max(4, x.byteLength), cap = 1 + Math.floor(x.length / hop);
    const ip = this.a.a_alloc(inBytes), bp = this.a.a_alloc(cap * 4), op = this.a.a_alloc(16);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      const n = this.a.a_beats(ip, x.length, rate, frame, hop, startBpm, bp, cap, op);
      if (n < 0) throw new Error('beats: the frame must be a power of two, the hop and the rate positive');
      const [tempo, bpm] = new Float64Array(this.mem, op, 2);
      return { tempo, bpm, beats: new Uint32Array(this.mem, bp, n).slice() };
    } finally {
      this.a.a_free(ip, inBytes); this.a.a_free(bp, cap * 4); this.a.a_free(op, 16);
    }
  }

  // the notes of a mono signal where several sound together (a_notes: a piano, a guitar): { notes: [{ start, end
  //   (samples), midi, pitch (fractional MIDI, as fitted), level (dB), stiffness (the string's inharmonicity B) }],
  //   tuning (cents from A4 = 440 Hz), frames, found (the notes found: more than notes.length past `cap`) }.
  //   lo … hi: the notes looked for (MIDI); floorDb: a note starts that far under the loudest around it; a4: the
  //   A4 the keys are named from (Hz; 0: the instrument's own, within a quarter tone of 440). The tuning is the
  //   one fitted: the keys are on that grid.
  multipitch(x, rate, { lo = 21, hi = 108, floorDb = -20, stiff = true, a4 = 0, cap = 16384 } = {}) {
    const inBytes = Math.max(4, x.byteLength);
    const ip = this.a.a_alloc(inBytes), np = this.a.a_alloc(cap * 48), op = this.a.a_alloc(24);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      const n = this.a.a_notes(ip, x.length, rate, lo, hi, floorDb, stiff ? 1 : 0, a4, np, cap, op);
      if (n < 0) throw new Error('notes: the rate must be positive, the range within 0 – 127, the floor under 0 dB, A4 within an octave of 440 Hz');
      const v = new Float64Array(this.mem, np, n * 6), [tuning, frames, found] = new Float64Array(this.mem, op, 3);
      const notes = Array.from({ length: n }, (_, i) => ({ start: v[6 * i], end: v[6 * i + 1], midi: v[6 * i + 2], pitch: v[6 * i + 3], level: v[6 * i + 4], stiffness: v[6 * i + 5] }));
      return { notes, tuning, frames, found };
    } finally {
      this.a.a_free(ip, inBytes); this.a.a_free(np, cap * 48); this.a.a_free(op, 24);
    }
  }

  // the F0 path by pYIN (frames centred on t·hop) and its notes: { f0: Float32Array (NaN unvoiced), vp: Float32Array
  //   (voiced probability), notes: [{ start, end, midi, pitch }] (frames; pitch in fractional MIDI re 440 Hz),
  //   tuning (cents from A4 = 440 Hz: the grid the notes are cut and named on) }. a4: that grid's A4 in Hz, or 0
  //   for the path's own tuning (within a quarter tone of 440).
  pyin(x, rate, { fmin = 65.41, fmax = 2093, frame = 2048, hop = frame / 4, minNote = 5, a4 = 0, cap = 4096 } = {}) {
    const inBytes = Math.max(4, x.byteLength), frames = 1 + Math.floor((x.length + 2 * Math.floor(frame / 2) - frame) / hop);
    const ip = this.a.a_alloc(inBytes), fp = this.a.a_alloc(frames * 4), vp = this.a.a_alloc(frames * 4), np = this.a.a_alloc(cap * 16), kp = this.a.a_alloc(4), gp = this.a.a_alloc(8);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      const n = this.a.a_pyin(ip, x.length, rate, fmin, fmax, frame, hop, minNote, a4, fp, vp, np, cap, kp, gp);
      if (n < 0) throw new Error('pYIN: the frame is too short for the lowest note, the range is outside 0 – Nyquist, or A4 is not within an octave of 440 Hz');
      const k = new Uint32Array(this.mem, kp, 1)[0], nb = new Float32Array(this.mem, np, k * 4);
      const notes = Array.from({ length: k }, (_, i) => ({ start: nb[4 * i], end: nb[4 * i + 1], midi: nb[4 * i + 2], pitch: nb[4 * i + 3] }));
      return { f0: new Float32Array(this.mem, fp, n).slice(), vp: new Float32Array(this.mem, vp, n).slice(), notes, tuning: new Float64Array(this.mem, gp, 1)[0] };
    } finally {
      this.a.a_free(ip, inBytes); this.a.a_free(fp, frames * 4); this.a.a_free(vp, frames * 4); this.a.a_free(np, cap * 16); this.a.a_free(kp, 4); this.a.a_free(gp, 8);
    }
  }

  // Welch spectrum (dBFS, n/2 + 1 values), frames every `hop` samples (n/2: 50 % overlap); `.frames`: how many
  // the real cepstrum of x from its Welch spectrum (as spectrum()): n/2 + 1 values, q = 0 … n/2 samples
  cepstrum(x, n, window = 0, hop = n / 2) {
    const ip = this.a.a_alloc(Math.max(4, x.byteLength)), op = this.a.a_alloc((n / 2 + 1) * 4);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      const frames = this.a.a_cepstrum(ip, x.length, n, Math.max(1, Math.min(n, Math.round(hop))), window, op);
      if (frames < 0) throw new Error('bad cepstrum size');
      const out = new Float32Array(this.mem, op, n / 2 + 1).slice();
      out.frames = frames;
      return out;
    } finally {
      this.a.a_free(ip, Math.max(4, x.byteLength)); this.a.a_free(op, (n / 2 + 1) * 4);
    }
  }
  spectrum(x, n, window = 0, hop = n / 2) {
    const inBytes = Math.max(4, x.byteLength), outN = n / 2 + 1;
    const ip = this.a.a_alloc(inBytes), op = this.a.a_alloc(outN * 4);
    try {
      new Float32Array(this.mem, ip, x.length).set(x);
      const frames = this.a.a_spectrum(ip, x.length, n, Math.max(1, Math.min(n, Math.round(hop))), window, op);
      if (frames < 0) throw new Error('bad spectrum size');
      const out = new Float32Array(this.mem, op, outN).slice();
      out.frames = frames;
      return out;
    } finally {
      this.a.a_free(ip, inBytes);
      this.a.a_free(op, outN * 4);
    }
  }
}

// Samples (at 48 kHz) of one Opus packet, from its TOC byte (RFC 6716, 3.1): needed for Ogg granule positions.
export function opusPacketSamples(p) {
  if (!p.length) return 0;
  const toc = p[0], config = toc >> 3;
  let frame; // in 48 kHz samples
  if (config < 12) frame = [480, 960, 1920, 2880][config & 3];       // SILK: 10, 20, 40, 60 ms
  else if (config < 16) frame = [480, 960][config & 1];               // hybrid: 10, 20 ms
  else frame = [120, 240, 480, 960][config & 3];                      // CELT: 2.5, 5, 10, 20 ms
  const code = toc & 3;
  const count = code === 0 ? 1 : code === 3 ? (p[1] ?? 0) & 63 : 2;
  return frame * count;
}
