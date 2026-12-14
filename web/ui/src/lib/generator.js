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
`,
  },
  {
    name: 'Exponential chirp',
    desc: '50 Hz to 16 kHz in 3 s: a straight line on a log axis',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// The frequency doubles at a steady pace: a straight line on a log axis
const duration = 3;

function signal(t) {
  const f0 = 50, f1 = 16000;   // Hz, at the start and the end
  return 0.5 * expchirp(t, f0, f1, duration) * fade(t, duration);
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
    name: 'Two close tones',
    desc: '1000 and 1020 Hz: beating 20 times a second, apart with a long window',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// 1000 and 1020 Hz: they beat 20 times a second; a long window tells them apart
const duration = 3;

function signal(t) {
  return (0.35 * sin(TAU * 1000 * t) + 0.35 * sin(TAU * 1020 * t)) * fade(t, duration, 0.05);
}
`,
  },
  {
    name: 'Impulses',
    desc: 'Clicks every 250 ms, some doubled 3 ms apart: the time resolution',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// One sample each: a click every 250 ms, up then down; every third one doubled, 3 ms apart
const duration = 3;
const rate = 44100;

function signal(t, n) {
  const k = round(t / 0.25);                   // the nearest click
  if (k < 1 || k > 11) return 0;
  const d = n - round(k * 0.25 * rate);        // samples since it
  if (d === 0) return k % 2 ? 0.9 : -0.9;
  if (k % 3 === 0 && d === round(0.003 * rate)) return 0.6;
  return 0;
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
  {
    name: 'Ping-pong (stereo)',
    desc: 'Notes on the left, the right and the centre: what Mix, Left, Right and Side each show',
    seconds: 3, rate: 44100, channels: 2,
    code: `${HEAD}
// A note every 350 ms, 440, 660 then 880 Hz: on the left, on the right, in the centre
const duration = 3;
const notes = [440, 660, 880];         // Hz
const pans = [0, 1, 0.5];              // 0 left, 1 right

function signal(t) {
  const k = floor((t - 0.1) / 0.35), u = t - 0.1 - 0.35 * k;   // the note, and the time in it
  if (k < 0 || k > 7 || u >= 0.3) return [0, 0];
  const note = 0.5 * exp(-u / 0.08) * sin(TAU * notes[k % 3] * u);
  const pan = pans[k % 3] * PI / 2;    // constant power: cos on the left, sin on the right
  return [cos(pan) * note, sin(pan) * note];
}
`,
  },
  {
    name: 'AM and FM (stereo)',
    desc: 'Left: a 1 kHz tone, its amplitude modulated at 4 Hz. Right: its frequency, ±300 Hz at 3 Hz',
    seconds: 4, rate: 44100, channels: 2,
    code: `${HEAD}
// Left: a tone at 1 kHz, its amplitude modulated at 4 Hz. Right: its frequency, ±300 Hz at 3 Hz
const duration = 4;

let phi = 0;
function signal(t) {
  const am = 0.5 * (1 + 0.8 * sin(TAU * 4 * t)) * sin(TAU * 1000 * t);
  phi += TAU * (1000 + 300 * sin(TAU * 3 * t)) / 44100;
  return [0.5 * am, 0.4 * sin(phi)];
}
`,
  },
  {
    name: 'Modulated tone',
    desc: 'One tone whose amplitude (3 Hz) and frequency (1500 ± 400 Hz, 2 Hz) both move: the two laws the Instantaneous view reads',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// One component, a(t)·cos φ(t), to demodulate: View → + → Instantaneous draws the two laws below
const duration = 3;

const amplitude = (t) => 0.5 * (1 + 0.6 * cos(TAU * 3 * t));    // 0.2 to 0.8, 3 times a second
const frequency = (t) => 1500 + 400 * sin(TAU * 2 * t);          // Hz: 1100 to 1900, twice a second

function signal(t) {
  const phase = TAU * 1500 * t - (400 / 2) * cos(TAU * 2 * t);   // its slope / 2π is frequency(t)
  return amplitude(t) * cos(phase) * fade(t, duration, 0.02);
}
`,
  },
  {
    name: 'Tone in noise',
    desc: 'A 440 Hz tone in white noise at a chosen SNR: try −10 dB, hidden by ear, seen by the lines',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// A 440 Hz tone in white noise, at a chosen signal-to-noise ratio (try −10 dB: hidden by ear, seen by MUSIC)
const duration = 3;
const snr = 0;                            // dB

function signal(t) {
  const a = 0.2;                          // the tone's amplitude: its power a² / 2
  const sigma = a / Math.SQRT2 / db(snr); // the noise's standard deviation
  return a * sin(TAU * 440 * t) + sigma * randn();
}
`,
  },
  {
    name: 'Plucked string',
    desc: 'Karplus-Strong: a burst of noise in a delay line, averaged at each turn',
    seconds: 3, rate: 44100, channels: 1,
    code: `${HEAD}
// Karplus-Strong: a burst of noise in a delay line, averaged at each turn. A state kept between calls
const duration = 3;
const rate = 44100;
const notes = [57, 60, 64, 69];          // MIDI: A3, C4, E4, A4, one each 0.6 s

let line = [], k = 0, current = -1;
function signal(t) {
  const i = min(notes.length - 1, floor(t / 0.6));
  if (i !== current) {                   // a new note: fill the line with noise, one period long
    current = i;
    line = Array.from({ length: round(rate / midi(notes[i])) }, () => rand() - 0.5);
    k = 0;
  }
  const j = (k + 1) % line.length;
  const y = line[k];
  line[k] = 0.996 * 0.5 * (line[k] + line[j]);
  k = j;
  return 0.8 * y;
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
];

// what Code… starts from; what the page opens on
export const DEFAULT_FORMULA = FORMULAS.find((f) => f.name === 'Linear chirp');
export const FIRST_SOUND = FORMULAS[0];

// ---- a formula in a link ----

const b64url = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const unb64url = (s) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));

async function pipe(bytes, stream) {
  return new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(stream)).arrayBuffer());
}

// the page's address with this formula in it
export async function formulaLink(code) {
  const z = await pipe(new TextEncoder().encode(code), new CompressionStream('deflate-raw'));
  return `${location.origin}${location.pathname}#f=${b64url(z)}`;
}

// the formula of the page's address (#f=…), or null
export async function formulaFromLink(hash = location.hash) {
  const m = /[#&]f=([A-Za-z0-9_-]+)/.exec(hash);
  if (!m) return null;
  try {
    return new TextDecoder().decode(await pipe(unb64url(m[1]), new DecompressionStream('deflate-raw')));
  } catch {
    return null;
  }
}
