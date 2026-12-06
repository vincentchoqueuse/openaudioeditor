// generator-worker.js — a sound from a formula. The page posts { id, code }: JavaScript that defines
// `signal(t, n)` (called once per sample: t in seconds, n the sample's index; it returns a number for a mono sound,
// or an array, one value per channel), and optionally `duration` (seconds, 3 when absent) and `rate` (samples per
// second, 44100 when absent). `export` before them is accepted and ignored. In scope, without `Math.`: every
// function of Math, PI, E, TAU, and a few helpers (below). Random numbers are seeded (the same code always gives
// the same sound), Math.random included. The worker answers { id, rate, chans, peak, ms } with the channels as
// Float32Arrays (transferred), or { id, error, line } (line: of the code, from 1, when known). It runs apart from
// the page: the page ends it if it takes too long (an endless loop), and the code reaches nothing of the page.

const MAX_SAMPLES = 24e6; // frames × channels: about 9 minutes of mono at 44.1 kHz
const HEAD = 4; // lines added before the code: two by Function itself, two by `wrap`

// ---- helpers in scope ----

let seed = 1;
function rand() { // mulberry32: uniform in [0, 1)
  seed = (seed + 0x6d2b79f5) | 0;
  let x = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
  return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
}
let spare = null;
function randn() { // standard normal (Box-Muller, the second value kept for the next call)
  if (spare !== null) { const v = spare; spare = null; return v; }
  let u = 0;
  while (u === 0) u = rand();
  const r = Math.sqrt(-2 * Math.log(u)), a = 2 * Math.PI * rand();
  spare = r * Math.sin(a);
  return r * Math.cos(a);
}
const wrapPhase = (x) => { const p = x / (2 * Math.PI); return p - Math.floor(p); }; // in [0, 1)
const helpers = {
  TAU: 2 * Math.PI,
  rand,
  randn,
  /** a Gaussian bump: exp(−(t − t0)² / 2σ²), 1 at t0 */
  gauss: (t, t0, sigma) => Math.exp(-0.5 * ((t - t0) / sigma) ** 2),
  /** a linear chirp, cos of its phase: f0 at t = 0 to f1 at t = T (Hz) */
  chirp: (t, f0, f1, T) => Math.cos(2 * Math.PI * (f0 * t + ((f1 - f0) * t * t) / (2 * T))),
  /** an exponential chirp, cos of its phase: f0 at t = 0 to f1 at t = T (Hz), the frequency times f1 / f0 over T */
  expchirp: (t, f0, f1, T) => {
    const k = Math.log(f1 / f0);
    return Math.cos(2 * Math.PI * f0 * (Math.abs(k) < 1e-12 ? t : (T / k) * Math.expm1((k * t) / T)));
  },
  /** a fade in and out: 0 at t = 0 and t = T, 1 from d to T − d (seconds; 10 ms when absent), a raised cosine between */
  fade: (t, T, d = 0.01) => {
    const u = Math.min(t, T - t) / d;
    return u <= 0 ? 0 : u >= 1 ? 1 : 0.5 - 0.5 * Math.cos(Math.PI * u);
  },
  /** as MATLAB's: a square wave of period 2π, between −1 and 1, high for `duty` % of the period */
  square: (x, duty = 50) => (wrapPhase(x) < duty / 100 ? 1 : -1),
  /** as MATLAB's: a sawtooth of period 2π rising from −1 to 1 (width 1), a triangle with width 0.5 */
  sawtooth: (x, width = 1) => {
    const p = wrapPhase(x);
    if (width >= 1) return 2 * p - 1;
    if (width <= 0) return 1 - 2 * p;
    return p < width ? -1 + (2 * p) / width : 1 - (2 * (p - width)) / (1 - width);
  },
  /** sin(πx) / (πx), 1 at 0 */
  sinc: (x) => (x === 0 ? 1 : Math.sin(Math.PI * x) / (Math.PI * x)),
  /** 0 before t0, 1 from t0 */
  step: (t, t0 = 0) => (t >= t0 ? 1 : 0),
  /** 1 in [a, b), 0 elsewhere */
  rect: (t, a, b) => (t >= a && t < b ? 1 : 0),
  /** the frequency of a MIDI note (69: A4, 440 Hz; 60: middle C) */
  midi: (note) => 440 * 2 ** ((note - 69) / 12),
  /** an amplitude from decibels: 10^(dB / 20) */
  db: (x) => 10 ** (x / 20),
};
const mathNames = Object.getOwnPropertyNames(Math).filter((k) => k !== 'random');
const scope = { ...Object.fromEntries(mathNames.map((k) => [k, Math[k]])), ...helpers };
const names = Object.keys(scope);

// the user's code inside a function of its own, so its names may shadow the helpers'
function wrap(code) {
  const body = code.replace(/^(\s*)export\s+(?=(const|let|var|function|async)\b)/gm, '$1');
  return `"use strict";\nreturn (function () {\n${body}\n;return [typeof signal === 'function' ? signal : null, typeof duration === 'undefined' ? undefined : duration, typeof rate === 'undefined' ? undefined : rate];\n})();`;
}

// the line of the user's code an error comes from, read in its stack (V8: "<anonymous>:L:C"; Firefox: "Function:L:C")
function lineOf(e) {
  const m = /(?:<anonymous>|Function):(\d+):\d+/.exec(e?.stack ?? '');
  const l = m ? +m[1] - HEAD : 0;
  return l > 0 ? l : 0;
}

function run(code) {
  seed = 1;
  spare = null;
  Math.random = rand;
  const t0 = performance.now();
  let made;
  try {
    made = new Function(...names, wrap(code))(...names.map((k) => scope[k]));
  } catch (e) {
    return { error: `${e.name}: ${e.message}`, line: e instanceof SyntaxError ? 0 : lineOf(e) };
  }
  const [signal, duration = 3, rate = 44100] = made;
  if (!signal) return { error: 'Define a function signal(t): it gives the sample at time t (seconds)', line: 0 };
  if (!(Number.isFinite(duration) && duration > 0)) return { error: `duration: a number of seconds above 0 is expected (got ${duration})`, line: 0 };
  if (!(Number.isInteger(rate) && rate >= 1 && rate <= 10e6)) return { error: `rate: a whole number of samples per second, 1 to 10 000 000, is expected (got ${rate})`, line: 0 };
  const frames = Math.round(duration * rate);
  if (frames < 1) return { error: `duration: ${duration} s is less than one sample`, line: 0 };
  let first;
  try { first = signal(0, 0); } catch (e) { return { error: `${e.name}: ${e.message} (at t = 0)`, line: lineOf(e) }; }
  const nch = Array.isArray(first) || ArrayBuffer.isView(first) ? first.length : 1;
  if (nch < 1 || nch > 8) return { error: `signal(t) returned ${nch} values: a number, or an array of 1 to 8 (one per channel), is expected`, line: 0 };
  if (frames * nch > MAX_SAMPLES) return { error: `${duration} s at ${rate} Hz × ${nch} channel${nch > 1 ? 's' : ''} is too long: up to ${Math.floor(MAX_SAMPLES / rate / nch)} s`, line: 0 };
  // the first call is sample 0 (called once only: the code may keep a state, a filter or a counter)
  const chans = Array.from({ length: nch }, () => new Float32Array(frames));
  let peak = 0;
  try {
    for (let n = 0; n < frames; n++) {
      const t = n / rate;
      const v = n === 0 ? first : signal(t, n);
      if (nch === 1) {
        const x = typeof v === 'number' ? v : Array.isArray(v) || ArrayBuffer.isView(v) ? v[0] : NaN;
        if (!Number.isFinite(x)) return { error: `signal(t) returned ${x} at t = ${+t.toFixed(6)} s (sample ${n}): a finite number is expected`, line: 0 };
        chans[0][n] = x;
        peak = Math.max(peak, Math.abs(x));
      } else {
        if (!(Array.isArray(v) || ArrayBuffer.isView(v)) || v.length !== nch) return { error: `signal(t) returned ${nch} channels at t = 0 but not at t = ${+t.toFixed(6)} s`, line: 0 };
        for (let c = 0; c < nch; c++) {
          const x = v[c];
          if (!Number.isFinite(x)) return { error: `signal(t)[${c}] is ${x} at t = ${+t.toFixed(6)} s (sample ${n}): a finite number is expected`, line: 0 };
          chans[c][n] = x;
          peak = Math.max(peak, Math.abs(x));
        }
      }
    }
  } catch (e) {
    return { error: `${e.name}: ${e.message}`, line: lineOf(e) };
  }
  return { rate, chans, peak, ms: performance.now() - t0 };
}

self.onmessage = (ev) => {
  const { id, code } = ev.data;
  const r = run(String(code ?? ''));
  self.postMessage({ id, ...r }, r.chans ? r.chans.map((c) => c.buffer) : []);
};
