// test_units.mjs — what the numbers mean (ui/src/lib/units.js) and the data the page opens (ui/src/lib/dataimport.js),
// under Node with the analysis module: a sinusoid of amplitude A reads 20·log10(A) on the spectrum; white noise
// of variance σ² reads 10·log10(2σ²/fs) dB/Hz as a density, for every window; the windows' ENBW; quantities in
// their unit; tables (comma, semicolon with a decimal comma, spaces, a header or not, a time column and its rate,
// a unit in a header) and NumPy arrays (float, integer, Fortran order, channels first). The levels were checked
// against SciPy 1.x (scipy.signal.welch, both scalings: within 2e-6 dB).
// Run: node web/test_units.mjs (after the wasm build)
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Analysis } from './ui/public/wasm-api.js';
import { enbwBins, densityOffset, fmtQty, dbRef, ampLabel } from './ui/src/lib/units.js';
import { parseTable, parseNpy, channelsOf, peakOf } from './ui/src/lib/dataimport.js';
import { parseFreq, fmtFreq } from './ui/src/lib/timefmt.js';
import { parseValue, fmtParam } from './ui/src/lib/slider.js';

const here = dirname(fileURLToPath(import.meta.url));
const A = new Analysis(await instantiate(readFileSync(resolve(here, '../target/wasm32-unknown-unknown/release/analysis.wasm'))));

// ENBW: Hann 1.5, Hamming 1.3628, 4-term Blackman-Harris 2.0044, rectangle 1 (bins)
assert.ok(Math.abs(enbwBins(0) - 1.5) < 1e-12);
assert.ok(Math.abs(enbwBins(1) - 1.36283) < 1e-4);
assert.ok(Math.abs(enbwBins(2) - 2.00435) < 1e-4);
assert.equal(enbwBins(3), 1);

// a sinusoid of amplitude A on a bin: 20·log10(A) dBFS; white noise: its density 2σ²/fs
let seed = 7;
const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const randn = () => Math.sqrt(-2 * Math.log(rnd() + 1e-12)) * Math.cos(2 * Math.PI * rnd());
const fs = 8000, n = 1024, len = 400000;
const tone = Float32Array.from({ length: 65536 }, (_, i) => 0.25 * Math.sin((2 * Math.PI * 100 * i) / n));
assert.ok(Math.abs(A.spectrum(tone, n, 0, n / 2)[100] - 20 * Math.log10(0.25)) < 0.01);
const sigma = 0.1, noise = Float32Array.from({ length: len }, () => sigma * randn());
for (const w of [0, 1, 2, 3]) {
  const s = A.spectrum(noise, n, w, n / 2), off = densityOffset(w, n, fs);
  let m = 0;
  for (let k = 10; k < n / 2 - 10; k++) m += 10 ** ((s[k] - off) / 10);
  const got = 10 * Math.log10(m / (n / 2 - 20)), want = 10 * Math.log10((2 * sigma * sigma) / fs);
  assert.ok(Math.abs(got - want) < 0.15, `window ${w}: ${got.toFixed(2)} dB/Hz, expected ${want.toFixed(2)}`);
}

// quantities and references
assert.equal(fmtQty(0.0032, 'V'), '3.2 mV');
assert.equal(fmtQty(2500, 'Pa'), '2.5 kPa');
assert.equal(dbRef({ unit: '' }), 'dBFS');
assert.equal(dbRef({ unit: 'V', scale: 0.002 }), 'dB re 2 mV');
assert.equal(ampLabel(0.5, { unit: 'g', scale: 4 }), '2 g');

// tables
{
  const t = Array.from({ length: 101 }, (_, i) => `${(i / 250).toFixed(3)},${Math.sin(i / 5) * 0.003},${i % 7}`).join('\n');
  const p = parseTable(`time (s),lead I (V),count\n${t}`);
  assert.equal(p.rows, 101);
  assert.equal(p.timeCol, 0);
  assert.ok(Math.abs(p.rate - 250) < 1e-6);
  assert.equal(p.columns[1].unit, 'V');
  const ch = channelsOf(p, [1], peakOf(p, [1]));
  assert.ok(Math.abs(Math.max(...ch[0].map(Math.abs)) - 1) < 1e-6);
}
{
  const p = parseTable('# a comment\nt_ms;val\n0;1,5\n2;2,5\n4;3,5\n');
  assert.ok(Math.abs(p.rate - 500) < 1e-9); // milliseconds: 2 ms steps
  assert.deepEqual([...p.columns[1].values], [1.5, 2.5, 3.5]);
}
{
  const p = parseTable('1 2\n3 4\n5 6\n');
  assert.equal(p.timeCol, 0); // a first column rising evenly is proposed as the time (the dialog undoes it in a click)
  assert.ok(Math.abs(p.rate - 0.5) < 1e-12);
  const q = parseTable('0.3 2\n-1.2 4\n0.8 6\n');
  assert.equal(q.timeCol, -1); // not rising: values
}
assert.throws(() => parseTable('a,b\nx,y\nz,w\n'), /not numbers/);

// NumPy: float 1-D, channels first, integer in Fortran order
const npy = (descr, shape, data, fortran = false) => {
  let h = `{'descr': '${descr}', 'fortran_order': ${fortran ? 'True' : 'False'}, 'shape': (${shape.join(', ')}${shape.length === 1 ? ',' : ''}), }`;
  h += ' '.repeat(63 - ((10 + h.length) % 64)) + '\n';
  const b = new Uint8Array(10 + h.length + data.byteLength);
  b.set([0x93, ...'NUMPY'].map((c) => (typeof c === 'string' ? c.charCodeAt(0) : c)), 0);
  b[6] = 1; b[7] = 0; b[8] = h.length & 255; b[9] = h.length >> 8;
  b.set(new TextEncoder().encode(h), 10);
  b.set(new Uint8Array(data.buffer), 10 + h.length);
  return b.buffer;
};
{
  const p = parseNpy(npy('<f4', [4], new Float32Array([1, 2, 3, 4])));
  assert.deepEqual([...p.columns[0].values], [1, 2, 3, 4]);
  const q = parseNpy(npy('<f8', [2, 5], new Float64Array([0, 1, 2, 3, 4, 10, 11, 12, 13, 14])));
  assert.equal(q.columns.length, 2); // (2, 5): channels first
  assert.deepEqual([...q.columns[1].values], [10, 11, 12, 13, 14]);
  const r = parseNpy(npy('<i2', [3, 2], new Int16Array([1, 2, 3, 4, 5, 6]), true)); // Fortran: column after column
  assert.deepEqual([...r.columns[0].values], [1, 2, 3]);
  assert.deepEqual([...r.columns[1].values], [4, 5, 6]);
  assert.throws(() => parseNpy(npy('>f8', [2], new Float64Array(2))), /Big-endian/);
}

// frequencies typed: every way a person writes one; an effect's value reads back as it is shown
{
  for (const [t, v] of [['1500', 1500], ['1.5k', 1500], ['1,5 kHz', 1500], ['2e3 Hz', 2000], [' 440 hz ', 440], ['0.2 MHz', 2e5], ['44.1k', 44100]]) assert.equal(parseFreq(t), v, t);
  for (const t of ['', 'abc', '-3', '1.5 kk', '3 dB']) assert.ok(Number.isNaN(parseFreq(t)), t);
  const freq = { id: 'freq', unit: 'Hz', min: 20, max: 20000, step: 1, labels: [] };
  for (const v of [80, 1200, 12000]) assert.equal(parseValue(freq, fmtParam(freq, v)), v, fmtParam(freq, v));
  assert.equal(parseValue(freq, '1.2 kHz'), 1200);
  assert.equal(parseValue(freq, '50k'), 20000); // clamped to its range
  assert.equal(parseValue({ unit: 'dB', min: -24, max: 24, step: 0.1 }, '−3 dB'), -3);
  assert.equal(parseFreq(fmtFreq(1234.5)), 1230); // fmtFreq rounds to its digits
}

// the piano roll (methods.js): which views are one, the keys it shows, their range in Hz
{
  const { isRoll, rollKeys, rollRange, isBlackKey } = await import('./ui/src/lib/methods.js');
  // several notes at once: a roll unless told otherwise; one voice: when asked; no other method
  assert.deepEqual([{ method: 15 }, { method: 15, roll: false }, { method: 12 }, { method: 12, roll: true }, { method: 0, roll: true }].map(isRoll), [true, false, false, true, false]);
  // the keys of the notes with two around; two octaves at least; the middle of the keyboard when nothing was found
  assert.deepEqual(rollKeys({ notes: [{ midi: 40 }, { midi: 76 }] }), [38, 78]);
  assert.deepEqual(rollKeys({ notes: [{ midi: 60 }] }), [48, 72]);
  assert.deepEqual(rollKeys({ notes: [] }), [46, 74]);
  assert.deepEqual(rollKeys(null), [46, 74]);
  assert.deepEqual(rollKeys({ notes: [{ midi: 1 }, { midi: 126 }] }), [0, 127]);
  // one voice: its F0 path counts too, on the grid (a path at 466.16 Hz is A4 when A4 is tuned 100 cents up)
  assert.deepEqual(rollKeys({ notes: [], f0: Float32Array.of(NaN, 440, 880) }), [63, 87]);
  assert.deepEqual(rollKeys({ notes: [], f0: [440 * 2 ** (1 / 12)], tuning: 100 }), [57, 81]);
  // the range: half a key past each end, moved with the tuning
  const [lo, hi] = rollRange([69, 69]);
  assert.ok(Math.abs(lo - 440 * 2 ** (-0.5 / 12)) < 1e-9 && Math.abs(hi - 440 * 2 ** (0.5 / 12)) < 1e-9);
  assert.ok(Math.abs(rollRange([69, 69], 100)[0] / lo - 2 ** (1 / 12)) < 1e-12);
  // the black keys of an octave from C, and below 0
  assert.deepEqual([...Array(12).keys()].filter(isBlackKey), [1, 3, 6, 8, 10]);
  assert.ok(isBlackKey(61) && !isBlackKey(60) && isBlackKey(-2));
  // a view's own range is its axis (freqscale.bounds), under Nyquist, and the band zoomed into within it
  const { bounds, zoomAxis, tAt } = await import('./ui/src/lib/freqscale.js');
  // an axis zoomed (the Spectrum's, linear or log): by 2 around its middle, a linear one shows its middle half, a
  // log one its middle decades; the frequency under the pointer stays under it (1e-9 of the view); moved along, it
  // keeps its width in the scale's coordinates and stops at the ends; zoomed out past the whole: null; never
  // narrower than `least` of the axis
  {
    const near = (a, b, tol = 1e-9) => Math.abs(a - b) <= tol * Math.max(1, Math.abs(b));
    const lin = zoomAxis(0, 0, 20000, [0, 20000], { factor: 0.5, tx: 0.5 });
    assert.ok(near(lin[0], 5000) && near(lin[1], 15000), `${lin}`);
    const log = zoomAxis(1, 20, 20000, [20, 20000], { factor: 0.5, tx: 0.5 });
    assert.ok(near(log[0], 20 * 10 ** 0.75) && near(log[1], 20 * 10 ** 2.25), `${log}`);
    for (const [scale, fmin] of [[0, 0], [1, 20]]) {
      const cur = [1000, 4000], tx = 0.3, at = scale ? 1000 * 4 ** tx : 1000 + 3000 * tx;
      const z = zoomAxis(scale, fmin, 20000, cur, { factor: 0.4, tx });
      assert.ok(Math.abs(tAt(at, scale, ...z) - tx) < 1e-9, `scale ${scale}: the pointer's frequency moved`);
      const moved = zoomAxis(scale, fmin, 20000, cur, { dt: 0.5 });
      const width = (v) => tAt(v[1], scale, fmin, 20000) - tAt(v[0], scale, fmin, 20000);
      assert.ok(near(width(moved), width(cur)) && near(moved[0], scale ? 2000 : 2500), `scale ${scale}: moved to ${moved}`);
      const end = zoomAxis(scale, fmin, 20000, cur, { dt: 100 });
      assert.ok(near(end[1], 20000) && near(width(end), width(cur)), `scale ${scale}: at the end ${end}`);
      const start = zoomAxis(scale, fmin, 20000, cur, { dt: -100 });
      assert.ok(near(start[0], fmin) && near(width(start), width(cur)), `scale ${scale}: at the start ${start}`);
      assert.equal(zoomAxis(scale, fmin, 20000, cur, { factor: 1000, tx }), null);
      assert.ok(near(width(zoomAxis(scale, fmin, 20000, cur, { factor: 1e-6, tx, least: 0.01 })), 0.01));
    }
  }
  assert.deepEqual(bounds({ scale: 1, win: 2048, range: [100, 2000] }, 44100), { fmin: 100, fmax: 2000 });
  assert.deepEqual(bounds({ scale: 1, win: 2048, range: [100, 9000] }, 8000), { fmin: 100, fmax: 4000 });
  assert.deepEqual(bounds({ scale: 1, win: 2048, range: [100, 2000] }, 44100, [50, 400]), { fmin: 100, fmax: 400 });
  assert.deepEqual(bounds({ scale: 1, win: 2048 }, 44100), { fmin: 44100 / 2048, fmax: 22050 });
}

// the scalogram's wavelets: the UI's defaults (methods.js WAVELETS) are the engine's (a setting of 0 asks for them)
{
  const { WAVELETS } = await import('./ui/src/lib/methods.js');
  for (const w of WAVELETS) {
    const own = A.waveletReach(w.id ? w.id * 1000 : 6), given = A.waveletReach(w.id ? w.id * 1000 + (w.def ?? 0) : w.def);
    assert.ok(Math.abs(own - given) < 1e-9 * own, `${w.label}: default ${w.def} is not the engine's`);
    assert.ok(own > 0 && Number.isFinite(own), w.label);
  }
  assert.equal(A.waveletReach(6), 24); // Morlet: ±4σ, 4·ω0
}

// the cepstrum: the inverse transform of ln|X| from the same Welch spectrum, against a direct sum; a harmonic sound
// of period 160 samples peaks at q = 160
{
  const n = 1024, rate = 16000, P = 160;
  const x = new Float32Array(16000).map((_, i) => { let v = 0; for (let h = 1; h < 30; h++) v += Math.sin(2 * Math.PI * h * i / P) / h; return 0.2 * v; });
  const db = A.spectrum(x, n, 0, n / 2), c = A.cepstrum(x, n, 0, n / 2);
  assert.equal(c.length, n / 2 + 1);
  const L = (k) => (db[k <= n / 2 ? k : n - k] * Math.LN10) / 20;
  let worst = 0;
  for (const q of [0, 1, 7, 160, 333, 512]) {
    let v = 0;
    for (let k = 0; k < n; k++) v += L(k) * Math.cos((2 * Math.PI * k * q) / n);
    worst = Math.max(worst, Math.abs(v / n - c[q]));
  }
  assert.ok(worst < 1e-4, `cepstrum vs its definition: ${worst}`);
  let best = 20;
  for (let q = 20; q <= n / 2; q++) if (c[q] > c[best]) best = q;
  assert.equal(best, P, `peak at ${best}, not ${P} (${rate / P} Hz)`);
}

// what a spectrum analyses (reps.js): the whole sound at first, whatever is selected; the selection when asked
// for, the whole sound while there is none; the interval markers ticked, one each; a remembered scope no longer
// offered ('sel', the default of before) is the whole sound
{
  const { spectrumScopes, scopeOf, SPECTRUM_DEFAULTS, CEPSTRUM_DEFAULTS, SCOPES } = await import('./ui/src/lib/reps.js');
  const f = { length: 1000, rate: 100, sel: { a: 100, b: 300 }, markers: [{ id: 'm1', kind: 'range', at: 1, to: 2, name: 'R1', color: '#f00' }, { id: 'm2', kind: 'time', at: 3, name: 'T1' }] };
  const span = (o, file = f) => spectrumScopes(file, o).map((x) => [x.a, x.b]);
  assert.deepEqual(SCOPES.map((x) => x.id), ['whole', 'selection', 'ranges']);
  assert.equal(SPECTRUM_DEFAULTS.scope, 'whole');
  assert.equal(CEPSTRUM_DEFAULTS.scope, 'whole');
  assert.deepEqual(span(SPECTRUM_DEFAULTS), [[0, 1000]]);
  assert.deepEqual(span({ scope: 'selection' }), [[100, 300]]);
  assert.deepEqual(span({ scope: 'selection' }, { ...f, sel: null }), [[0, 1000]]);
  assert.deepEqual(span({ scope: 'ranges', ranges: ['R1'] }), [[100, 200]]);
  assert.deepEqual(span({ scope: 'ranges', ranges: ['gone'] }), [[0, 1000]]);
  assert.equal(scopeOf({ scope: 'sel' }), 'whole');
  assert.deepEqual(span({ scope: 'sel' }), [[0, 1000]]);
  assert.deepEqual(span({}), [[0, 1000]]);
  assert.deepEqual(spectrumScopes(null, SPECTRUM_DEFAULTS), []);
}

// the colormaps (colormap.js): a view is drawn in the theme's colours at first — one hue per theme, each map's
// lightness rising from its first colour to its last; a remembered list of before (magma kept with every view) is
// read as the theme's, once
{
  const { COLORMAPS, themeMap, shownMap, lut, ANCHOR_LIST } = await import('./ui/src/lib/colormap.js');
  const { TF_DEFAULTS, readReps, VIEWS_REV } = await import('./ui/src/lib/reps.js');
  assert.equal(TF_DEFAULTS.cmap, 'theme');
  assert.equal(COLORMAPS[0].id, 'theme');
  assert.deepEqual([undefined, 'light', 'dark', 'hud', 'amber', 'green', 'mono'].map(themeMap), ['azure', 'azure', 'azure', 'ice', 'amber', 'phosphor', 'grey']);
  assert.equal(shownMap('theme'), 'azure'); // no page here: as the system
  assert.equal(shownMap('magma'), 'magma');
  const luma = (h) => 0.2126 * parseInt(h.slice(1, 3), 16) + 0.7152 * parseInt(h.slice(3, 5), 16) + 0.0722 * parseInt(h.slice(5, 7), 16);
  for (const m of ['azure', 'ice', 'amber', 'phosphor', 'grey', 'magma', 'viridis']) {
    const l = ANCHOR_LIST(m).map(luma);
    assert.ok(l.every((v, i) => i === 0 || v > l[i - 1]), `${m}: lightness not rising`);
    assert.equal(lut(m).length, 256);
  }
  const old = [{ id: 'a', kind: 'tf', method: 0, cmap: 'magma' }, { id: 'b', kind: 'tf', method: 2, cmap: 'viridis' }, { id: 'c', kind: 'levels' }, { id: 'd', kind: 'spectrum' }];
  assert.deepEqual(readReps(old, 1).map((r) => [r.kind, r.method, r.cmap]), [['tf', 0, 'theme'], ['tf', 1, 'viridis'], ['spectrum', undefined, undefined]]);
  assert.equal(readReps(old, VIEWS_REV)[0].cmap, 'magma'); // chosen since: kept
  assert.equal(readReps(null), null);
}

// the kinds of view to add (reps.js VIEW_KINDS, the palette's Add a view): every method once, each makes a view,
// each with its family, a line on it and an icon
{
  const { VIEW_KINDS, newRep, repName } = await import('./ui/src/lib/reps.js');
  const { METHODS } = await import('./ui/src/lib/methods.js');
  assert.equal(new Set(VIEW_KINDS.map((v) => v.type)).size, VIEW_KINDS.length, 'each kind once');
  assert.equal(new Set(VIEW_KINDS.map((v) => v.label)).size, VIEW_KINDS.length, 'each name once');
  for (const m of Object.values(METHODS)) assert.ok(VIEW_KINDS.some((v) => v.type === m.id && v.label === m.label), `method ${m.id}`);
  for (const type of ['modes', 'inst', 'spectrum', 'cepstrum']) assert.ok(VIEW_KINDS.some((v) => v.type === type), type);
  for (const v of VIEW_KINDS) {
    assert.ok(v.family && v.help && v.icon, `${v.label}: family, help, icon`);
    const r = newRep(v.type);
    assert.ok(r.kind === (typeof v.type === 'number' ? 'tf' : v.type) && repName(r), `${v.label} makes a view`);
    if (r.kind === 'tf') assert.equal(r.method, v.type);
  }
  // a family's kinds follow each other (the palette writes a family's name once)
  const fams = VIEW_KINDS.map((v) => v.family).filter((x, i, a) => x !== a[i - 1]);
  assert.equal(new Set(fams).size, fams.length, 'families in one run each');
}

// the Instantaneous view (reps.js): made with its defaults, remembered, summed up in a line
{
  const { newRep, readReps, repName, repSummary, INST_DEFAULTS, VIEWS_REV } = await import('./ui/src/lib/reps.js');
  const r = newRep('inst');
  assert.equal(r.kind, 'inst');
  assert.deepEqual({ ...r, id: undefined, kind: undefined }, { ...INST_DEFAULTS, id: undefined, kind: undefined });
  assert.equal(readReps([r], VIEWS_REV).length, 1);
  assert.equal(repName(r), 'Instantaneous');
  assert.equal(repSummary(r, 44100, 1), 'Hilbert · whole band');
  assert.equal(repSummary({ ...r, demod: 1, lo: 200, hi: 2000 }, 44100, 1), 'Teager-Kaiser · 200 Hz – 2.00 kHz');
}

console.log('units ok: levels, density, ENBW, quantities; data: tables, NumPy; frequencies typed; wavelets; cepstrum; scopes; colormaps; the instantaneous view');
