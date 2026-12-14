// engine-worker.js — the engine thread: instantiates editor.wasm (compiled once by the page and posted here), owns
// every PCM buffer, answers the page's requests ({id, op, args} → {id, ok, value | error}), feeds the player
// worklet through its own MessagePort (blocks of audio kept about half a second ahead, no SharedArrayBuffer), and
// encodes Opus with WebCodecs. The analyses (analysis.wasm) run in threads of their own (analysis-worker.js, started
// by the page at the first view that needs one): this worker plans a job, cuts the samples it needs, and gives it
// to one of them — a tile's columns shared between them all — so the sound is never kept waiting by a view.
// The open sounds are kept for the next visit in the browser's storage for this site (store.js): saved a moment
// after each change, brought back when the page opens.
import { instantiate, Editor, Analysis, opusPacketSamples, tileHalo, tileParts, joinParts } from './wasm-api.js';
import { Store } from './store.js';

let ed = null;
let an = null, anLoading = null;
const projects = new Map(); // pid → { rate, nch, key (what it is kept under) }

// ---- kept for the next visit ----
let store = null; // null: nothing is kept (not asked for, another tab has the storage, or the browser has none)
let mine = null; // the storage once opened: its lock is held for this worker's life, so it stays while keeping is off
let restoring = null; // while the kept sounds come back the other requests wait (a sound opened meanwhile would take a kept one's place)
const touched = new Set();
let saveTimer = 0, saidFull = false;
const newKey = () => `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
// a project changed: saved once it has been still for half a second
function touch(pid) {
  if (!store || !projects.has(pid)) return;
  touched.add(pid);
  clearTimeout(saveTimer);
  saveTimer = setTimeout(flush, 500);
}
function flush() {
  clearTimeout(saveTimer);
  for (const pid of touched) {
    const key = projects.get(pid)?.key;
    if (key) store?.save(key, pid, () => projects.get(pid)?.key === key).catch(notKept);
  }
  touched.clear();
}
// a save that failed: said once when the storage is full (the page tells the person), else left for the next
function notKept(err) {
  if (err?.name !== 'QuotaExceededError' || saidFull) return;
  saidFull = true;
  self.postMessage({ type: 'store', full: true });
}
// the storage opened and what it holds brought back: [{ pid, …info, ui }] in the page's order, and the one shown.
// Asked while sounds are open already (keeping switched on again), it starts empty and takes those.
function restore() {
  restoring = (async () => {
    mine ??= await Store.open(ed);
    store = mine;
    saidFull = false;
    if (!store) return { on: false, kept: [], active: -1 };
    if (projects.size) {
      await store.clear();
      for (const pid of projects.keys()) touch(pid);
      return { on: true, kept: [], active: -1 };
    }
    const { kept, active } = await store.restore();
    const out = kept.map(({ key, pid, ui }) => {
      const info = ed.info(pid);
      projects.set(pid, { rate: info.rate, nch: info.channels, key });
      return { pid, ...info, ui };
    });
    return { on: true, kept: out, active: kept.findIndex((k) => k.key === active) };
  })();
  return restoring.finally(() => { restoring = null; });
}

// this worker's own instance of analysis.wasm: what a job will cost and need (cost, segment, the wavelet's reach,
// a quick benchmark), and the analyses themselves when there is no analysis worker
let anModule = null;
async function analysis() {
  // the analysis keeps no state: after a panic a fresh instance takes over
  if (an?.a.broken) { an = null; anLoading = null; }
  if (an) return an;
  anLoading ??= (async () => {
    anModule ??= await WebAssembly.compileStreaming(fetch(new URL('analysis.wasm', import.meta.url)));
    an = new Analysis(await instantiate(anModule));
    return an;
  })();
  return anLoading;
}

// ---- the analysis workers ----
// Each takes one job at a time; the others wait here, so a job a newer one replaces (the tile of a view scrolled
// again) is dropped before it starts. run() → { value, ms (the job's own time), frames? }.
const pool = []; // { port, job }
const waiting = []; // { id, method, args, transfer, tag, res, rej }
let jobs = 0;
function pump() {
  for (const w of pool) {
    if (w.job || !waiting.length) continue;
    w.job = waiting.shift();
    w.port.postMessage({ id: w.job.id, method: w.job.method, args: w.job.args }, w.job.transfer);
  }
}
async function run(method, args, transfer = [], tag = null) {
  if (!pool.length) { // no thread of their own: here, as before
    const A = await analysis(), t0 = performance.now(), value = A[method](...args);
    return { value, ms: performance.now() - t0, frames: value?.frames };
  }
  return new Promise((res, rej) => {
    waiting.push({ id: ++jobs, method, args, transfer, tag, res, rej });
    pump();
  });
}
// the waiting jobs of `tag` are no longer wanted
function drop(tag) {
  for (let i = waiting.length - 1; i >= 0; i--) if (waiting[i].tag === tag) waiting.splice(i, 1)[0].rej(new Error('replaced by a newer request'));
}
function addWorker(port) {
  const w = { port, job: null };
  port.onmessage = ({ data }) => {
    const job = w.job;
    w.job = null;
    if (job?.id === data.id) { if (data.ok) job.res(data); else job.rej(new Error(data.error)); }
    pump();
  };
  pool.push(w);
}

// ---- playback: the worker renders, the worklet plays ----
let port = null; // MessagePort to the player worklet
let play = null; // { pid, pos, from, end, rate, loop }
let queued = 0;
let replace = false; // the next block replaces what the worklet holds (a change heard at once), crossfaded
const BLOCK = 2048;
// rendered ahead of the ear: a margin for what this worker does besides (an effect rendered, a file opened); a
// change of the sound does not wait for it: rewind() renders again from where the ear is
const AHEAD = 0.5;

function fill() {
  if (!play || !port) return;
  const ahead = play.rate * AHEAD;
  while (play && queued < ahead) {
    if (play.loop && play.pos >= play.end) play.pos = play.from; // the loop: back to its start, seamless
    const n = Math.min(BLOCK, play.end - play.pos);
    if (n <= 0) {
      port.postMessage({ type: 'end' });
      play = null;
      break;
    }
    const { nch } = projects.get(play.pid);
    const x = ed.render(play.pid, play.pos, n, nch);
    const l = x.slice(0, n);
    const r = nch > 1 ? x.slice(n, 2 * n) : l.slice();
    port.postMessage({ type: 'chunk', at: play.pos, l, r, replace }, [l.buffer, r.buffer]);
    replace = false;
    play.pos += n;
    queued += n;
  }
}

// what is heard changed (an effect, an edit, undo, the monitor): what was rendered ahead is replaced, from where the
// ear is, by the sound as it is now; the worklet crossfades from the old to the new (no click, no gap)
function rewind() {
  if (!play || !port) return;
  let at = play.pos - queued;
  if (at < play.from) at += play.end - play.from; // queued blocks from before the loop's turn
  queued = 0;
  replace = true;
  play.pos = Math.max(play.from, Math.min(at, play.end));
  fill();
}
// an operation that changes the sound of project `pid`: heard at once if it is the one playing
const changes = (f) => (pid, ...a) => { const r = f(pid, ...a); if (play?.pid === pid) rewind(); touch(pid); return r; };

function stop() {
  play = null;
  queued = 0;
  port?.postMessage({ type: 'flush' });
}

// ---- Opus export with WebCodecs ----
async function exportOpus(pid, a, b, bitrate) {
  if (typeof AudioEncoder === 'undefined') throw new Error('Opus export needs WebCodecs (AudioEncoder), not available in this browser');
  const { rate, nch } = projects.get(pid);
  const channels = Math.min(2, nch);
  const config = { codec: 'opus', sampleRate: 48000, numberOfChannels: channels, bitrate };
  const support = await AudioEncoder.isConfigSupported(config);
  if (!support.supported) throw new Error('this browser cannot encode Opus');
  const pcm = ed.render48k(pid, a, b, nch).slice(0, channels);
  const total = pcm[0].length;
  const packets = [];
  let preskip = 312, failure = null;
  const encoder = new AudioEncoder({
    output: (chunk, meta) => {
      const d = meta?.decoderConfig?.description;
      if (d && d.byteLength >= 12) { // an OpusHead: its pre-skip is the encoder's own
        const v = new DataView(d instanceof ArrayBuffer ? d : d.buffer, d.byteOffset ?? 0);
        if (v.getUint32(0) === 0x4f707573) preskip = v.getUint16(10, true);
      }
      const p = new Uint8Array(chunk.byteLength);
      chunk.copyTo(p);
      packets.push(p);
    },
    error: (e) => { failure = e; },
  });
  encoder.configure(config);
  const step = 48000;
  for (let i = 0; i < total; i += step) {
    const n = Math.min(step, total - i);
    const data = new Float32Array(n * channels);
    for (let c = 0; c < channels; c++) data.set(pcm[c].subarray(i, i + n), c * n);
    const frame = new AudioData({ format: 'f32-planar', sampleRate: 48000, numberOfFrames: n, numberOfChannels: channels, timestamp: Math.round(i * 1e6 / 48000), data });
    encoder.encode(frame);
    frame.close();
  }
  await encoder.flush();
  encoder.close();
  if (failure) throw failure;
  ed.oggBegin(channels, rate, preskip);
  for (const p of packets) ed.oggPacket(p, opusPacketSamples(p));
  return ed.oggFinish(total);
}

// ---- time-frequency tiles, with their pre-diagnosis ----
// speed: operations per ms on this machine, per method (each has its own mix of FFTs, divisions and memory
// traffic), measured on every tile drawn (moving average), starting from a quick benchmark when analysis.wasm
// loads. A tile whose estimate exceeds the budget gets fewer columns, or is declined.
let speed = null;
const speeds = new Map();

// the spectrum's subspace lines: the order code, 0 MDL, 1 AIC, k ≥ 2 → k − 1 sinusoids
const orderCode = (o) => (o.order === 'aic' ? 1 : o.order === 'set' ? 1 + Math.max(1, o.sines ?? 4) : 0);

function param(o) {
  const m = o.method ?? 0;
  return m === 4 || m === 5 ? wavelet(o) : m === 7 ? Math.min(o.smooth ?? 256, o.win) : m === 13 ? o.sigma ?? 1 : 0;
}
// the wavelet of a scalogram, packed as tfr's cwt::Wavelet::unpack reads it: its code × 1000 + its setting (Morlet:
// ω0; the others: o.wparams[code], 0 for the engine's default)
const wavelet = (o) => { const k = o.wavelet ?? 0; return k ? k * 1000 + (o.wparams?.[k] ?? 0) : o.omega0 ?? 6; };
// the speed of a method (per wavelet for the scalograms: Morlet's is computed by a recurrence, the others are not)
const speedKey = (o) => (o.method === 4 || o.method === 5 ? `${o.method}.${o.wavelet ?? 0}` : o.method ?? 0);

// a few columns of `method` on a synthetic signal, timed: operations per ms (a few ms of work)
function bench(A, method, p, len, rows) {
  const rate = 48000;
  len = Math.min(len, 2048);
  const seg = A.segment(method, p, len);
  const cols = Math.max(4, Math.min(48, Math.floor(400000 / seg)));
  const frames = new Float32Array(cols * seg).map((_, i) => Math.sin(i * 0.37) * 0.5 + Math.sin(i * 0.011) * 0.3);
  const t0 = performance.now();
  A.tile(frames, cols, len, { t0: 0, t1: cols * len, rate, height: rows, method, p });
  const ms = Math.max(0.2, performance.now() - t0);
  return A.cost(method, p, len, cols, rows, { rate }) / ms;
}

function calibrate(A) {
  speed = bench(A, 1, 0, 1024, 128);
}

const paint = (levels, lut) => {
  const px = new Uint32Array(levels.length);
  for (let i = 0; i < levels.length; i++) px[i] = lut[levels[i]];
  return px;
};

// levels through the page's colormap (256 RGBA as Uint32) → pixels, row 0 = top, ready for an ImageData. The
// columns are shared between the analysis workers (tileParts): the budget is the time the view waits, so with k
// workers it holds about k times the columns. A view's tile still waiting when it asks for another is dropped.
async function tile(pid, a, b, cols, height, o, lut, budgetMs = 350) {
  if (o.method === 8) return hhtTile(pid, a, b, cols, height, o, lut, budgetMs);
  if (o.method === 12 || o.method === 15) { // pitch and notes (12), several notes at once (15)
    const notes = o.method === 12 ? pitchOf : chordsOf;
    // drawn as a piano roll: the notes alone, no spectrogram to compute; else a spectrogram under them
    if (o.roll) return { roll: true, cols, ms: 0, pitch: await notes(pid, a, b, o, budgetMs) };
    const t = await tile(pid, a, b, cols, height, { ...o, method: 0 }, lut, budgetMs);
    return { ...t, pitch: await notes(pid, a, b, o, budgetMs) };
  }
  const A = await analysis();
  if (speed === null) calibrate(A);
  const { rate } = projects.get(pid);
  const method = o.method ?? 0, p = param(o), len = o.win;
  const axis = { rate, fmin: o.fmin, fmax: o.fmax ?? rate / 2, scale: o.scale };
  const key = speedKey(o);
  if (!speeds.has(key)) speeds.set(key, bench(A, method, p, len, Math.min(height, 200))); // first use: measure it
  const sp = speeds.get(key);
  const k = Math.max(1, pool.length), partsOf = (n) => tileParts(n, k, tileHalo(method, len, (b - a) / n));
  // the wait for n columns: the widest part's work (one thread's time: the cost over the speed)
  const waitMs = (n) => (A.cost(method, p, len, n, height, axis) / sp) * (Math.max(...partsOf(n).map((q) => q.e1 - q.e0)) / n);
  const fullMs = waitMs(cols);
  // a scalogram: the lowest frequency its wavelet fits in the frame for (Hz; the rows below stay empty)
  const lowHz = method === 4 || method === 5 ? (A.waveletReach(p) * rate) / (Math.PI * len) : undefined;
  let use = cols;
  if (fullMs > budgetMs) {
    use = Math.floor(cols * budgetMs / fullMs);
    if (use < Math.min(48, cols)) return { tooHeavy: true, fullMs, cols, lowHz };
  }
  const seg = A.segment(method, p, len), tag = `tile:${o.id ?? pid}`;
  drop(tag);
  const frames = ed.columns(pid, a, b, use, seg, o.chan ?? -1);
  const parts = partsOf(use), opts = { t0: a, t1: b, rate, height, ...axis, floorDb: o.floorDb, topDb: o.topDb, window: o.window, method, p };
  const t0 = performance.now();
  const done = await Promise.all(parts.map((q) => {
    const part = parts.length === 1 ? frames : frames.slice(q.e0 * seg, q.e1 * seg);
    return run('tile', [part, q.e1 - q.e0, len, { ...opts, c0: q.e0, total: use }], [part.buffer], tag);
  }));
  const ms = Math.max(0.1, performance.now() - t0);
  const levels = parts.length === 1 ? done[0].value : joinParts(parts, done.map((d) => d.value), use, height);
  // the speed of one thread: the columns computed (the parts' margins too) over the threads' own time
  const computed = parts.reduce((n, q) => n + q.e1 - q.e0, 0), work = Math.max(0.1, done.reduce((t, d) => t + d.ms, 0));
  const measured = A.cost(method, p, len, computed, height, axis) / work;
  speeds.set(key, 0.6 * sp + 0.4 * measured);
  return { px: paint(levels, lut), lv: levels, cols: use, rows: height, ms, fullMs, estMs: fullMs * use / cols, reduced: use < cols, lowHz, threads: parts.length };
}

// ---- pitch (pYIN) ----
// The F0 path of the visible range, kept until the range, the settings or the sound change; its work is estimated
// beforehand (frames × pitch states, timed on each run) and declined past the budget.
let pyinMsPerUnit = 4e-6; // ms per frame × state, a first guess for WebAssembly
let pitchKept = null;
async function pitchOf(pid, a, b, o, budgetMs) {
  const { rate } = projects.get(pid);
  const fmin = o.pitchMin ?? 65.41, fmax = Math.min(o.pitchMax ?? 2093, rate / 2), frame = o.pitchFrame ?? 2048, hop = frame / 4;
  const key = JSON.stringify([pid, o.ver ?? 0, a, b, o.chan ?? -1, fmin, fmax, frame, o.a4 || 0]);
  if (pitchKept?.key === key) return pitchKept.value;
  const frames = 1 + Math.floor((b - a) / hop), states = 2 * (Math.floor(120 * Math.log2(fmax / fmin)) + 1);
  const work = frames * states, estMs = work * pyinMsPerUnit;
  if (estMs > Math.max(budgetMs, 600) * 2) return { tooHeavy: true, estMs };
  const x = ed.signal(pid, a, b - a, o.chan ?? -1);
  const { value: r, ms } = await run('pyin', [x, rate, { fmin, fmax, frame, hop, minNote: Math.max(3, Math.round((0.06 * rate) / hop)), a4: o.a4 || 0 }], [x.buffer]);
  pyinMsPerUnit = 0.5 * pyinMsPerUnit + 0.5 * (ms / work);
  const value = { ...r, a0: a, hop, ms, fmin, fmax };
  pitchKept = { key, value };
  return value;
}

// ---- several notes at once (tfr::multipitch) ----
// The model keeps the spectrogram of all it reads: five minutes at most. Its work goes as the sound's length (timed
// on each run). A view reads the whole sound once when that fits in thirty times its budget (the notes are then
// there at every zoom, until the sound changes), else the part in view and two seconds around it.
const CHORDS_LONGEST = 300; // seconds
let chordsMsPerSec = 35; // a first guess for WebAssembly
let chordsKept = null;
// the notes of [a, b), in frames of the sound: { start, end, midi, pitch, level, stiffness }, and the tuning
async function chords(pid, a, b, o) {
  const { rate } = projects.get(pid), x = ed.signal(pid, a, b - a, o.chan ?? -1);
  const { value: r, ms } = await run('multipitch', [x, rate, { floorDb: o.notesFloor ?? -20, stiff: o.notesStiff !== false, a4: o.a4 || 0 }], [x.buffer]);
  if (b - a > rate) chordsMsPerSec = 0.5 * chordsMsPerSec + 0.5 * (ms * rate) / (b - a);
  return { notes: r.notes.map((n) => ({ ...n, start: a + n.start, end: a + n.end })), tuning: r.tuning, ms };
}
async function chordsOf(pid, a, b, o, budgetMs) {
  const { rate } = projects.get(pid), len = ed.len(pid), allow = Math.max(budgetMs, 350) * 30;
  const fits = (n) => n <= CHORDS_LONGEST * rate && (n / rate) * chordsMsPerSec <= allow;
  let [from, to] = [0, len];
  if (!fits(len)) [from, to] = [Math.max(0, Math.floor(a - 2 * rate)), Math.min(len, Math.ceil(b + 2 * rate))];
  if (to <= from) return { notes: [], a0: 0, hop: 1, ms: 0 };
  if (!fits(to - from)) return { tooHeavy: true, estMs: ((to - from) / rate) * chordsMsPerSec };
  const key = JSON.stringify([pid, o.ver ?? 0, from, to, o.chan ?? -1, o.notesFloor ?? -20, o.notesStiff !== false, o.a4 || 0]);
  if (chordsKept?.key === key) return chordsKept.value;
  // the notes' times are frames of the sound: a hop of one from 0, as the view reads pYIN's
  const value = { ...(await chords(pid, from, to, o)), a0: 0, hop: 1, whole: from === 0 && to === len };
  chordsKept = { key, value };
  return value;
}

// ---- tempo and beats, the notes of a stretch (asked once, on a command: no budget, but no more than half an hour) ----
const LONGEST = 1800; // seconds
function stretch(pid, a, b, what) {
  const { rate } = projects.get(pid);
  if (b - a > LONGEST * rate) throw new Error(`${what}: half an hour at most (select a part)`);
  return rate;
}
// the tempo and the beats of [a, b) of the sound as processed (the channels' mean): frames of about 46 ms every
// 12 ms, whatever the rate; the beats in frames of the sound
async function beatsOf(pid, a, b) {
  const rate = stretch(pid, a, b, 'Tempo');
  const hop = 2 ** Math.max(4, Math.round(Math.log2(rate * 0.0116))), x = ed.signal(pid, a, b - a, -1);
  const { value: r } = await run('beats', [x, rate, { frame: 4 * hop, hop }], [x.buffer]);
  return { tempo: r.tempo, bpm: r.bpm, beats: Array.from(r.beats, (v) => a + v) };
}
// the notes of [a, b), in frames of the sound: { start, end, midi, pitch }, by pYIN (one voice), or with `o.chords`
// where several sound together ({ …, level, stiffness } too; five minutes at most)
async function notesOf(pid, a, b, o = {}) {
  if (o.chords) {
    if (b - a > CHORDS_LONGEST * projects.get(pid).rate) throw new Error('Chords: five minutes at most (select a part)');
    return (await chords(pid, a, b, o)).notes;
  }
  const rate = stretch(pid, a, b, 'Notes');
  const fmin = o.pitchMin ?? 65.41, fmax = Math.min(o.pitchMax ?? 2093, rate / 2), frame = o.pitchFrame ?? 2048, hop = frame / 4;
  const x = ed.signal(pid, a, b - a, o.chan ?? -1);
  const { value: r } = await run('pyin', [x, rate, { fmin, fmax, frame, hop, minNote: Math.max(3, Math.round((0.06 * rate) / hop)), a4: o.a4 || 0, cap: 65536 }], [x.buffer]);
  return r.notes.map((n) => ({ start: a + n.start * hop, end: a + n.end * hop, midi: n.midi, pitch: n.pitch }));
}

// ---- empirical modes ----
// The decomposition of the visible range, with a tenth more on each side (the modes' ends are less sure), is kept
// until the range, the settings or the sound change: the lanes and the Hilbert-Huang spectrum are drawn from it.
// Its work is estimated beforehand (samples × siftings, timed on each run) and declined past the budget.
let emdMsPerUnit = 3e-5; // ms per sample-sifting, a first guess for WebAssembly
let kept = null; // { key, a0, n, rows, modes, ms, estMs }
let sifting = null; // { key, promise }: the decomposition under way (the lanes and the spectrum may both ask for it)
const emdOpts = (o) => ({ kind: o.emd ?? 0, sift: o.sift ?? 1, k: o.siftK ?? 10, maxModes: o.maxModes ?? 0, trials: o.trials ?? 20, noise: o.noise ?? 0.2 });

async function decomposition(pid, a, b, o, budgetMs) {
  const A = await analysis();
  const margin = Math.round((b - a) * 0.1), len = ed.len(pid);
  const a0 = Math.max(0, a - margin), n = Math.min(len, b + margin) - a0;
  const eo = emdOpts(o), chan = o.chan ?? -1;
  const key = JSON.stringify([pid, o.ver ?? 0, a0, n, chan, eo]);
  if (kept?.key === key) return { ...kept, cached: true };
  const work = A.emdWork(n, eo), estMs = work * emdMsPerUnit;
  if (n < 16) return { tooHeavy: false, rows: 0, n, a0, modes: new Float32Array(0), ms: 0, estMs };
  if (estMs > budgetMs) return { tooHeavy: true, fullMs: estMs };
  if (sifting?.key === key) return sifting.promise;
  const x = ed.signal(pid, a0, n, chan);
  const promise = run('emd', [x, eo], [x.buffer]).then(({ value, ms }) => {
    emdMsPerUnit = 0.5 * emdMsPerUnit + 0.5 * (ms / work);
    kept = { key, a0, n, rows: value.rows, modes: value.modes, ms, estMs };
    return kept;
  }).finally(() => { if (sifting?.key === key) sifting = null; });
  sifting = { key, promise };
  return promise;
}

// one lane per mode over [a, b): min / max per bin, each mode scaled to its own peak; and per mode its RMS and mean
// instantaneous frequency (Hz) over [a, b)
async function modes(pid, a, b, bins, o, budgetMs = 2500) {
  const d = await decomposition(pid, a, b, o, budgetMs);
  if (d.tooHeavy) return d;
  const off = a - d.a0, len = Math.min(b, d.a0 + d.n) - a;
  const info = d.rows ? (await run('emdInfo', [d.modes, d.rows, d.n, off, len, projects.get(pid).rate])).value : [];
  const pk = new Float32Array(d.rows * bins * 2), lanes = [];
  for (let r = 0; r < d.rows; r++) {
    const m = d.modes.subarray(r * d.n + off, r * d.n + off + len);
    let peak = 0;
    for (let i = 0; i < len; i++) peak = Math.max(peak, Math.abs(m[i]));
    const k = peak > 0 ? 1 / peak : 0;
    for (let j = 0; j < bins; j++) {
      const i0 = Math.floor((j * len) / bins), i1 = Math.max(i0 + 1, Math.floor(((j + 1) * len) / bins));
      let lo = Infinity, hi = -Infinity;
      for (let i = i0; i < Math.min(i1, len); i++) { const v = m[i]; if (v < lo) lo = v; if (v > hi) hi = v; }
      pk[(r * bins + j) * 2] = lo === Infinity ? 0 : lo * k;
      pk[(r * bins + j) * 2 + 1] = hi === -Infinity ? 0 : hi * k;
    }
    lanes.push({ rms: info[2 * r], hz: info[2 * r + 1], peak });
  }
  return { pk, bins, lanes, ms: d.ms, estMs: d.estMs, cached: !!d.cached };
}

// the Hilbert-Huang spectrum: the modes' instantaneous energy at their instantaneous frequency, on the tile's grid
async function hhtTile(pid, a, b, cols, height, o, lut, budgetMs) {
  const d = await decomposition(pid, a, b, o, budgetMs);
  if (d.tooHeavy) return { tooHeavy: true, fullMs: d.fullMs, cols };
  const { rate } = projects.get(pid);
  const t0 = performance.now();
  const levels = d.rows > 1
    ? (await run('hht', [d.modes, d.rows - 1, d.n, d.a0, cols, { t0: a, t1: b, rate, height, fmin: o.fmin, fmax: o.fmax ?? rate / 2, scale: o.scale, floorDb: o.floorDb, topDb: o.topDb }])).value
    : new Uint8Array(cols * height);
  const ms = performance.now() - t0 + d.ms; // what the view costs: its decomposition (kept) and its drawing
  return { px: paint(levels, lut), lv: levels, cols, rows: height, ms, fullMs: ms, estMs: d.estMs, reduced: false };
}

// ---- instantaneous amplitude and frequency ----
// One component of the visible range (a band of frequencies picks it), demodulated by the analytic signal or the
// Teager-Kaiser operator: per column, the component's min and max, its amplitude and its frequency (Hz, NaN where
// there is none). A tenth more on each side is analysed (the ends of an FFT are less sure). The work is one FFT
// each way of the stretch (none for Teager-Kaiser on the whole band): past INST_MAX samples the view declines.
const INST_MAX = 1 << 22;
let instMsPerSample = 4e-5; // a first guess, timed on each run
async function inst(pid, a, b, bins, o) {
  const { rate } = projects.get(pid);
  const margin = Math.round((b - a) * 0.1), len = ed.len(pid);
  const a0 = Math.max(0, a - margin), n = Math.min(len, b + margin) - a0;
  const lo = Math.max(0, (o.lo ?? 0) / rate), hi = Math.min(0.5, (o.hi ?? rate / 2) / rate);
  const estMs = n * instMsPerSample;
  if (n > INST_MAX) return { tooHeavy: true, fullMs: estMs };
  if (n < 8) return { v: new Float32Array(bins * 4).fill(NaN), bins, peak: 0, ms: 0 };
  const x = ed.signal(pid, a0, n, o.chan ?? -1);
  const { value: r, ms } = await run('inst', [x, { method: o.demod ?? 0, lo, hi: hi > lo ? hi : 0.5, off: a - a0, len: Math.min(b, a0 + n) - a, bins }], [x.buffer]);
  instMsPerSample = 0.5 * instMsPerSample + 0.5 * (ms / n);
  for (let j = 0; j < bins; j++) r.v[4 * j + 3] *= rate; // cycles / sample → Hz
  return { ...r, bins, ms };
}

// the subspace analysis of [a, b) (its central SUB_MAX samples at most: the model is of a steady sound): the MUSIC
// pseudospectrum from 20 Hz, and the lines (Hz, dBFS at the start of the stretch they are fitted on, decay time) by
// root-MUSIC or ESPRIT. Band by band (tfr::subspace::banded), each band decimated to 1.25 kHz at least (by 32 at
// 44.1 and 48 kHz; the engine takes less when a band would not hold four snapshots: by 16 for m = 128): the m
// samples of a snapshot then last about 46 ms, enough to tell lines 20 to 30 Hz apart (a hum's harmonics beside a
// voice's). a0, n: the stretch the lines are fitted on (the middle three quarters of what is read, when in bands);
// d: the decimation used
const SUB_MAX = 16384;
const subDecimation = (rate) => 2 ** Math.max(0, Math.floor(Math.log2(rate / 1250)));
async function subspace(pid, a, b, o, which = -1) {
  const { rate } = projects.get(pid);
  const n = Math.min(b - a, SUB_MAX), first = a + Math.floor((b - a - n) / 2);
  if (n < 64) return null;
  const t0 = performance.now();
  const w0 = (2 * Math.PI * 20) / rate;
  const x = ed.signal(pid, first, n, which);
  const { value: res } = await run('subspace', [x, { m: o.subM ?? 64, order: orderCode(o), esprit: o.lines === 'esprit', d: subDecimation(rate), w0, points: 1024 }], [x.buffer]);
  return {
    ...res, a0: first + res.start, n: res.len, w0, ms: performance.now() - t0,
    lines: res.lines.map((l) => ({ hz: (l.omega * rate) / (2 * Math.PI), db: 20 * Math.log10(Math.max(1e-12, l.amplitude)), tau: l.damping > 1e-7 ? 1 / (l.damping * rate) : Infinity })),
  };
}

// the Welch spectrum of [a, b) of one signal made from the channels (which: as for the tiles' columns), frames
// overlapping by `overlap` (0 to 0.9): { db, frames, len, hop }
async function spectrum(pid, a, b, n, window, which = -1, overlap = 0.5) {
  const len = Math.min(b - a, 48000 * 120); // up to 2 minutes of the selection
  const hop = Math.max(1, Math.round(n * (1 - overlap)));
  const x = ed.signal(pid, a, len, which);
  const { value: db, frames } = await run('spectrum', [x, n, window, hop], [x.buffer]);
  return { db, frames, len, hop };
}

// the real cepstrum of [a, b), its frames as the spectrum's: { c, frames, len, hop }
async function cepstrum(pid, a, b, n, window, which = -1, overlap = 0.5) {
  const len = Math.min(b - a, 48000 * 120);
  const hop = Math.max(1, Math.round(n * (1 - overlap)));
  const x = ed.signal(pid, a, len, which);
  const { value: c, frames } = await run('cepstrum', [x, n, window, hop], [x.buffer]);
  return { c, frames, len, hop };
}

// ---- requests ----
const ops = {
  catalog: () => ed.catalog(),
  filterDesign: (params, rate) => ed.filterDesign(params, rate),
  openWav: (bytes) => {
    const sid = ed.sourceWav(new Uint8Array(bytes));
    return newProject(ed.sourceRate(sid), ed.sourceChannels(sid), sid);
  },
  openPcm: (rate, chans) => newProject(rate, chans.length, ed.sourcePcm(rate, chans)),
  close: (pid) => {
    const key = projects.get(pid)?.key;
    ed.projectClose(pid);
    projects.delete(pid);
    touched.delete(pid);
    if (key) store?.forget(key).catch(() => {});
  },
  restore,
  // what the page says of its sounds ([{ pid, ui }] in their order: name, markers, view…) and which one is shown
  keep: (list, cur) => {
    if (touched.size) flush(); // asked at once when the page is left: the changes still waiting go first
    const said = list.map(({ pid, ui }) => ({ key: projects.get(pid)?.key, ui })).filter((x) => x.key);
    return store?.keep(said, projects.get(list[cur]?.pid)?.key ?? null).catch(notKept);
  },
  // nothing kept any more, now or later
  keepNothing: async () => { const s = store; store = null; touched.clear(); await s?.clear(); },
  info: (pid) => ed.info(pid),
  recipe: (pid) => ed.recipe(pid),
  peaks: (pid, a, b, bins) => ed.peaks(pid, a, b, bins, projects.get(pid).nch),
  samples: (pid, a, n) => ed.render(pid, a, n, projects.get(pid).nch),
  edit: changes((pid, op, a, b) => { ed[op](pid, a, b); return ed.info(pid); }),
  effect: changes((pid, a, b, id, params) => { ed.effect(pid, a, b, id, params); return ed.info(pid); }),
  setEffect: changes((pid, k, a, b, on, params, checkpoint) => { ed.setEffect(pid, k, a, b, on, params, checkpoint); return ed.info(pid); }),
  removeOp: changes((pid, k) => { ed.removeOp(pid, k); return ed.info(pid); }),
  setCrop: changes((pid, a, b, checkpoint) => { ed.setCrop(pid, a, b, checkpoint); return ed.info(pid); }),
  basePeaks: (pid, a, b, bins) => ed.basePeaks(pid, a, b, bins, projects.get(pid).nch),
  undo: changes((pid) => { ed.undo(pid); return ed.info(pid); }),
  redo: changes((pid) => { ed.redo(pid); return ed.info(pid); }),
  exportWav: (pid, a, b, bits) => ed.exportWav(pid, a, b, bits),
  // the sound as processed, at another rate: a new project (its own sound, its effects rendered in it)
  resample: (pid, to) => { const { nch } = projects.get(pid); return newProject(to, nch, ed.resampled(pid, 0, ed.len(pid), to)); },
  exportOpus,
  tile,
  modes,
  inst,
  spectrum,
  cepstrum,
  subspace,
  play: (pid, from, to, loop = false) => {
    stop();
    play = { pid, pos: from, from, end: Math.min(to, ed.len(pid)), rate: projects.get(pid).rate, loop };
    fill();
  },
  beats: beatsOf,
  notes: notesOf,
  setLoop: (on) => { if (play) play.loop = on; },
  setMonitor: (pid, which) => { ed.setMonitor(pid, which); rewind(); return ed.info(pid); },
  stop,
};

function newProject(rate, nch, sid) {
  const pid = ed.projectNew(rate, nch);
  ed.load(pid, sid); // what was opened: not an edit
  projects.set(pid, { rate, nch, key: newKey() });
  touch(pid);
  return { pid, ...ed.info(pid) };
}

self.onmessage = async (e) => {
  const m = e.data;
  if (m.type === 'init') {
    try {
      ed = new Editor(await instantiate(m.module));
      self.postMessage({ type: 'ready', catalog: ed.catalog() });
    } catch (err) {
      self.postMessage({ type: 'error', message: String(err?.message ?? err) });
    }
    return;
  }
  if (m.type === 'analysis') { // analysis.wasm compiled by the page, and the ports of its workers
    anModule ??= m.module;
    m.ports.forEach(addWorker);
    return;
  }
  if (m.type === 'player') { // a new worklet (the AudioContext was rebuilt at another rate)
    stop();
    port = m.port;
    port.onmessage = (ev) => {
      if (ev.data.type === 'consumed') {
        queued = Math.max(0, queued - ev.data.frames);
        fill();
      }
    };
    return;
  }
  const { id, op, args } = m;
  try {
    if (restoring && op !== 'restore') await restoring.catch(() => {});
    const value = await ops[op](...args);
    const transfer = value?.buffer instanceof ArrayBuffer ? [value.buffer] : value?.px?.buffer instanceof ArrayBuffer ? [value.px.buffer] : [];
    self.postMessage({ id, ok: true, value }, transfer);
  } catch (err) {
    self.postMessage({ id, ok: false, error: String(err?.message ?? err) });
  }
};
