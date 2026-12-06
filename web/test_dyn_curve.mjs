// test_dyn_curve.mjs — the level curve drawn over the compressor and the limiter (ui/src/lib/dyncurve.js) checked
// against the real engine: a steady sine through each effect in editor.wasm, its level measured once the gain has
// settled, against the curve at that level. Run: node web/test_dyn_curve.mjs [wasm dir].
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Editor } from './ui/public/wasm-api.js';
import { outDb, reductionDb, ratioFor, HAS_DYNAMICS } from './ui/src/lib/dyncurve.js';

const here = dirname(fileURLToPath(import.meta.url));
const dir = process.argv[2] ?? resolve(here, '../target/wasm32-unknown-unknown/release');
const ed = new Editor(await instantiate(readFileSync(resolve(dir, 'editor.wasm'))));
const cat = ed.catalog();
const RATE = 44100;

// the last quarter of 4 s of a 1 kHz sine at `level` dBFS through effect id: its amplitude (from the power) and its
// highest sample, both in dBFS
function measured(id, all, level) {
  const n = 4 * RATE, x = new Float32Array(n), a = 10 ** (level / 20);
  for (let i = 0; i < n; i++) x[i] = a * Math.sin((2 * Math.PI * 1000 * i) / RATE);
  const pid = ed.projectNew(RATE, 1);
  ed.load(pid, ed.sourcePcm(RATE, [x]));
  const e = cat.effects.find((x) => x.id === id);
  ed.effect(pid, 0, n, id, e.params.map((q) => all[q.id]));
  const y = ed.render(pid, 3 * RATE, RATE, 1);
  let ms = 0, peak = 0;
  for (const v of y) { ms += v * v; peak = Math.max(peak, Math.abs(v)); }
  return { level: 10 * Math.log10((2 * ms) / y.length), peak: 20 * Math.log10(peak) };
}
const settings = (id, p) => Object.fromEntries(cat.effects.find((x) => x.id === id).params.map((q) => [q.id, p[q.id] ?? q.default]));

// both effects are in the catalog, with the settings the curve reads
assert.deepEqual([...HAS_DYNAMICS].filter((id) => !cat.effects.some((e) => e.id === id)), []);
for (const k of ['threshold', 'ratio', 'knee', 'makeup']) assert.ok(k in settings('compressor', {}), k);
assert.ok('ceiling' in settings('limiter', {}));

// the compressor: under, in and over the knee, hard and soft, with makeup (a slow release: the level detector, a
// peak envelope, then sags by less than 0.01 dB between two peaks of the sine)
let worst = 0;
for (const p of [{ threshold: -18, ratio: 3, knee: 6 }, { threshold: -30, ratio: 8, knee: 0, makeup: 6 }, { threshold: -12, ratio: 2, knee: 12, makeup: 3 }, { threshold: -40, ratio: 20, knee: 24 }]) {
  const all = settings('compressor', { ...p, release: 2000 });
  for (const level of [-50, -33, -24, -19, -15, -9, -3]) {
    const want = outDb('compressor', all, level), got = measured('compressor', all, level).level;
    worst = Math.max(worst, Math.abs(got - want));
    assert.ok(Math.abs(got - want) < 0.05, `compressor ${JSON.stringify(p)} at ${level} dBFS: curve ${want.toFixed(3)}, engine ${got.toFixed(3)}`);
  }
}
// the limiter: a sound under the ceiling is left as it is, one over it comes out at the ceiling, never past
for (const ceiling of [-1, -6, -12]) {
  const all = settings('limiter', { ceiling, release: 1000 });
  for (const level of [-30, -14, -8, -3, 0]) {
    const want = outDb('limiter', all, level), got = measured('limiter', all, level).peak;
    worst = Math.max(worst, Math.abs(got - want));
    assert.ok(got <= ceiling + 1e-4, `limiter ${ceiling}: a peak at ${got}`);
    assert.ok(Math.abs(got - want) < 0.05, `limiter ${ceiling} at ${level} dBFS: curve ${want.toFixed(3)}, engine ${got.toFixed(3)}`);
  }
}
// the curve itself: no reduction under the knee, continuous at its ends, the slope 1 / ratio above
{
  const v = settings('compressor', { threshold: -20, ratio: 4, knee: 10 });
  assert.equal(reductionDb(v, -40), 0);
  assert.ok(Math.abs(reductionDb(v, -25)) < 1e-12 && Math.abs(reductionDb(v, -15) - -0.75 * 5) < 1e-12);
  assert.ok(Math.abs((outDb('compressor', v, -4) - outDb('compressor', v, -8)) - 1) < 1e-12);
  // the right end dragged: the ratio that brings full scale to a level, and back
  assert.ok(Math.abs(ratioFor(v, outDb('compressor', v, 0)) - 4) < 1e-12);
  assert.equal(ratioFor(v, -30), Infinity);
  assert.equal(ratioFor({ ...v, threshold: 0 }, -3), null);
}
console.log(`dyn curve ok: the curve within ${worst.toExponential(1)} dB of the engine`);
