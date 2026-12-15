// test_generator.mjs — sounds from a formula (ui/public/generator-worker.js, ui/src/lib/generator.js) under Node:
// every one of the synthetic data runs, in range, as long as said and the same twice, and keeps what it shows; the samples are the formula's; stereo; the errors
// say what and on which line; the duration, rate and length limits; the formula carried by a link comes back
// whole; the square wave, the sawtooth and their Fourier series have the harmonics they say; the Shepard scale
// comes back to itself after twelve notes; the two close tones are found by the lines; the AM and FM tone
// demodulated (analysis.wasm) gives back its two laws. Run: node web/test_generator.mjs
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
// crossing chirps are the same sound, reversed, on each side
{
  const rms = (x, a, b) => Math.sqrt(x.subarray(a, b).reduce((s, v) => s + v * v, 0) / (b - a));
  const of = (name) => run(FORMULAS.find((f) => f.name === name).code);
  const v = of('Noisy vowels'), r = v.rate, clean = of('Synthetic vowels');
  const noise = rms(v.chans[0], Math.round(0.1 * r), Math.round(0.7 * r));
  const voice = rms(clean.chans[0], 0, clean.chans[0].length) * (0.055 / 0.098); // the vowels as scaled in the noisy ones
  assert.ok(Math.abs(20 * Math.log10(voice / noise) - 10) < 0.3, `SNR ${20 * Math.log10(voice / noise)}`);
  const x = of('Crossing chirps (stereo)'), n = x.chans[0].length;
  for (const k of [1000, 50000, 100000]) assert.ok(Math.abs(Math.abs(x.chans[0][k]) - Math.abs(x.chans[1][n - k])) < 2e-3);
}
// the square wave, the sawtooth and their Fourier series, read over whole periods (200 samples) away from the
// fades: the amplitude of harmonic k of a wave sampled 200 times a period is 4 / (200 sin(πk/200)) for the square's
// odd ones and 2 / (200 sin(πk/200)) for every one of the sawtooth's (4/(πk) and 2/(πk) to 0.1 % up to k = 5), here
// halved, within 1e-6; the square has no even harmonic and nothing between the harmonics (1e-6); the series holds
// i sines in its i-th stretch, each at its closed-form amplitude (1e-6), and with all 12 is nearer the wave (RMS)
// than with one: under 0.08 against the square, under 0.11 against the sawtooth
{
  const of = (name, edit = (c) => c) => run(edit(FORMULAS.find((f) => f.name === name).code)).chans[0];
  const P = 200, N = 20 * P; // 20 periods: bins 0.05 harmonic apart
  const amp = (x, from, h) => { // the amplitude at harmonic h (may be between two) over N samples from `from`
    let re = 0, im = 0;
    for (let n = 0; n < N; n++) { const a = (2 * Math.PI * h * n) / P; re += x[from + n] * Math.cos(a); im -= x[from + n] * Math.sin(a); }
    return (2 * Math.hypot(re, im)) / N;
  };
  const sq = of('Square wave'), saw = of('Sawtooth'), at = 44100;
  for (let k = 1; k <= 9; k++) {
    const exact = 1 / (P * Math.sin((Math.PI * k) / P));
    assert.ok(Math.abs(amp(sq, at, k) - (k % 2 ? 0.5 * 4 * exact : 0)) < 1e-6, `square, harmonic ${k}: ${amp(sq, at, k)}`);
    assert.ok(Math.abs(amp(saw, at, k) - 0.5 * 2 * exact) < 1e-6, `sawtooth, harmonic ${k}: ${amp(saw, at, k)}`);
    assert.ok(amp(sq, at, k + 0.5) < 1e-6 && amp(saw, at, k + 0.5) < 1e-6, `between harmonics ${k} and ${k + 1}`);
  }
  assert.ok(Math.abs(amp(sq, at, 1) - 0.5 * 4 / Math.PI) < 1e-4 && Math.abs(amp(saw, at, 1) - 0.5 * 2 / Math.PI) < 1e-4);
  const rms = (x, y, from) => { let e = 0; for (let n = 0; n < N; n++) e += (x[from + n] - y[P + n]) ** 2; return Math.sqrt(e / N); };
  const stretch = (i) => (i - 1) * 100 * P + 40 * P; // inside the i-th stretch, on a period's start
  for (const [wave, ref, odd, scale, near] of [['square', sq, true, 4 / Math.PI, 0.08], ['sawtooth', saw, false, 2 / Math.PI, 0.11]]) {
    const fs = of('Fourier series', (c) => c.replace("const wave = 'square';", `const wave = '${wave}';`));
    assert.equal(fs.length, 12 * 100 * P);
    for (const i of [1, 2, 5, 12]) {
      for (let j = 1; j <= 13; j++) {
        const k = odd ? 2 * j - 1 : j, want = j <= i ? (0.5 * scale) / k : 0;
        assert.ok(Math.abs(amp(fs, stretch(i), k) - want) < 1e-6, `${wave}, stretch ${i}, harmonic ${k}: ${amp(fs, stretch(i), k)}`);
      }
      if (odd) assert.ok(amp(fs, stretch(i), 2) < 1e-6 && amp(fs, stretch(i), 4) < 1e-6);
    }
    const first = rms(fs, ref, stretch(1)), last = rms(fs, ref, stretch(12));
    assert.ok(last < near && last < first / 2, `${wave}: RMS from the wave ${first} with one sine, ${last} with twelve`);
  }
}
// the two close tones: with no noise (snr = Infinity), each is at 0.3 over a second, where both turn a whole
// number of times (1e-6); the noise added is white at 20 dB under each tone (0.2 dB); and the lines the page asks
// for (the central 16384 samples, bands decimated by 32, root-MUSIC and ESPRIT) are those two and no other
// within 20 dB: 1000 and 1020 Hz within 0.5 Hz, at 0.3 within 1 dB
{
  const code = FORMULAS.find((f) => f.name === 'Two close tones').code;
  const x = run(code).chans[0], clean = run(code.replace('const snr = 20;', 'const snr = Infinity;')).chans[0], N = 44100;
  for (const f of [1000, 1020, 1010]) {
    let re = 0, im = 0;
    for (let n = 0; n < N; n++) { const a = (2 * Math.PI * f * n) / N; re += clean[N + n] * Math.cos(a); im += clean[N + n] * Math.sin(a); }
    assert.ok(Math.abs((2 * Math.hypot(re, im)) / N - (f === 1010 ? 0 : 0.3)) < 1e-6, `two tones: ${f} Hz`);
  }
  let e = 0;
  for (let n = 0; n < x.length; n++) e += (x[n] - clean[n]) ** 2;
  const snr = 20 * Math.log10(0.3 / Math.SQRT2 / Math.sqrt(e / x.length));
  assert.ok(Math.abs(snr - 20) < 0.2, `two tones: SNR ${snr}`);
  const { instantiate, Analysis } = await import('./ui/public/wasm-api.js');
  const A = new Analysis(await instantiate(readFileSync(resolve(here, '../target/wasm32-unknown-unknown/release/analysis.wasm'))));
  const mid = x.slice((x.length - 16384) >> 1, ((x.length - 16384) >> 1) + 16384);
  for (const esprit of [false, true]) {
    const lines = A.subspace(mid, { m: 64, esprit, d: 32, w0: (2 * Math.PI * 20) / 44100 }).lines
      .map((l) => ({ hz: (l.omega * 44100) / (2 * Math.PI), db: 20 * Math.log10(l.amplitude) }))
      .filter((l) => l.db > 20 * Math.log10(0.3) - 20).sort((p, q) => p.hz - q.hz);
    const said = `${esprit ? 'ESPRIT' : 'root-MUSIC'}: ${lines.map((l) => `${l.hz.toFixed(2)} Hz ${l.db.toFixed(1)} dB`).join(', ')}`;
    assert.equal(lines.length, 2, said);
    lines.forEach((l, i) => assert.ok(Math.abs(l.hz - [1000, 1020][i]) < 0.5 && Math.abs(l.db - 20 * Math.log10(0.3)) < 1, said));
  }
}
// the Shepard scale: its second turn of twelve notes is its first (1e-5); every note has the same power (the
// bell's squares add up to the same whatever the step: RMS within 1 % over 0.2 s inside each note); the first note
// holds its sines at 27.5 · 2^o Hz under the raised cosine, read over 0.2 s, where each from 55 Hz up turns a whole
// number of times (1e-5; the lowest, 5.5 turns, is where the bell is 0), and nothing an octave over the last
{
  const x = run(FORMULAS.find((f) => f.name === 'Shepard scale').code).chans[0], note = 13230, turn = 12 * note, N = 8820, from = 1764;
  for (let n = 0; n < turn; n += 7) assert.ok(Math.abs(x[n] - x[n + turn]) < 1e-5, `Shepard: sample ${n} against a turn later`);
  const power = Array.from({ length: 12 }, (_, k) => Math.sqrt(x.subarray(k * note + from, k * note + from + N).reduce((s, v) => s + v * v, 0) / N));
  for (const p of power) assert.ok(Math.abs(p / power[0] - 1) < 0.01, `Shepard: RMS per note ${power.map((v) => v.toFixed(4))}`);
  for (let o = 1; o <= 9; o++) {
    const f = 27.5 * 2 ** o;
    let re = 0, im = 0;
    for (let n = 0; n < N; n++) { const a = (2 * Math.PI * f * (from + n)) / 44100; re += x[from + n] * Math.cos(a); im += x[from + n] * Math.sin(a); }
    const want = o < 9 ? 0.2 * (0.5 - 0.5 * Math.cos((2 * Math.PI * o) / 9)) : 0;
    assert.ok(Math.abs((2 * Math.hypot(re, im)) / N - want) < 1e-5, `Shepard: the sine at ${f} Hz, ${(2 * Math.hypot(re, im)) / N} for ${want}`);
  }
}
// the AM and FM tone is what its code says: demodulated (a_inst, by the analytic signal and by the Teager-Kaiser
// operator, whole and through a band around it), its amplitude is 0.5·(1 + 0.6 cos 2π·3t) within 0.005 (a column
// keeps its largest value) and its frequency 1500 + 400 cos 2π·2t Hz within 0.5 Hz, away from the ends; with both
// indices at 0 it is the carrier alone
{
  const { instantiate, Analysis } = await import('./ui/public/wasm-api.js');
  const A = new Analysis(await instantiate(readFileSync(resolve(here, '../target/wasm32-unknown-unknown/release/analysis.wasm'))));
  const r = run(FORMULAS.find((f) => f.name === 'AM and FM').code), x = r.chans[0], n = x.length, bins = 3000;
  for (const [method, lo, hi] of [[0, 0, 0.5], [1, 0, 0.5], [0, 500 / r.rate, 3000 / r.rate], [1, 500 / r.rate, 3000 / r.rate]]) {
    const { v } = A.inst(x, { method, lo, hi, bins });
    for (let j = 100; j < bins - 100; j++) {
      const t = ((j + 0.5) * n) / bins / r.rate, what = `method ${method}, band ${lo}–${hi}, t = ${t.toFixed(3)} s`;
      assert.ok(Math.abs(v[4 * j + 2] - 0.5 * (1 + 0.6 * Math.cos(2 * Math.PI * 3 * t))) < 0.005, `amplitude, ${what}`);
      assert.ok(Math.abs(v[4 * j + 3] * r.rate - (1500 + 400 * Math.cos(2 * Math.PI * 2 * t))) < 0.5, `frequency, ${what}`);
    }
  }
  const bare = run(FORMULAS.find((f) => f.name === 'AM and FM').code.replace('const m = 0.6;', 'const m = 0;').replace('const beta = 200;', 'const beta = 0;')).chans[0];
  for (const k of [5000, 60000, 120000]) assert.ok(Math.abs(bare[k] - 0.5 * Math.cos(2 * Math.PI * 1500 * k / 44100)) < 1e-6);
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

console.log(`generator ok: ${FORMULAS.length} formulas, helpers, errors, links, the waves' harmonics, the AM and FM tone demodulated`);
