// generator.js — sounds made from a formula: the client of generator-worker.js (one run at a time; a new run
// cancels the one under way, so typing never queues; a run longer than LIMIT_MS is ended: an endless loop), the
// synthetic data (the sidebar's sounds, each written as code: no audio file is shipped; also what a new formula
// starts from), and the formula carried in a link (#f=…, deflated and base64url-encoded).

const LIMIT_MS = 8000;
let worker = null, pending = null, nextId = 1;

function fresh() {
  worker?.terminate();
  worker = new Worker('generator-worker.js');
  worker.onmessage = (ev) => {
    if (pending && ev.data.id === pending.id) {
      const p = pending;
      pending = null;
      clearTimeout(p.timer);
      p.resolve(ev.data);
    }
  };
}

// { rate, chans, peak, ms } or { error, line } or { cancelled: true }
export function generate(code) {
  if (pending) { // the run under way is no longer wanted: end it rather than wait for it
    clearTimeout(pending.timer);
    pending.resolve({ cancelled: true });
    pending = null;
    fresh();
  }
  if (!worker) fresh();
  const id = nextId++;
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      if (pending?.id !== id) return;
      pending = null;
      fresh();
      resolve({ error: `Stopped after ${LIMIT_MS / 1000} s: an endless loop, or a sound too long to compute?`, line: 0 });
    }, LIMIT_MS);
    pending = { id, resolve, timer };
    worker.postMessage({ id, code });
  });
}

// ---- the synthetic data: sounds written as code, to open as they are or to start from ----

const HEAD = `// signal(t): the sample at time t (s), −1 to 1;
// [left, right] for stereo. In scope: Math's
// functions (sin, cos, exp, PI…), TAU, rand(),
// randn(), gauss(t, t0, σ), chirp(t, f0, f1, T),
// expchirp(t, f0, f1, T), fade(t, T, d),
// square(x), sawtooth(x), sinc(x), step(t, t0),
// rect(t, a, b), midi(note), db(x).
`;

// the voice of the three vowel sounds: one code, written in each of them
const VOICE = `// A voice: harmonics falling 12 dB per octave (the source) through three resonances (the formants).
// /a/, /i/ and /u/, 1 s each on a pitch falling from 140 to 110 Hz with vibrato, 0.15 s of silence after
const VOWELS = [                       // each formant: Hz, bandwidth Hz, gain dB
  [[730, 90, 0], [1090, 110, -4], [2440, 170, -16]],    // a
  [[270, 60, 0], [2290, 100, -10], [3010, 150, -14]],   // i
  [[300, 60, 0], [870, 90, -8], [2240, 150, -24]],      // u
];
const resonators = VOWELS.map((v) => v.map(([f, bw, g]) => {
  const r = exp(-PI * bw / rate);
  return { a1: -2 * r * cos(TAU * f / rate), a2: r * r, b: (1 - r) * db(g), y1: 0, y2: 0 };
}));
let phi = 0;
function voice(t) {                    // called once per sample, in order: it keeps the phase and the filters
  const i = floor(t / 1.15), u = t - 1.15 * i;   // the vowel, and the time in it
  if (t < 0 || i > 2 || u >= 1) return 0;
  const f0 = (140 - 30 * u) * (1 + 0.01 * sin(TAU * 5.5 * u));
  phi += TAU * f0 / rate;
  let source = 0;
  for (let k = 1; k < 60; k++) source += sin(k * phi) / (k * k);
  let x = 0;
  for (const o of resonators[i]) {     // the resonances, in parallel
    const y = o.b * source - o.a1 * o.y1 - o.a2 * o.y2;
    o.y2 = o.y1; o.y1 = y;
    x += y;
  }
  return x * fade(u, 1, 0.04);
}`;

// name, desc (one line: what it shows), what the code makes (seconds, rate, channels: checked by test_generator), code
export const FORMULAS = [
  {
    name: 'Square wave',
    desc: 'Half a period at +1, half at −1: the odd harmonics only, the k-th at 1/k',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// A square wave: +1 for half a period, −1 for the other.
// On the spectrum: the odd harmonics only (f0, 3 f0, 5 f0…), the k-th at 1/k
const duration = 3;
const rate = 44100;
const f0 = 220.5;                        // Hz: 200 samples a period, so what folds back at rate / 2 lands on the harmonics

function signal(t, n) {
  const phase = (n * f0 / rate) % 1;     // where we are in the period, 0 to 1
  return 0.5 * (phase < 0.5 ? 1 : -1) * fade(t, duration);
}
`,
  },
  {
    name: 'Sawtooth',
    desc: 'A ramp from −1 to 1 each period: every harmonic, the k-th at 1/k',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// A sawtooth: a ramp from −1 to 1, then back at once, each period.
// On the spectrum: every harmonic (f0, 2 f0, 3 f0…), the k-th at 1/k
const duration = 3;
const rate = 44100;
const f0 = 220.5;                        // Hz: 200 samples a period, so what folds back at rate / 2 lands on the harmonics

function signal(t, n) {
  const phase = (n * f0 / rate) % 1;     // where we are in the period, 0 to 1
  return 0.5 * (2 * phase - 1) * fade(t, duration);
}
`,
  },
  {
    name: 'Fourier series',
    desc: 'The square wave rebuilt sine by sine, one more every 100 periods; or the sawtooth',
    seconds: 1200 / 220.5, rate: 44100, channels: 1,
    code: `${HEAD}
// Fourier: a periodic wave is a sum of sines at the multiples of its frequency.
// Here the wave is rebuilt term by term, one more sine every 100 periods:
//   square   =  4/π · (sin x + sin 3x / 3 + sin 5x / 5 + …)    the odd harmonics
//   sawtooth = −2/π · (sin x + sin 2x / 2 + sin 3x / 3 + …)    every harmonic
// The ripple beside each jump gets narrower, never lower: 9 % of the jump (Gibbs)
const rate = 44100;
const f0 = 220.5;                        // Hz, as the Square wave and the Sawtooth
const wave = 'square';                   // or 'sawtooth'
const terms = 12;                        // sines at the end
const each = 100;                        // periods before the next sine
const duration = terms * each / f0;

function signal(t, n) {
  const x = TAU * n * f0 / rate;
  const count = min(terms, 1 + floor(n * f0 / rate / each));
  let sum = 0;
  for (let i = 1; i <= count; i++) {
    const k = wave === 'square' ? 2 * i - 1 : i;       // the harmonic's number
    sum += sin(k * x) / k;
  }
  return 0.5 * (wave === 'square' ? 4 / PI : -2 / PI) * sum * fade(t, duration);
}
`,
  },
  {
    name: 'Two close tones',
    desc: '1000 and 1020 Hz in a little noise: one line that beats, or two, by how long the frame is',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// Two sines 20 Hz apart, in a little white noise: they beat 20 times a second.
// A frame of T seconds tells apart what is 1 / T Hz apart or more: on the Spectrum, 1024 points
// (23 ms, 43 Hz) show one line, 8192 (186 ms, 5 Hz) show two.
// Its Lines (ESPRIT, root-MUSIC) give the two frequencies and their levels
const duration = 3;
const f1 = 1000, f2 = 1020;              // Hz
const snr = 20;                          // dB, each tone over the noise; Infinity: no noise

function signal(t) {
  const a = 0.3;                         // each tone's amplitude: its power a² / 2
  const sigma = a / sqrt(2) / db(snr);   // the noise's standard deviation
  return a * (sin(TAU * f1 * t) + sin(TAU * f2 * t)) * fade(t, duration, 0.05) + sigma * randn();
}
`,
  },
  {
    name: 'Linear chirp',
    desc: '100 Hz to 8 kHz in 3 s: a straight line on a linear axis',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
const duration = 3;   // seconds
const rate = 44100;   // samples per second

function signal(t) {
  const f0 = 100, f1 = 8000;   // Hz, at the start and the end
  return 0.5 * chirp(t, f0, f1, duration) * fade(t, duration);
}
// expchirp(t, f0, f1, duration) doubles the frequency at a steady pace: a straight line on a log axis
`,
  },
  {
    name: 'AM and FM',
    desc: 'One tone, its amplitude and its frequency each modulated by a sine: set the two modulation indices',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// One tone, its amplitude and its frequency each modulated by a sine:
//   x(t) = (1 + m cos 2π fa t) · cos(2π fc t + β sin 2π ff t)
// m, the AM index: 0 none, 1 down to silence. β, the FM index: the frequency moves by ± β · ff around fc.
// Slow, as here: a line that wavers, the two laws the Instantaneous view reads (View → Add a view).
// Fast (fa = ff = 100, beta = 2): lines on the spectrum, at fc ± fa and at fc ± k · ff
const duration = 3;
const fc = 1500;                         // Hz, the carrier
const m = 0.6;                           // AM index
const fa = 3;                            // Hz, how fast the amplitude moves
const beta = 200;                        // FM index: ± beta · ff = 400 Hz
const ff = 2;                            // Hz, how fast the frequency moves

function signal(t) {
  const amplitude = 0.5 * (1 + m * cos(TAU * fa * t));
  const phase = TAU * fc * t + beta * sin(TAU * ff * t);   // its slope / 2π: fc + beta · ff · cos(2π ff t)
  return amplitude * cos(phase) * fade(t, duration, 0.02);
}
`,
  },
  {
    name: 'Shepard scale',
    desc: 'Twelve semitones up, again and again, and never higher: sines an octave apart under a fixed bell',
    seconds: 7.2, rate: 44100, channels: 1,
    code: `${HEAD}
// A Shepard scale: twelve semitones up, again and again, and it never gets higher.
// Each note is sines an octave apart under a bell that stays where it is on the log-frequency axis:
// the sine that leaves at the top is too faint to be missed, and so is the one that comes in at the bottom.
// After twelve notes the sound is the one it started from: see it on a spectrogram with a log axis, loop it
const duration = 7.2;                    // two turns of twelve notes
const rate = 44100;
const note = 0.3;                        // seconds a note
const low = 27.5;                        // Hz, the lowest sine (A0)
const octaves = 9;                       // sines in a note: up to 13 kHz
const up = true;                         // false: down, for ever too

function signal(t) {
  const k = floor(t / note), u = t - k * note;       // the note, and the time in it
  const step = ((up ? k : -k) % 12 + 12) % 12;       // semitones over the lowest note, 0 to 11
  let x = 0;
  for (let o = 0; o < octaves; o++) {
    const place = (o + step / 12) / octaves;         // on the log axis, 0 (low) to 1
    const bell = 0.5 - 0.5 * cos(TAU * place);       // a raised cosine: 0 at both ends
    x += bell * sin(TAU * low * 2 ** (o + step / 12) * u);
  }
  return 0.2 * x * fade(u, note, 0.02);
}
`,
  },
  {
    name: 'Test signal',
    desc: 'A linear chirp, a sinusoidal FM, a tone from 2 s, a click every second',
    seconds: 4, rate: 44100, channels: 1,
    code: `${HEAD}
// A linear chirp, a sinusoidal FM, a tone from 2 s, a click every second
const duration = 4;
const rate = 44100;

let phi1 = 0, phi2 = 0;                   // phases, accumulated: the frequencies may vary freely
function signal(t, n) {
  phi1 += TAU * (200 + 1900 * t) / rate;
  phi2 += TAU * (9000 + 700 * sin(TAU * 0.75 * t)) / rate;
  let x = 0.5 * sin(phi1) + 0.35 * sin(phi2);
  if (t >= 2) x += 0.3 * sin(TAU * 3000 * t);
  const k = n - round((floor(t - 0.5) + 0.5) * rate); // samples since the last click
  if (t >= 0.5 && k >= 0 && k < 3) x += [0.9, -0.6, 0.3][k];
  return 0.6 * x * fade(t, duration);
}
`,
  },
  {
    name: 'Gaussian atoms',
    desc: 'Atoms of 4 to 28 ms on a grid: how each method localises them',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// Atoms on a grid of times and frequencies, of three widths: the resolution of each representation
const duration = 3;
const times = [0.35, 0.925, 1.5, 2.075, 2.65];
const freqs = [500, 1500, 4000, 9000];

function signal(t) {
  let x = 0;
  times.forEach((tc, i) => freqs.forEach((fc, j) => {
    const sigma = 0.004 + 0.012 * ((i + j) % 3);
    x += gauss(t, tc, sigma) * cos(TAU * fc * (t - tc));
  }));
  return 0.125 * x;
}
`,
  },
  {
    name: 'Synthetic vowels',
    desc: '/a/ /i/ /u/ on a falling pitch with vibrato: harmonics and formants',
    seconds: 3.45, rate: 44100, channels: 1,
    code: `${HEAD}
const duration = 3.45;
const rate = 44100;

${VOICE}

function signal(t) {
  return 0.098 * voice(t);
}
`,
  },
  {
    name: 'Birdsong',
    desc: 'Fast sweeps between 3.5 and 6 kHz with their octave: fine structure to resolve',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// Sweeps of 90 ms, one every 180 ms: down, then up and down, each with its octave
const duration = 3;
const rate = 44100;

let phi = 0, last = -1;
function signal(t) {
  const k = floor((t - 0.2) / 0.18);           // the sweep
  const u = (t - 0.2 - 0.18 * k) / 0.09;       // where we are in it: 0 to 1
  if (k < 0 || k > 14 || u >= 1) return 0;
  if (k !== last) { last = k; phi = 0; }       // each sweep starts its phase again
  const f = 3500 + 2500 * (k % 2 ? sin(PI * u) : 1 - u);
  phi += TAU * f / rate;
  return 0.57 * sin(PI * u) ** 2 * (sin(phi) + 0.25 * sin(2 * phi));
}
`,
  },
  {
    name: 'Struck chords',
    desc: 'Four chords of stiff strings, each ringing under the next: several notes at once',
    seconds: 6.4, rate: 44100, channels: 1,
    code: `${HEAD}
// Struck strings: each note a sum of partials at k f0 √(1 + B k²), a little sharp of harmonic (a stiff string),
// the high ones dying first. Four chords, each ringing under the next: what "Notes, several at once" reads
const duration = 6.4;
const rate = 44100;
const B = 3e-4;                           // the strings' inharmonicity
const chords = [[48, 55, 64, 67], [45, 52, 60, 64], [41, 53, 57, 60], [43, 50, 59, 62]]; // MIDI: C, Am, F, G

function string(t, note) {                // one string struck at t = 0
  const f0 = midi(note);
  let y = 0;
  for (let k = 1; k <= 16 && k * f0 < 8000; k++) {
    const f = k * f0 * sqrt(1 + B * k * k);
    y += sin(TAU * f * t + k) / k * exp(-t * (1.2 + f / 900));
  }
  return y * (1 - exp(-t / 0.002));
}

function signal(t) {
  let y = 0;
  for (let i = 0; i < chords.length; i++) {
    const u = t - 1.6 * i;                // a chord every 1.6 s, damped after 3 s
    if (u >= 0 && u < 3.1) for (const note of chords[i]) y += string(u, note) * min(1, (3.1 - u) / 0.1);
  }
  return 0.12 * y;
}
`,
  },
  {
    name: 'Noisy vowels',
    desc: 'The vowels in white noise at 10 dB SNR, noise alone first: try Denoise',
    seconds: 4.25, rate: 44100, channels: 1,
    code: `${HEAD}
// The vowels in white noise, 10 dB under them; the first 0.8 s is noise alone, for Denoise to learn from
const duration = 4.25;
const rate = 44100;
const lead = 0.8;                      // seconds of noise alone
const snr = 10;                        // dB
const RMS = 0.119;                   // of the vowels as scaled below, once they have started

${VOICE}

function signal(t) {
  const noise = RMS / db(snr) * randn();
  return (0.055 * voice(t - lead) + noise) * fade(t, duration);
}
`,
  },
  {
    name: 'Mains hum',
    desc: 'The vowels over a 50 Hz hum and five harmonics: try De-hum',
    seconds: 3.45, rate: 44100, channels: 1,
    code: `${HEAD}
// The vowels over a hum: 50 Hz at −24 dB and five harmonics, each 4 dB under the one before
const duration = 3.45;
const rate = 44100;

${VOICE}

function signal(t) {
  let hum = 0;
  for (let k = 0; k < 6; k++) hum += db(-24 - 4 * k) * sin(TAU * 50 * (k + 1) * t + k);
  return (0.069 * voice(t) + hum) * fade(t, duration);
}
`,
  },
  {
    name: 'Crossing chirps (stereo)',
    desc: 'Up on the left, down on the right, at 48 kHz: pick a channel, or Side for their difference',
    seconds: 3, rate: 48000, channels: 2,
    code: `${HEAD}
// Left: 200 Hz to 8 kHz. Right: 8 kHz to 200 Hz. They cross halfway
const duration = 3;
const rate = 48000;

function signal(t) {
  const g = 0.5 * fade(t, duration);
  return [g * chirp(t, 200, 8000, duration), g * chirp(t, 8000, 200, duration)];
}
`,
  },
];

// what Code… starts from; what the page opens on
export const DEFAULT_FORMULA = FORMULAS.find((f) => f.name === 'Linear chirp');
export const FIRST_SOUND = FORMULAS.find((f) => f.name === 'Test signal');

// ---- a formula in a link ----

const b64url = (bytes) => btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join('')).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const unb64url = (s) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));

async function pipe(bytes, stream) {
  return new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(stream)).arrayBuffer());
}

// the page's address with a text in it under a key (#f=… a formula, #p=… a project: projectdoc.js), deflated and
// base64url-encoded, and the text of an address under that key, or null
export async function packLink(key, text) {
  const z = await pipe(new TextEncoder().encode(text), new CompressionStream('deflate-raw'));
  return `${location.origin}${location.pathname}#${key}=${b64url(z)}`;
}
export async function unpackLink(key, hash = location.hash) {
  const m = new RegExp(`[#&]${key}=([A-Za-z0-9_-]+)`).exec(hash);
  if (!m) return null;
  try {
    return new TextDecoder().decode(await pipe(unb64url(m[1]), new DecompressionStream('deflate-raw')));
  } catch {
    return null;
  }
}

// the page's address with this formula in it; the formula of the page's address (#f=…), or null
export const formulaLink = (code) => packLink('f', code);
export const formulaFromLink = (hash = location.hash) => unpackLink('f', hash);
