// test_wasm.mjs — end-to-end smoke test of the real editor.wasm and analysis.wasm under Node, through the same
// wasm-api.js the page uses: import a WAV, edit, run every effect of the catalog, undo/redo, peaks, render, export
// WAV and Ogg, read the recipe, and draw a spectrogram tile of a chirp. Run: node web/test_wasm.mjs [wasm dir].
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Editor, Analysis, opusPacketSamples, tileHalo, tileParts, joinParts } from './ui/public/wasm-api.js';

const here = dirname(fileURLToPath(import.meta.url));
const dir = process.argv[2] ?? resolve(here, '../target/wasm32-unknown-unknown/release');
const ed = new Editor(await instantiate(readFileSync(resolve(dir, 'editor.wasm'))));
const an = new Analysis(await instantiate(readFileSync(resolve(dir, 'analysis.wasm'))));

// a stereo 16-bit WAV, 1 s at 44.1 kHz: 440 Hz left, 880 Hz right, at half scale
const rate = 44100, n = rate;
const wav = new DataView(new ArrayBuffer(44 + n * 4));
const w4 = (o, s) => [...s].forEach((c, i) => wav.setUint8(o + i, c.charCodeAt(0)));
w4(0, 'RIFF'); wav.setUint32(4, 36 + n * 4, true); w4(8, 'WAVEfmt '); wav.setUint32(16, 16, true);
wav.setUint16(20, 1, true); wav.setUint16(22, 2, true); wav.setUint32(24, rate, true); wav.setUint32(28, rate * 4, true);
wav.setUint16(32, 4, true); wav.setUint16(34, 16, true); w4(36, 'data'); wav.setUint32(40, n * 4, true);
for (let i = 0; i < n; i++) {
  wav.setInt16(44 + i * 4, Math.round(16383 * Math.sin(2 * Math.PI * 440 * i / rate)), true);
  wav.setInt16(46 + i * 4, Math.round(16383 * Math.sin(2 * Math.PI * 880 * i / rate)), true);
}

const cat = ed.catalog();
assert.equal(cat.version, 1);
assert.ok(cat.effects.length >= 8 && cat.effects.every((e) => e.id && e.name && Array.isArray(e.params)));

const sid = ed.sourceWav(new Uint8Array(wav.buffer));
assert.equal(ed.sourceRate(sid), rate);
assert.equal(ed.sourceChannels(sid), 2);
const pid = ed.projectNew(rate, 2);
ed.load(pid, sid); // opening a file is not an edit
assert.equal(ed.len(pid), n);
assert.equal(ed.info(pid).canUndo, false, 'nothing to undo after opening');

const pk = ed.peaks(pid, 0, n, 100, 2);
assert.ok(Math.abs(pk[1] - 0.5) < 0.01 && Math.abs(pk[0] + 0.5) < 0.01, 'left peaks ±0.5');

ed.cut(pid, 1000, 11000);
assert.equal(ed.len(pid), n - 10000);
ed.paste(pid, 0, 0);
assert.equal(ed.len(pid), n);
assert.equal(ed.info(pid).clipboard, 10000);
assert.ok(ed.undo(pid) && ed.undo(pid));
assert.equal(ed.len(pid), n);
assert.ok(ed.redo(pid));
assert.equal(ed.len(pid), n - 10000);
assert.ok(ed.undo(pid));

for (const e of cat.effects) ed.effect(pid, 0, 22050, e.id, e.params.map((p) => p.default));
const rec = ed.recipe(pid);
assert.equal(rec.format, 'oaeditor-recipe');
assert.equal(rec.ops.length, cat.effects.length); // the opened file is the recipe's input, not an op
assert.deepEqual(rec.ops[0], { op: 'effect', start: 0, end: 22050, effect: 'gain', params: { db: 0 } });
// the processing list: an effect switched off and changed after the fact, the change undone, an effect removed
const si = cat.effects.findIndex((e) => e.id === 'silence');
assert.equal(ed.render(pid, 1000, 1, 2)[0], 0, 'silenced');
ed.setEffect(pid, si, 0, 22050, false, [], true);
assert.notEqual(ed.render(pid, 1000, 1, 2)[0], 0, 'silence switched off');
assert.equal(ed.recipe(pid).ops[si].on, false);
ed.setEffect(pid, 0, 0, 22050, true, [-6], false);
assert.equal(ed.recipe(pid).ops[0].params.db, -6);
ed.undo(pid); // both changes, as one step
assert.equal(ed.render(pid, 1000, 1, 2)[0], 0, 'silenced again');
ed.removeOp(pid, si);
assert.equal(ed.recipe(pid).ops.length, cat.effects.length - 1);
ed.undo(pid);
for (let i = 0; i < cat.effects.length; i++) ed.undo(pid);
assert.equal(ed.recipe(pid).ops.length, 0);
// the source cropped: half a second kept, an effect on the whole sound follows it, undo comes back
ed.effect(pid, 0, n, 'gain', [-6]);
assert.equal(ed.recipe(pid).ops[0].whole, true);
ed.setCrop(pid, 11025, 33075);
assert.equal(ed.len(pid), 22050);
assert.deepEqual(ed.info(pid).crop, [11025, 33075]);
assert.equal(ed.info(pid).ops[0].end, 22050, 'the gain on the whole of the crop');
assert.equal(ed.basePeaks(pid, 0, 44100, 10, 2).length, 40);
assert.equal(ed.basePeaks(pid, 0, 11025, 10, 2).length, 40, 'the part the crop leaves out');
const side = ed.signal(pid, 1000, 100, -2), left = ed.signal(pid, 1000, 100, 0), right = ed.signal(pid, 1000, 100, 1);
assert.ok(side.every((v, i) => Math.abs(v - 0.5 * (left[i] - right[i])) < 1e-6), 'the side: half the difference');
const x100 = 0.5 * Math.sin(2 * Math.PI * 440 * (11025 + 100) / rate); // the file at the crop's frame 100
ed.setMonitor(pid, -2); // before the effects: heard and drawn (not exported)
assert.equal(ed.info(pid).monitor, true);
assert.ok(Math.abs(ed.render(pid, 100, 1, 2)[0] - x100) < 1e-3, 'heard: the file, no gain');
ed.setMonitor(pid, -1);
assert.equal(ed.info(pid).monitor, false);
assert.ok(Math.abs(ed.render(pid, 100, 1, 2)[0] - x100 * 10 ** (-6 / 20)) < 1e-3, 'heard again: with the gain');
ed.undo(pid);
assert.equal(ed.len(pid), n);
ed.undo(pid);

assert.throws(() => ed.effect(pid, 0, 100, 'no_such_effect'), /unknown effect/);
assert.throws(() => ed.effect(pid, 50, 50, 'gain', [3]), /select a range/);

ed.effect(pid, 0, n, 'normalize', [-1]);
const r = ed.render(pid, 0, n, 2);
assert.equal(r.got, n);
const peak = r.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
assert.ok(Math.abs(20 * Math.log10(peak) + 1) < 0.01, `normalized to −1 dBFS (${20 * Math.log10(peak)})`);

const out = ed.exportWav(pid, 0, n, 24);
assert.equal(new TextDecoder().decode(out.subarray(0, 4)), 'RIFF');
assert.equal(out.length, 44 + n * 2 * 3);
const back = ed.sourceWav(out);
assert.equal(ed.sourceRate(back), rate);

const r48 = ed.render48k(pid, 0, n, 2);
assert.equal(r48.length, 2);
assert.equal(r48[0].length, 48000);

ed.oggBegin(2, rate, 312);
ed.oggPacket(new Uint8Array([0xfc, 1, 2, 3]), opusPacketSamples(new Uint8Array([0xfc]))); // CELT 20 ms
const ogg = ed.oggFinish(960);
assert.equal(new TextDecoder().decode(ogg.subarray(0, 4)), 'OggS');
assert.equal(opusPacketSamples(new Uint8Array([0xfc])), 960);
assert.equal(opusPacketSamples(new Uint8Array([0x0b, 0x03])), 3 * 960); // SILK 20 ms, code 3: 3 frames

// spectrogram: a chirp's loudest row moves up from left to right
const cp = ed.projectNew(48000, 1);
const chirp = new Float32Array(48000).map((_, i) => { const t = i / 48000; return 0.5 * Math.sin(2 * Math.PI * (300 * t + 4000 * t * t)); });
ed.insert(cp, 0, ed.sourcePcm(48000, [chirp]));
const cols = 24, win = 1024, height = 96;
// spectrogram, reassigned, synchrosqueezed STFT, scalogram, synchrosqueezed CWT, PWV, SPWV
for (const [method, p] of [[0, 0], [1, 0], [3, 0], [4, 6], [5, 6], [6, 0], [7, 128]]) {
  const seg = an.segment(method, p, win);
  assert.ok(seg >= win);
  assert.ok(an.cost(method, p, win, cols, height, { rate: 48000 }) > 0);
  const frames = ed.columns(cp, 0, 48000, cols, seg);
  const tile = an.tile(frames, cols, win, { t0: 0, t1: 48000, rate: 48000, height, method, p });
  const loudest = [...Array(cols).keys()].map((c) => { let best = 0; for (let y = 0; y < height; y++) if (tile[y * cols + c] > tile[best * cols + c]) best = y; return best; });
  assert.ok(loudest.every((y, i) => i === 0 || y <= loudest[i - 1] + 1), `method ${method}: rows ${loudest}`);
  assert.ok(loudest[1] > loudest[cols - 2] + 10, `method ${method}: rows ${loudest}`);
}
// a tile shared between workers (tileParts, joinParts, a_tile's c0 and total): its parts joined are the whole tile,
// byte for byte, for every method (a reassigned one with the columns half a window reaches on each side)
{
  const n = 300, h = 64, len = 1024, step = 48000 / n;
  assert.deepEqual(tileParts(100, 4), [{ c0: 0, c1: 100, e0: 0, e1: 100 }]); // too few columns to share
  assert.deepEqual(tileParts(300, 4).map((q) => [q.c0, q.c1]), [[0, 75], [75, 150], [150, 225], [225, 300]]);
  assert.equal(tileHalo(0, len, step), 0);
  assert.equal(tileHalo(1, len, step), Math.ceil(512 / step) + 1);
  assert.equal(tileParts(300, 4, 40).length, 1); // mostly margins: one part
  for (const [method, p] of [[0, 0], [1, 0], [3, 0], [4, 6], [5, 6], [6, 0], [7, 128], [13, 1]]) {
    const seg = an.segment(method, p, len), frames = ed.columns(cp, 0, 48000, n, seg);
    const o = { t0: 0, t1: 48000, rate: 48000, height: h, method, p };
    const whole = an.tile(frames, n, len, o);
    const parts = tileParts(n, 4, tileHalo(method, len, step));
    assert.equal(parts.length, 4);
    const joined = joinParts(parts, parts.map((q) => an.tile(frames.slice(q.e0 * seg, q.e1 * seg), q.e1 - q.e0, len, { ...o, c0: q.e0, total: n })), n, h);
    assert.deepEqual(joined, whole, `method ${method}: the parts are not the whole`);
  }
}
const spec = an.spectrum(chirp.subarray(0, 4096), 1024);
assert.equal(spec.length, 513);

// the empirical modes of the chirp plus a 100 Hz tone: complete, the chirp in mode 1, its Hilbert-Huang spectrum
// climbing as the spectrogram's does; the Empirical modes effect dropping the chirp
const slow = Float32Array.from(chirp, (v, i) => v + 0.3 * Math.sin(2 * Math.PI * 100 * i / 48000));
for (const o of [{ kind: 0 }, { kind: 2, trials: 4 }]) {
  const { rows, modes } = an.emd(slow, { ...o, sift: 1, k: 10 });
  assert.ok(rows >= 3, `${rows} modes`);
  const err = slow.reduce((m, v, i) => { let t = 0; for (let r = 0; r < rows; r++) t += modes[r * 48000 + i]; return Math.max(m, Math.abs(t - v)); }, 0);
  assert.ok(err < 1e-5, `modes add up (${err})`);
  assert.ok(an.emdWork(48000, { ...o, k: 10 }) > 0);
  const info = an.emdInfo(modes, rows, 48000, 0, 48000, 48000);
  assert.ok(info[2 * rows - 1] === 0, 'the trend has no frequency');
  if (o.kind === 0) assert.ok(Math.abs(info[1] - 4300) < 50 && Math.abs(info[0] - 0.354) < 0.01, `mode 1 is the chirp: ${info[0]}, ${info[1]} Hz`);
  const hht = an.hht(modes, rows - 1, 48000, 0, cols, { t0: 0, t1: 48000, rate: 48000, height, fmin: 20, scale: 0, floorDb: -60, topDb: 0 });
  const top = [...Array(cols).keys()].map((c) => { let best = height - 1; for (let y = 0; y < height; y++) if (hht[y * cols + c] > hht[best * cols + c]) best = y; return best; });
  if (o.kind === 0) assert.ok(top[1] > top[cols - 2] + 10, `HHT rows ${top}`); // (4 noisy trials blur CEEMDAN's)
}
// the instantaneous amplitude and frequency: a 1 kHz tone of amplitude 0.5 reads both in every column, by the
// analytic signal and by the Teager-Kaiser operator; a band keeps the 100 Hz tone under the chirp (0.3)
{
  const tone = Float32Array.from({ length: 48000 }, (_, i) => 0.5 * Math.cos(2 * Math.PI * 1000 * i / 48000));
  for (const method of [0, 1]) {
    const r = an.inst(tone, { method, off: 4800, len: 38400, bins: 64 });
    assert.ok(Math.abs(r.peak - 0.5) < 1e-3, `peak ${r.peak}`);
    for (let j = 0; j < 64; j++) {
      assert.ok(Math.abs(r.v[4 * j + 2] - 0.5) < 1e-3 && Math.abs(r.v[4 * j + 3] * 48000 - 1000) < 0.5, `method ${method}, column ${j}: ${r.v[4 * j + 2]}, ${r.v[4 * j + 3] * 48000} Hz`);
    }
    const low = an.inst(slow, { method, lo: 20 / 48000, hi: 300 / 48000, off: 4800, len: 38400, bins: 64 });
    assert.ok(Math.abs(low.v[4 * 32 + 2] - 0.3) < 0.01 && Math.abs(low.v[4 * 32 + 3] * 48000 - 100) < 2, `the 100 Hz tone: ${low.v[4 * 32 + 2]}, ${low.v[4 * 32 + 3] * 48000} Hz`);
  }
  assert.throws(() => an.inst(new Float32Array(0)), /nothing to demodulate/);
}

const mp = ed.projectNew(48000, 1);
ed.insert(mp, 0, ed.sourcePcm(48000, [slow]));
const modesFx = cat.effects.find((e) => e.id === 'modes');
assert.ok(modesFx.params[0].mask && modesFx.params[0].labels.length === 11);
ed.effect(mp, 0, 48000, 'modes', [2046, 0, 20, 0.2]); // all but mode 1 (the chirp): the 100 Hz tone, away from the ends
const kept = ed.render(mp, 0, 48000, 1);
const tone = (i) => 0.3 * Math.sin(2 * Math.PI * 100 * i / 48000);
const off = kept.subarray(8000, 40000).reduce((m, v, i) => Math.max(m, Math.abs(v - tone(i + 8000))), 0);
assert.ok(off < 0.05, `the Empirical modes effect keeps the slow tone (${off})`);
ed.projectClose(mp);

// the Filter effect's design: an elliptic low-pass meets its template; an impossible one says why
const fd = ed.filterDesign([0, 3, 0, 4, 2000, 4000, 500, 0.1, 80, 1], 48000);
assert.ok(fd.kind === 'iir' && fd.order >= 4 && fd.sos.length === Math.ceil(fd.order / 2) && fd.poles.length === fd.order, JSON.stringify(fd).slice(0, 200));
const fir = ed.filterDesign([0, 7, 0, 4, 2000, 4000, 1000, 1, 50, 0], 48000);
assert.ok(fir.kind === 'fir' && fir.taps.length % 2 === 1 && fir.zeros.length === fir.taps.length - 1);
assert.ok(ed.filterDesign([0, 0, 0, 4, 23990, 0, 500, 1, 40, 0], 48000).error, 'a stopband edge past Nyquist is refused');
assert.ok(cat.effects.find((e) => e.id === 'filter').params.find((p) => p.id === 'f2').when === 'response=2,3');

// resampling: the sound as processed at another rate, as a new source; a tone above the new Nyquist goes, not folds
{
  const rp = ed.projectNew(48000, 1), n = 48000;
  const mix = new Float32Array(n).map((_, i) => 0.4 * Math.sin(2 * Math.PI * 1000 * i / 48000) + 0.4 * Math.sin(2 * Math.PI * 12000 * i / 48000));
  ed.load(rp, ed.sourcePcm(48000, [mix]));
  ed.effect(rp, 0, n, 'gain', [-6]);
  const sid = ed.resampled(rp, 0, n, 16000);
  assert.ok(ed.sourceRate(sid) === 16000 && ed.sourceChannels(sid) === 1);
  const q = ed.projectNew(16000, 1);
  ed.load(q, sid);
  assert.equal(ed.len(q), 16000);
  const y = ed.render(q, 0, 16000, 1), g = 10 ** (-6 / 20);
  const err = y.subarray(1000, 15000).reduce((m, v, i) => Math.max(m, Math.abs(v - g * 0.4 * Math.sin(2 * Math.PI * 1000 * (i + 1000) / 16000))), 0);
  assert.ok(err < 2e-3, `resampled to 16 kHz with its gain, 12 kHz gone (${err})`);
  assert.throws(() => ed.resampled(rp, 0, n, 10), /sample rate/);
  ed.projectClose(q); ed.projectClose(rp);
}

ed.projectClose(cp);
ed.gc();
// kept for the next visit (store.rs): the project written down, its sources read where they lie, loaded into
// another engine under their uids (as the page does from its storage) and the project brought back: the same sound
// to the sample, the same recipe, nothing to undo
{
  ed.cut(pid, 3000, 5000);
  ed.paste(pid, 100, 100);
  const state = ed.projectState(pid), table = Editor.stateSources(state);
  assert.ok(table.length >= 1 && table.every((t) => t.uid > 0 && t.rate === rate && t.channels === 2));
  const other = new Editor(await instantiate(readFileSync(resolve(dir, 'editor.wasm'))));
  const ids = table.map((t) => {
    assert.equal(ed.sourceUid(t.id), t.uid);
    const chans = Array.from({ length: t.channels }, (_, c) => ed.sourceBytes(t.id, c, t.frames).slice());
    const id = other.sourceFilled(t.rate, t.channels, t.frames, (bytes) => chans.forEach((c, i) => bytes.set(c, i * t.frames * 4)));
    other.setSourceUid(id, t.uid);
    return id;
  });
  const back = other.projectRestore(state, ids);
  assert.equal(other.len(back), ed.len(pid));
  assert.deepEqual(other.render(back, 0, ed.len(pid), 2), ed.render(pid, 0, ed.len(pid), 2));
  assert.deepEqual(other.recipe(back), ed.recipe(pid));
  assert.deepEqual(other.info(back).crop, ed.info(pid).crop);
  assert.equal(other.info(back).canUndo, false);
  assert.deepEqual(Editor.stateSources(other.projectState(back)).map((t) => t.uid), table.map((t) => t.uid));
  assert.throws(() => other.projectRestore(state.subarray(0, state.length - 3), ids), /cut short|damaged/);
  assert.throws(() => Editor.stateSources(new Uint8Array(40)), /not a saved project/);
  ed.undo(pid); ed.undo(pid);
}

// Remove silences: the one effect that shortens its range — the length follows, the project's info says what the
// effect gave (`out`), the recipe does not; switched off, the sound is whole again
{
  const r = 8000, x = new Float32Array(4 * r);
  for (let i = 0; i < r; i++) x[i] = x[3 * r + i] = 0.5 * Math.sin(i * 0.37 + 0.6);
  const sp = ed.projectNew(r, 1);
  ed.load(sp, ed.sourcePcm(r, [x]));
  ed.effect(sp, 0, 4 * r, 'silences', [-40, 0.5, 0.2]);
  assert.equal(ed.len(sp), 2 * r + 0.2 * r);
  assert.equal(ed.info(sp).ops[0].out, 2 * r + 0.2 * r);
  assert.equal(ed.recipe(sp).ops[0].out, undefined);
  assert.deepEqual(Array.from(ed.render(sp, 0, r, 1)), Array.from(x.subarray(0, r)));
  ed.setEffect(sp, 0, 0, 4 * r, false, [-40, 0.5, 0.2], true);
  assert.equal(ed.len(sp), 4 * r);
  ed.projectClose(sp);
}

// Decimate: undersampling by hand, and the anti-aliasing filter as the effect before it. 1 kHz (0.25) and 9 kHz
// (0.5) at 48 kHz, one sample kept in 4 (new rate 12 kHz): alone, the 9 kHz tone is heard at 12 − 9 = 3 kHz at its
// own amplitude and no longer at 9 kHz (1e-3); with a High cut at 2 kHz, 24 dB/oct, before it, what is left at
// 3 kHz is the filter's leak (0.5 / 4.5⁴: under 2e-3) and the 1 kHz tone is as the filter leaves it (1e-3); with
// zeros between the samples, the tone is at 9 and 3 kHz, each at a quarter (1e-3)
{
  const r = 48000, n = r, x = Float32Array.from({ length: n }, (_, i) => 0.25 * Math.sin((2 * Math.PI * 1000 * i) / r) + 0.5 * Math.sin((2 * Math.PI * 9000 * i) / r));
  const dp = ed.projectNew(r, 1);
  ed.load(dp, ed.sourcePcm(r, [x]));
  const amp = (hz) => {
    const y = ed.render(dp, 12000, 24000, 1);
    let re = 0, im = 0;
    for (let i = 0; i < 24000; i++) { const a = (2 * Math.PI * hz * i) / r; re += y[i] * Math.cos(a); im += y[i] * Math.sin(a); }
    return Math.hypot(re, im) / 12000;
  };
  const dec = cat.effects.find((e) => e.id === 'decimate');
  assert.deepEqual(dec.params.map((q) => [q.id, q.default]), [['factor', 4], ['rebuild', 0]]);
  ed.effect(dp, 0, n, 'lowpass', [2000, 1]);
  ed.effect(dp, 0, n, 'decimate', [4, 0]);
  assert.equal(ed.len(dp), n);
  assert.ok(amp(3000) < 2e-3 && Math.abs(amp(1000) - 0.25 / Math.sqrt(1 + 0.5 ** 8)) < 1e-3, `filtered first: ${amp(3000)} at 3 kHz, ${amp(1000)} at 1 kHz`);
  ed.setEffect(dp, 0, 0, n, false, [2000, 1], true); // the filter off: it folds back
  assert.ok(Math.abs(amp(3000) - 0.5) < 1e-3 && amp(9000) < 1e-3 && Math.abs(amp(1000) - 0.25) < 1e-3, `alone: ${amp(3000)} at 3 kHz, ${amp(9000)} at 9 kHz`);
  ed.setEffect(dp, 1, 0, n, true, [4, 2], true);
  assert.ok(Math.abs(amp(3000) - 0.125) < 1e-3 && Math.abs(amp(9000) - 0.125) < 1e-3, `zeros: ${amp(3000)} at 3 kHz, ${amp(9000)} at 9 kHz`);
  ed.projectClose(dp);
}

// a_subspace: the partials of a low note at an audio rate (8 of 110 Hz at 44.1 kHz, 1/k), which a model of the whole
// band at once (d = 1) misses, are found band by band (d = 8) to 0.1 Hz and 0.1 dB by both methods; ESPRIT reads a
// decay; the stretch fitted and the decimation come back
{
  const r = 44100, n = 16384, hz = (l) => (l.omega * r) / (2 * Math.PI);
  let seed = 1;
  const noise = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 31 - 1) * 1e-3;
  const x = Float32Array.from({ length: n }, (_, t) => { let v = noise(); for (let k = 1; k <= 8; k++) v += (0.4 / k) * Math.cos((2 * Math.PI * 110 * k * t) / r + k); return v; });
  const strong = (ls) => { const top = Math.max(...ls.map((l) => l.amplitude)); return ls.filter((l) => l.amplitude > top / 1000); };
  for (const esprit of [false, true]) {
    const b = an.subspace(x, { m: 64, esprit, d: 8, w0: (2 * Math.PI * 20) / r });
    assert.deepEqual([b.start, b.len, b.d], [2048, 12288, 8]);
    assert.equal(b.r, 2 * b.lines.length);
    const ls = strong(b.lines);
    assert.equal(ls.length, 8, `${ls.map(hz)}`);
    ls.forEach((l, i) => {
      assert.ok(Math.abs(hz(l) - 110 * (i + 1)) < 0.1, `${hz(l)} Hz for partial ${i + 1}`);
      assert.ok(Math.abs(20 * Math.log10((l.amplitude * (i + 1)) / 0.4)) < 0.1, `partial ${i + 1} at ${l.amplitude}`);
    });
    assert.ok(b.pseudo.length === 1024 && b.pseudo.every((v) => Number.isFinite(v) && v <= 1e-6));
    const whole = strong(an.subspace(x, { m: 64, esprit, d: 1, w0: (2 * Math.PI * 20) / r }).lines);
    assert.ok(whole.length < 8 || whole.some((l, i) => Math.abs(hz(l) - 110 * (i + 1)) > 5), 'the whole band at once was not expected to find them');
  }
  const y = Float32Array.from({ length: n }, (_, t) => noise() / 10 + 0.5 * Math.exp(-t / (0.2 * r)) * Math.cos((2 * Math.PI * 330 * t) / r));
  const [l] = strong(an.subspace(y, { m: 64, esprit: true, d: 8 }).lines);
  assert.ok(Math.abs(hz(l) - 330) < 0.1 && Math.abs(1 / (l.damping * r) / 0.2 - 1) < 0.02, `${hz(l)} Hz, τ ${1 / (l.damping * r)} s`);
  // as the page asks at 44.1 kHz (d = 32): a hum's 50 and 100 Hz beside a note of 123 Hz; noise alone has no line
  const z = Float32Array.from({ length: n }, (_, t) => noise() + [[50, 0.06], [100, 0.04], [123, 0.2], [246, 0.1]].reduce((v, [f, a]) => v + a * Math.cos((2 * Math.PI * f * t) / r + f), 0));
  for (const esprit of [false, true]) {
    const b = an.subspace(z, { m: 64, esprit, d: 32 });
    assert.deepEqual(b.lines.map((l) => Math.round(hz(l) * 10) / 10), [50, 100, 123, 246]);
    assert.ok(Math.abs(b.lines[0].amplitude / 0.06 - 1) < 0.02 && b.d === 32);
    assert.equal(an.subspace(Float32Array.from({ length: n }, () => 100 * noise()), { m: 64, esprit, d: 32 }).lines.length, 0);
  }
  assert.equal(an.subspace(x.subarray(0, 300), { d: 8 }).d, 1); // too short for bands
  assert.throws(() => an.subspace(new Float32Array(4)), /too short/);
}

// a_beats: a click every half second is 120 beats per minute, each beat on a click (within two hops)
{
  const r = 44100, x = new Float32Array(12 * r);
  for (let k = 0; k < 23; k++) for (let i = 0; i < 64; i++) x[r / 4 + k * (r / 2) + i] = (i % 2 ? -0.7 : 0.7) * (1 - i / 64);
  const b = an.beats(x, r, { frame: 2048, hop: 512 });
  assert.ok(b.beats.length >= 20 && b.beats.length <= 23, `${b.beats.length} beats`);
  assert.ok(Math.abs(b.bpm / 120 - 1) < 0.005, `${b.bpm} BPM`);
  for (const at of b.beats) { const d = (at - r / 4) % (r / 2); assert.ok(Math.min(d, r / 2 - d) <= 1024, `a beat at ${at}`); }
  assert.deepEqual(an.beats(new Float32Array(r), r), { tempo: 0, bpm: 0, beats: new Uint32Array(0) });
  assert.throws(() => an.beats(x, r, { frame: 2000 }), /power of two/);
}

// a_notes: three plucked strings struck together (A3, C♯4, E4 at 0.25 s), then one alone (D4 at 1.2 s): the four
// notes, each start within 25 ms, each pitch within 5 cents; whatever else is found is 10 dB under the loudest
{
  const r = 44100, x = new Float32Array(2.2 * r), played = [[57, 0.25], [61, 0.25], [64, 0.25], [62, 1.2]];
  for (const [m, at] of played) {
    const f0 = 440 * 2 ** ((m - 69) / 12), i0 = Math.round(at * r);
    for (let k = 1; k <= 24 && k * f0 < 9000; k++) {
      const a = 0.25 / k, w = (2 * Math.PI * k * f0) / r, tau = (1.2 * r) / (1 + 0.15 * k);
      for (let i = i0; i < x.length; i++) x[i] += a * Math.exp(-(i - i0) / tau) * Math.sin(w * (i - i0) + k);
    }
  }
  const t = an.multipitch(x, r);
  assert.ok(Math.abs(t.tuning) < 3 && t.found === t.notes.length && t.frames === 1 + Math.floor(x.length / 1024), `${t.tuning} ct, ${t.frames} frames`);
  const top = Math.max(...t.notes.map((n) => n.level)), near = (n, [m, at]) => n.midi === m && Math.abs(n.start / r - at) < 0.025;
  for (const p of played) {
    const n = t.notes.find((q) => near(q, p));
    assert.ok(n && Math.abs(n.pitch - p[0]) < 0.05 && n.end > n.start && n.end <= x.length, `note ${p[0]}: ${JSON.stringify(t.notes)}`);
  }
  for (const n of t.notes) assert.ok(played.some((p) => near(n, p)) || n.level < top - 10, `not played: ${JSON.stringify(n)}`);
  assert.deepEqual(an.multipitch(x, r, { cap: 2 }).notes, t.notes.slice(0, 2));
  assert.deepEqual(an.multipitch(x, r, { lo: 60, hi: 63 }).notes.filter((n) => n.level > top - 10).map((n) => n.midi), [61, 62]);
  assert.deepEqual(an.multipitch(new Float32Array(r), r).notes, []);
  assert.throws(() => an.multipitch(x, r, { lo: 90, hi: 60 }), /range/);
  // the grid: told A4 = 415 Hz, the same notes are a key higher, on a grid 101 cents under 440 Hz (within 3)
  const low = an.multipitch(x, r, { a4: 415 });
  assert.ok(Math.abs(low.tuning - 1200 * Math.log2(415 / 440)) < 3, `${low.tuning} ct`);
  for (const [m, at] of played) assert.ok(low.notes.some((n) => near(n, [m + 1, at])), `note ${m + 1} at A4 = 415: ${JSON.stringify(low.notes.map((n) => n.midi))}`);
  assert.throws(() => an.multipitch(x, r, { a4: 30 }), /A4/);
}

// a_pyin's grid: a tone 40 cents over A4 with a vibrato of ±15 cents wavers across the border of 440 Hz's semitones;
// its own tuning is found (within 4 cents) and it is one note, A4; told an A4 a semitone over it, it is the key below
{
  const r = 22050, f0 = 440 * 2 ** (40 / 1200);
  let ph = 0;
  const x = Float32Array.from({ length: r }, (_, i) => { ph += (2 * Math.PI * f0 * 2 ** ((15 / 1200) * Math.sin((2 * Math.PI * 5.5 * i) / r))) / r; return 0.5 * Math.sin(ph); });
  const own = an.pyin(x, r, { frame: 1024, hop: 256, minNote: 4 });
  assert.ok(Math.abs(own.tuning - 40) < 4, `${own.tuning} ct`);
  assert.deepEqual(own.notes.map((n) => n.midi), [69]);
  assert.ok(Math.abs(own.notes[0].pitch - 69.4) < 0.05, `pitch ${own.notes[0].pitch}`);
  const told = an.pyin(x, r, { frame: 1024, hop: 256, minNote: 4, a4: f0 * 2 ** (1 / 12) }); // the tone a key under that A4
  assert.ok(Math.abs(told.tuning - 140) < 1e-9, `${told.tuning} ct`);
  assert.deepEqual(told.notes.map((n) => n.midi), [68]);
  assert.throws(() => an.pyin(x, r, { a4: 1000 }), /A4/);
}

console.log(`wasm smoke test ok: ${cat.effects.length} effects, recipe of ${rec.ops.length} ops, editor ${dir}`);
