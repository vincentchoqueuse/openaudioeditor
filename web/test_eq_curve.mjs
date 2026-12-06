// test_eq_curve.mjs — the response drawn over the equalizer, the low cut, the high cut, the band pass and the band stop (ui/src/lib/eqcurve.js)
// checked against the real engine: a sine through each effect in editor.wasm, its level measured after the filter
// has settled, against the curve at that frequency. Run: node web/test_eq_curve.mjs [wasm dir].
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Editor } from './ui/public/wasm-api.js';
import { bands, totalDb } from './ui/src/lib/eqcurve.js';

const here = dirname(fileURLToPath(import.meta.url));
const dir = process.argv[2] ?? resolve(here, '../target/wasm32-unknown-unknown/release');
const ed = new Editor(await instantiate(readFileSync(resolve(dir, 'editor.wasm'))));
const cat = ed.catalog();

// the level in dB of a full-scale sine at f after effect id with settings p (missing ones at their defaults)
function measured(id, p, f, rate) {
  const n = rate, x = new Float32Array(n);
  for (let i = 0; i < n; i++) x[i] = Math.sin((2 * Math.PI * f * i) / rate);
  const pid = ed.projectNew(rate, 1);
  ed.load(pid, ed.sourcePcm(rate, [x]));
  const e = cat.effects.find((x) => x.id === id);
  ed.effect(pid, 0, n, id, e.params.map((q) => p[q.id] ?? q.default));
  const y = ed.render(pid, n / 2, n / 2, 1); // the second half: the filter has settled
  let ms = 0;
  for (const v of y) ms += v * v;
  return 10 * Math.log10((2 * ms) / y.length);
}

function check(id, p, rate) {
  const e = cat.effects.find((x) => x.id === id), all = Object.fromEntries(e.params.map((q) => [q.id, p[q.id] ?? q.default]));
  const bs = bands(id, all, rate);
  let worst = 0;
  for (const f of [40, 100, 250, 700, 1000, 1900, 4000, 8000, 12000, 16000]) {
    const want = totalDb(bs, f, rate), got = measured(id, all, f, rate);
    if (want < -60) continue; // far in the stop band: below the measure's precision
    worst = Math.max(worst, Math.abs(got - want));
    assert.ok(Math.abs(got - want) < 0.05, `${id} ${JSON.stringify(p)} at ${f} Hz: curve ${want.toFixed(3)} dB, engine ${got.toFixed(3)} dB`);
  }
  return worst;
}

let worst = 0;
for (const rate of [44100, 48000]) {
  worst = Math.max(worst,
    check('eq', { low_freq: 150, low_gain: 6, mid_freq: 1900, mid_gain: -9, mid_q: 2.5, high_freq: 6000, high_gain: 4 }, rate),
    check('eq', { low_gain: -12, mid_gain: 0, high_gain: -3 }, rate),
    check('highpass', { freq: 250, slope: 0 }, rate),
    check('highpass', { freq: 700, slope: 1 }, rate),
    check('lowpass', { freq: 4000, slope: 1 }, rate),
    check('bandpass', { freq: 1000, width: 2, slope: 0 }, rate),
    check('bandpass', { freq: 3000, width: 0.7, slope: 1 }, rate),
    check('bandstop', { freq: 1900, width: 0.5, slope: 0 }, rate),
    check('bandstop', { freq: 250, width: 1.5, slope: 1 }, rate));
}
console.log(`eq curve ok: the curve within ${worst.toExponential(1)} dB of the engine`);
