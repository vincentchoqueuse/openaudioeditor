// units.js — what the numbers mean, said the same way everywhere: the reference of the levels (dBFS for a sound,
// dB re its unit for data), amplitudes in the file's unit, the windows' equivalent noise bandwidth (for the
// density).
//
// Levels: every spectrum and time-frequency view is a power normalized so that a sinusoid of amplitude A reads
// 20·log10(A) dB: a full-scale sinusoid 0 dBFS (tfr/src/tile.rs, analysis/src/spectrum.rs). That is not a density:
// noise reads lower the longer the frame. Density (dB/Hz) = power − 10·log10(2 · ENBW), ENBW in Hz.

import { fmtFreq } from './timefmt.js';

// the windows by their code (analysis/src/lib.rs `window`): name and cosine-sum terms
// (periodic, centred) — ENBW of a cosine sum: (a0² + ½ Σ ak²) / a0² bins
const WINDOWS = {
  0: { name: 'Hann', a: [0.5, 0.5] },
  1: { name: 'Hamming', a: [0.54, 0.46] },
  2: { name: 'Blackman-Harris', a: [0.35875, 0.48829, 0.14128, 0.01168] },
  3: { name: 'Rectangular', a: [1] },
  4: { name: 'Gaussian (α 6)', gauss: 6 },
};
export const windowName = (w) => WINDOWS[w]?.name ?? 'Hann';

// the equivalent noise bandwidth in bins (1.5 for Hann)
export function enbwBins(w, n = 4096) {
  const d = WINDOWS[w] ?? WINDOWS[0];
  if (d.a) {
    const [a0, ...ak] = d.a;
    return (a0 * a0 + 0.5 * ak.reduce((s, x) => s + x * x, 0)) / (a0 * a0);
  }
  // the Gaussian, as tfr defines it: exp(−m² / 2σ²), σ = n / 2α, m from −n/2
  const sig = n / (2 * d.gauss);
  let s1 = 0, s2 = 0;
  for (let i = 0; i < n; i++) { const h = Math.exp(-((i - n / 2) ** 2) / (2 * sig * sig)); s1 += h; s2 += h * h; }
  return (n * s2) / (s1 * s1);
}
// what to take from a level in dB (power, sinusoid-normalized) to have a density in dB/Hz
export const densityOffset = (w, n, rate) => 10 * Math.log10((2 * enbwBins(w, n) * rate) / n);

// ---- the file's unit ----

// a quantity with its unit, short: 0.0032 V → "3.2 mV"
export function fmtQty(v, unit) {
  if (!unit) return `${+v.toPrecision(3)}`;
  const a = Math.abs(v);
  const [k, p] = a === 0 || (a >= 1 && a < 1000) ? [1, ''] : a >= 1e6 ? [1e6, 'M'] : a >= 1000 ? [1000, 'k'] : a >= 1 / 1000 ? [1 / 1000, 'm'] : a >= 1e-6 ? [1e-6, 'µ'] : [1e-9, 'n'];
  return `${+(v / k).toPrecision(3)} ${p}${unit}`;
}
// the reference of the file's levels: "dBFS" for a sound (1 is full scale), "dB re 3.2 mV" for data scaled by its peak
export function dbRef(f) {
  if (!f?.unit) return 'dBFS';
  return `dB re ${fmtQty(f.scale ?? 1, f.unit)}`;
}
// the reference in words, for a tooltip
export function dbRefLong(f) {
  if (!f?.unit) return 'dB relative to full scale: a sinusoid of amplitude 1 (full scale) reads 0 dB, of amplitude A reads 20·log10(A)';
  return `dB relative to ${fmtQty(f.scale ?? 1, f.unit)}: a sinusoid of that amplitude reads 0 dB`;
}
// an amplitude of the waveform (1 = full scale, or the file's scale) in its unit: "0.5", "1.6 mV"
export const ampLabel = (v, f) => (f?.unit ? fmtQty(v * (f.scale ?? 1), f.unit) : `${+v.toFixed(3)}`);

// a resolution in words: "2048 samples · 46.4 ms · Δf 21.5 Hz"
export const resolution = (n, rate) => `${n} samples · ${fmtDur(n / rate)} · bins ${fmtFreq(rate / n, 3)}`;
export const fmtDur = (s) => (s >= 1 ? `${+s.toFixed(3)} s` : s >= 1e-3 ? `${+(s * 1000).toFixed(s < 0.01 ? 2 : 1)} ms` : `${+(s * 1e6).toFixed(1)} µs`);
