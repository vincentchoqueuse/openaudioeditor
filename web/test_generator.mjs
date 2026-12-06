// test_generator.mjs — sounds from a formula (ui/public/generator-worker.js, ui/src/lib/generator.js) under Node:
// every one of the synthetic data runs, in range, as long as said and the same twice, and keeps what it shows; the samples are the formula's; stereo; the errors
// say what and on which line; the duration, rate and length limits; the formula carried by a link comes back
// whole; the modulated tone demodulated (analysis.wasm) gives back its two laws. Run: node web/test_generator.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const replies = [];
globalThis.self = { postMessage: (m) => replies.push(m) };
new Function(readFileSync(resolve(here, 'ui/public/generator-worker.js'), 'utf8'))();
const run = (code) => {
  replies.length = 0;
  self.onmessage({ data: { id: 7, code } });
  assert.equal(replies[0].id, 7);
  return replies[0];
};
globalThis.location = { origin: 'https://example.org', pathname: '/openaudioeditor/', hash: '' };
const { FORMULAS, formulaLink, formulaFromLink } = await import('./ui/src/lib/generator.js');

// the synthetic data: no error, finite, at most full scale, what the list says (length, rate, channels), the same
// twice (seeded random numbers); each named and described once
assert.equal(new Set(FORMULAS.map((f) => f.name)).size, FORMULAS.length);
for (const f of FORMULAS) {
  const a = run(f.code);
  assert.ok(!a.error, `${f.name}: ${a.error}`);
  assert.ok(a.peak > 0.05 && a.peak <= 1, `${f.name}: peak ${a.peak}`);
  assert.ok(f.desc, `${f.name}: no description`);
  assert.deepEqual([a.chans[0].length, a.rate, a.chans.length], [Math.round(f.seconds * f.rate), f.rate, f.channels], f.name);
  const b = run(f.code);
  for (let c = 0; c < a.chans.length; c++) assert.deepEqual(a.chans[c], b.chans[c], `${f.name}: not the same twice`);
}

// the samples are the formula's, at t = n / rate
{
  const r = run('const duration = 0.5, rate = 8000;\nfunction signal(t, n) { return n % 2 ? 0.25 : 0.5 * cos(TAU * 100 * t); }');
  assert.equal(r.rate, 8000);
  assert.equal(r.chans.length, 1);
  assert.equal(r.chans[0].length, 4000);
  for (const n of [0, 2, 1000, 3998]) assert.ok(Math.abs(r.chans[0][n] - 0.5 * Math.cos(2 * Math.PI * 100 * n / 8000)) < 1e-7);
  assert.equal(r.chans[0][1], 0.25);
}
// `export` accepted; the defaults: 3 s at 44.1 kHz; stereo from an array
{
  const r = run('export function signal(t) { return [sin(TAU * 440 * t), 0.5]; }');
  assert.equal(r.rate, 44100);
  assert.equal(r.chans.length, 2);
  assert.equal(r.chans[0].length, 3 * 44100);
  assert.equal(r.chans[1][1234], 0.5);
}
// the helpers: a linear chirp's phase, a Gaussian, MATLAB's square and sawtooth
{
  const r = run('const duration = 1, rate = 8000;\nfunction signal(t) { return chirp(t, 100, 900, 1) * gauss(t, 0.5, 0.1); }');
  const t = 0.3;
  assert.ok(Math.abs(r.chans[0][2400] - Math.cos(2 * Math.PI * (100 * t + 400 * t * t)) * Math.exp(-2)) < 1e-6);
  const q = run('const duration = 1, rate = 8000;\nfunction signal(t) { return [square(TAU * 2 * t), sawtooth(TAU * 2 * t), sawtooth(TAU * 2 * t, 0.5)]; }');
  assert.deepEqual([q.chans[0][1000], q.chans[0][3000]], [1, -1]); // t = 1/8 s: first half of the period
  assert.ok(Math.abs(q.chans[1][1000] - (-0.5)) < 1e-6); // a quarter of the period: −1 + 2·¼
  assert.ok(Math.abs(q.chans[2][1000] - 0) < 1e-6); // the triangle at a quarter: 0, rising
}
// an exponential chirp's phase (its frequency f0·(f1/f0)^(t/T)); the fade: 0 at the ends, 1 inside, half-way at d/2
{
  const r = run('const duration = 1, rate = 8000;\nfunction signal(t) { return [expchirp(t, 100, 1600, 1), expchirp(t, 300, 300, 1), fade(t, duration, 0.1)]; }');
  const t = 0.5;
  assert.ok(Math.abs(r.chans[0][4000] - Math.cos(2 * Math.PI * 100 * (16 ** t - 1) / Math.log(16))) < 1e-6);
  assert.ok(Math.abs(r.chans[1][4000] - Math.cos(2 * Math.PI * 300 * t)) < 1e-6); // f0 = f1: a tone
  assert.equal(r.chans[2][0], 0);
  assert.ok(Math.abs(r.chans[2][400] - 0.5) < 1e-6 && Math.abs(r.chans[2][7600] - 0.5) < 1e-6);
  assert.equal(r.chans[2][800], 1);
  assert.equal(r.chans[2][4000], 1);
}
// the synthetic data keep what they show: the noisy vowels start with noise alone, 10 dB under the vowels; the
// impulses are single samples, 250 ms apart; the crossing chirps are the same sound, reversed, on each side
{
  const rms = (x, a, b) => Math.sqrt(x.subarray(a, b).reduce((s, v) => s + v * v, 0) / (b - a));
  const of = (name) => run(FORMULAS.find((f) => f.name === name).code);
  const v = of('Noisy vowels'), r = v.rate, clean = of('Synthetic vowels');
  const noise = rms(v.chans[0], Math.round(0.1 * r), Math.round(0.7 * r));
  const voice = rms(clean.chans[0], 0, clean.chans[0].length) * (0.055 / 0.098); // the vowels as scaled in the noisy ones
  assert.ok(Math.abs(20 * Math.log10(voice / noise) - 10) < 0.3, `SNR ${20 * Math.log10(voice / noise)}`);
  const imp = of('Impulses').chans[0], at = [...imp.keys()].filter((n) => imp[n] !== 0);
  assert.equal(at.length, 11 + 3);
  assert.deepEqual(at.slice(0, 3), [11025, 22050, 33075]);
  assert.equal(at[3] - at[2], Math.round(0.003 * 44100));
  const x = of('Crossing chirps (stereo)'), n = x.chans[0].length;
  for (const k of [1000, 50000, 100000]) assert.ok(Math.abs(Math.abs(x.chans[0][k]) - Math.abs(x.chans[1][n - k])) < 2e-3);
}
// the modulated tone is what its code says: demodulated (a_inst, by the analytic signal and by the Teager-Kaiser
// operator, whole and through a band around it), its amplitude is 0.5·(1 + 0.6 cos 2π·3t) within 0.005 (a column
// keeps its largest value) and its frequency 1500 + 400 sin 2π·2t Hz within 0.5 Hz, away from the ends
{
  const { instantiate, Analysis } = await import('./ui/public/wasm-api.js');
  const A = new Analysis(await instantiate(readFileSync(resolve(here, '../target/wasm32-unknown-unknown/release/analysis.wasm'))));
  const r = run(FORMULAS.find((f) => f.name === 'Modulated tone').code), x = r.chans[0], n = x.length, bins = 3000;
  for (const [method, lo, hi] of [[0, 0, 0.5], [1, 0, 0.5], [0, 500 / r.rate, 3000 / r.rate], [1, 500 / r.rate, 3000 / r.rate]]) {
    const { v } = A.inst(x, { method, lo, hi, bins });
    for (let j = 100; j < bins - 100; j++) {
      const t = ((j + 0.5) * n) / bins / r.rate, what = `method ${method}, band ${lo}–${hi}, t = ${t.toFixed(3)} s`;
      assert.ok(Math.abs(v[4 * j + 2] - 0.5 * (1 + 0.6 * Math.cos(2 * Math.PI * 3 * t))) < 0.005, `amplitude, ${what}`);
      assert.ok(Math.abs(v[4 * j + 3] * r.rate - (1500 + 400 * Math.sin(2 * Math.PI * 2 * t))) < 0.5, `frequency, ${what}`);
    }
  }
}
// a state kept between calls (the first call is sample 0, once)
{
  const r = run('const duration = 0.01, rate = 8000;\nlet k = 0;\nfunction signal(t) { return k++ / 1000; }');
  assert.equal(r.chans[0][0], 0);
  assert.ok(Math.abs(r.chans[0][79] - 0.079) < 1e-6);
}
// the errors: what, and the line of the code when known
{
  const e1 = run('const duration = 0.1;\nfunction signal(t) {\n  return t.a.b;\n}');
  assert.match(e1.error, /TypeError/);
  assert.equal(e1.line, 3);
  const e2 = run('const duration = 0.1;\nfunction signal(t) {\n  return ;;) 1\n}');
  assert.match(e2.error, /SyntaxError/);
  assert.match(run('const x = 1;').error, /Define a function signal/);
  assert.match(run('function signal(t) { return t > 1 ? NaN : 0; }').error, /NaN at t = 1/);
  assert.match(run('const rate = 0.5;\nfunction signal(t) { return 0; }').error, /rate/);
  assert.equal(run('const duration = 2, rate = 250;\nfunction signal(t) { return sin(TAU * 10 * t); }').chans[0].length, 500); // data rates too
  assert.match(run('const duration = -1;\nfunction signal(t) { return 0; }').error, /duration/);
  assert.match(run('const duration = 1e5;\nfunction signal(t) { return 0; }').error, /too long/);
  assert.match(run('const duration = 0.1;\nfunction signal(t) { return t < 0.05 ? [0, 0] : 0; }').error, /channels/);
  const e3 = run('const duration = 0.1;\nconst y = 1;\nfunction signal(t) {\n  const x = 2;\n  return x + nope;\n}');
  assert.equal(e3.line, 5);
}
// a formula in a link, back whole (accents and symbols included)
for (const f of FORMULAS) {
  const url = await formulaLink(f.code);
  assert.ok(url.startsWith('https://example.org/openaudioeditor/#f='));
  assert.equal(await formulaFromLink(new URL(url).hash), f.code);
}
assert.equal(await formulaFromLink('#f=not-a-formula'), null);
assert.equal(await formulaFromLink(''), null);

console.log(`generator ok: ${FORMULAS.length} formulas, helpers, errors, links, the modulated tone demodulated`);
