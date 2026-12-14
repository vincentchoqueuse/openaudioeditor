// methods.js — the time-frequency representations the viewer offers, by family, with their codes (analysis::method
// in the Rust crate), and what each control means. Shared by the analysis panel and the Edit view's summary line.

export const EMD_FAMILY = 'Empirical modes (Huang)';
export const PITCH_FAMILY = 'Pitch and notes';

export const FAMILIES = [
  ['Fourier (STFT)', [
    { id: 0, label: 'Spectrogram', help: '|STFT|²: the reference, every other view is compared to it' },
    { id: 1, label: 'Reassigned spectrogram', help: 'Each value moved to its local centre of gravity (Kodera et al. 1976; Auger & Flandrin 1995)' },
    { id: 3, label: 'Synchrosqueezed STFT', help: 'Values moved in frequency only, added as complex numbers: invertible (Daubechies, Lu & Wu 2011)' },
  ]],
  ['Wavelets (CWT)', [
    { id: 4, label: 'Scalogram', help: '|CWT|²: fine in time at high frequencies, fine in frequency at low ones' },
    { id: 5, label: 'Synchrosqueezed CWT', help: 'The scalogram moved to each coefficient\'s instantaneous frequency (Daubechies, Lu & Wu 2011)' },
  ]],
  ['Cohen class (Wigner-Ville)', [
    { id: 6, label: 'Pseudo Wigner-Ville', help: 'Quadratic: perfectly concentrated on linear chirps, with interference terms between components' },
    { id: 7, label: 'Smoothed pseudo Wigner-Ville', help: 'Time smoothing on top of the lag window: interference attenuated, resolution traded' },
    { id: 13, label: 'Choi-Williams', help: 'A kernel e^{−(θν)²/σ}: the interference between components at different times and frequencies attenuated, less than a fixed smoothing costs (Choi & Williams 1989). σ large: towards Wigner-Ville' },
    { id: 14, label: 'Born-Jordan', help: 'A kernel uniform over the cone |u| ≤ |τ|: interference attenuated, the marginals kept (Cohen 1966; Jeong & Williams 1992)' },
  ]],
  [EMD_FAMILY, [
    { id: 8, label: 'Hilbert-Huang spectrum', help: 'Each empirical mode\'s instantaneous frequency and energy, from its analytic signal (Huang et al. 1998): no window, so no time-frequency trade-off; sharp on clean components, scattered on noise' },
  ]],
  [PITCH_FAMILY, [
    { id: 12, label: 'Pitch and notes (pYIN)', help: 'The fundamental frequency of a monophonic sound (a voice, an instrument) by probabilistic YIN (Mauch & Dixon 2014): YIN\'s difference function gives every candidate period a probability, a hidden Markov model keeps the likeliest path, voiced or not. Drawn over the spectrogram, cut into notes (one semitone held at least 60 ms). Same result as librosa.pyin' },
    { id: 15, label: 'Notes, several at once', help: 'The notes of an instrument that plays several at once (a piano, a guitar, a harp): the spectrogram is fitted by a sum of notes, each a comb of partials under its own envelope, a stiff string\'s partials a little sharp of harmonic (after Vincent, Bertin & Badeau 2010), few notes preferred. Drawn over the spectrogram. What it may miss: a soft note an octave or a twelfth over a loud one struck with it' },
  ]],
];

export const METHODS = Object.fromEntries(FAMILIES.flatMap(([, ms]) => ms.map((m) => [m.id, m])));

export const isCwt = (m) => m === 4 || m === 5;
export const isWv = (m) => m === 6 || m === 7 || m === 13 || m === 14; // the Cohen class: a lag window
// a Cohen-class kernel that spreads with the lag: a few hundred samples of lag window are enough (its cost ∝ L²)
export const isSpreadKernel = (m) => m === 13 || m === 14;
export const isHht = (m) => m === 8;
export const isPitch = (m) => m === 12;
export const isChords = (m) => m === 15; // several notes at once
// the notes drawn as a piano roll (a row per key) instead of over a spectrogram: several notes at once unless told
// otherwise, one voice when asked
export const isRoll = (o) => (o?.method === 15 ? o.roll !== false : o?.method === 12 && o.roll === true);
// the keys a roll shows, from what was found ({ notes, f0?, tuning }): its notes (and the F0 path) with two keys
// around, two octaves at least, as [lo, hi] MIDI on the grid; the middle of the keyboard when nothing was found
export function rollKeys(p) {
  const a4 = 440 * 2 ** ((p?.tuning ?? 0) / 1200);
  let lo = 127, hi = 0;
  for (const n of p?.notes ?? []) { lo = Math.min(lo, n.midi); hi = Math.max(hi, n.midi); }
  for (const hz of p?.f0 ?? []) if (hz > 0) { const m = 69 + 12 * Math.log2(hz / a4); lo = Math.min(lo, Math.floor(m)); hi = Math.max(hi, Math.ceil(m)); }
  if (lo > hi) { lo = 48; hi = 72; }
  lo -= 2; hi += 2;
  while (hi - lo < 24) { lo--; hi++; }
  return [Math.max(0, lo), Math.min(127, hi)];
}
// those keys as a range of frequencies (half a key more at each end), on the grid `cents` from 440 Hz
export const rollRange = ([lo, hi], cents = 0) => [lo - 0.5, hi + 0.5].map((m) => 440 * 2 ** ((m - 69) / 12 + cents / 1200));
export const isBlackKey = (m) => [1, 3, 6, 8, 10].includes(((m % 12) + 12) % 12);
// how far under the loudest note around it a note may start (dB)
export const NOTE_FLOORS = [-10, -15, -20, -25, -30];
// the A4 the notes are named from (Hz); 0: found in the sound, within a quarter tone of 440
export const A4S = [0, 392, 415, 430, 432, 435, 438, 440, 441, 442, 443, 444, 446, 466];
// the A4 of a grid `cents` from 440 Hz, as it reads: "440.6 Hz"
export const a4Of = (cents) => `${(440 * 2 ** ((cents ?? 0) / 1200)).toFixed(1)} Hz`;

// pYIN's range, as notes (Hz), and its frame (it must hold the lowest note's period)
const NOTE = (name, midi) => ({ name, hz: 440 * 2 ** ((midi - 69) / 12) });
export const PITCH_LOW = [NOTE('C1', 24), NOTE('E1', 28), NOTE('C2', 36), NOTE('E2', 40), NOTE('C3', 48), NOTE('C4', 60)];
export const PITCH_HIGH = [NOTE('C5', 72), NOTE('C6', 84), NOTE('C7', 96), NOTE('C8', 108)];
export const PITCH_FRAMES = [1024, 2048, 4096, 8192];
export const PITCH_DEFAULT = { min: PITCH_LOW[2].hz, max: PITCH_HIGH[2].hz }; // C2–C7, librosa's advice
// the option of `list` nearest hz (a remembered value may be rounded)
export const nearestNote = (list, hz) => list.reduce((b, n) => (Math.abs(n.hz - hz) < Math.abs(b.hz - hz) ? n : b));

// the subspace lines of the spectrum (MUSIC, root-MUSIC, ESPRIT): the covariance size m (its snapshots are m samples
// long) and how many sinusoids
export const COV_SIZES = [8, 12, 16, 24, 32, 48, 64, 96, 128];
export const ORDERS = [
  { id: 'mdl', label: 'MDL', title: 'Minimum description length (Wax & Kailath 1985): the number of sinusoids from the eigenvalues; consistent, the usual choice' },
  { id: 'aic', label: 'AIC', title: 'Akaike\'s criterion on the eigenvalues: tends to find more sinusoids, keeps weak ones (and some noise)' },
  { id: 'set', label: 'Set', title: 'The number of sinusoids you give' },
];
// reassignment needs a window that vanishes at its ends: Hamming (0.08 there) is biased by about 0.4 bin
export const reassigns = (m) => m === 1 || m === 3;

export const WINDOW_NAMES = { 0: 'Hann', 1: 'Hamming', 2: 'Blackman-Harris', 4: 'Gaussian' };

// the window shapes a method may use; the CWT has none (its frame is rectangular, the wavelet does the windowing)
export function windowsFor(m) {
  if (isCwt(m)) return [];
  return [
    { id: 0, label: 'Hann' },
    ...(reassigns(m) ? [] : [{ id: 1, label: 'Hamm.', title: 'Hamming' }]),
    { id: 2, label: 'BH', title: 'Blackman-Harris (4 terms)' },
    { id: 4, label: 'Gauss', title: 'Gaussian, α = 6' },
  ];
}

export const LENGTHS = [256, 512, 1024, 2048, 4096, 8192, 16384];
export const SMOOTHINGS = [16, 32, 64, 128, 256, 512, 1024, 2048, 4096];
export const BUDGETS = [{ id: 120, label: 'fast' }, { id: 350, label: 'balanced' }, { id: 1500, label: 'precise' }];
// a decomposition is computed once for the visible range, then drawn again from memory: it may take longer
export const EMD_BUDGETS = [{ id: 600, label: 'fast' }, { id: 2500, label: 'balanced' }, { id: 10000, label: 'patient' }];

// the empirical mode decomposition's choices (analysis/src/modes.rs codes)
export const EMD_KINDS = [
  { id: 0, label: 'EMD', title: 'Huang et al. 1998: the sifting alone', help: 'The sifting alone (Huang et al. 1998): fast; a mode may mix two scales where they alternate (mode mixing).' },
  { id: 1, label: 'EEMD', title: 'Ensemble EMD, Wu & Huang 2009', help: 'The mean of the modes of noisy copies (Wu & Huang 2009): less mode mixing, a little noise left in the modes.' },
  { id: 2, label: 'CEEMDAN', title: 'Complete ensemble EMD with adaptive noise, improved (Colominas et al. 2014)', help: 'Noise added mode by mode (Colominas, Schlotthauer & Torres 2014): clean modes that add up exactly, no noise left; the slowest.' },
];
export const SIFTINGS = [
  { id: 0, label: 'Criterion', title: 'Rilling, Flandrin & Gonçalves 2003', help: 'Sift until the envelopes\' mean is small against their amplitude (Rilling et al. 2003: 0.05 on 95 % of the samples, 0.5 everywhere). The reference; its cost varies, high on noise.' },
  { id: 1, label: 'Fixed', title: 'A fixed number of siftings', help: 'The same number of siftings for each mode (10 is Wang et al.\'s advice): predictable, comparable from one sound to another.' },
  { id: 2, label: 'S-number', title: 'Huang et al. 2003', help: 'Stop once the numbers of extrema and zero crossings differ by one at most, S siftings in a row (Huang et al. 2003; S from 4 to 8).' },
];
export const SIFT_COUNTS = { 1: [4, 6, 8, 10, 12, 16, 20, 30, 50], 2: [2, 3, 4, 5, 6, 8, 10] };
export const TRIALS = [5, 10, 20, 50, 100];
export const MAX_MODES = [0, 4, 6, 8, 10, 12, 16];

// the scalogram's wavelets (tfr cwt::Wavelet: each peaks at 1 at the row's frequency, so a sinusoid reads its
// amplitude whatever the wavelet), their one setting and its default — the engine's (a setting of 0 asks it for its
// own: web/test_units.mjs checks they agree). Morlet's ω0 is the view's `omega0`; the others' in `wparams[id]`.
export const WAVELETS = [
  { id: 0, label: 'Morlet', key: 'ω0', min: 3, max: 20, step: 0.5, def: 6, help: 'A Gaussian in frequency: the classic. ω0 larger = finer in frequency, coarser in time' },
  { id: 1, label: 'Morse', key: 'P²', min: 9, max: 120, step: 1, def: 60, help: 'Generalized Morse, γ = 3 (MATLAB\'s cwt default). P² (time-bandwidth) larger = finer in frequency, coarser in time' },
  { id: 2, label: 'Bump', key: 'σ', min: 0.1, max: 1.2, step: 0.05, def: 0.6, help: 'Compact in frequency (MATLAB\'s, μ = 5): sharp in frequency, very long in time (it needs long frames to reach the low frequencies). σ smaller = finer in frequency' },
  { id: 3, label: 'Paul', key: 'order', min: 1, max: 20, step: 1, def: 4, help: 'Short in time, broad in frequency: for transients. Order larger = finer in frequency' },
  { id: 4, label: 'Mexican hat', help: 'The analytic Mexican hat (the second derivative of a Gaussian): the shortest in time, the broadest in frequency' },
];
// a view's wavelet and its setting
export const waveletOf = (r) => WAVELETS[r.wavelet ?? 0] ?? WAVELETS[0];
export const waveletValue = (r) => ((r.wavelet ?? 0) === 0 ? r.omega0 ?? 6 : r.wparams?.[r.wavelet] ?? waveletOf(r).def);
export const waveletName = (r) => { const w = waveletOf(r); return w.key ? `${w.label} ${w.key} ${+waveletValue(r)}` : w.label; };

export const ms = (n, rate) => `${(n / rate * 1000).toFixed(n / rate < 0.01 ? 1 : 0)} ms`;
export const secs = (t) => (t >= 1000 ? `${(t / 1000).toFixed(1)} s` : `${Math.round(t)} ms`);
