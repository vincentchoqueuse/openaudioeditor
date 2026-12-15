// freqscale.js — the spectrogram's frequency axis on the page, the same as analysis.wasm's (scale.rs, stft.rs):
// t in [0, 1] from bottom to top → Hz, for the hover readout and the axis labels.
const mel = (f) => 2595 * Math.log10(1 + f / 700);
const imel = (m) => 700 * (10 ** (m / 2595) - 1);

export const SCALES = [{ id: 0, label: 'Linear' }, { id: 1, label: 'Log' }, { id: 2, label: 'Mel' }];

// the axis's range: the whole (from 0, or 20 Hz on a log scale, to Nyquist; a view that shows a range of its own,
// o.range: [lo, hi] Hz — a piano roll's keys — that one), or the band zoomed into (band: [lo, hi] Hz, the file's,
// shared by its time-frequency views; null: the whole)
export function bounds(o, rate, band = null) {
  const fmax = o.range ? Math.min(rate / 2, o.range[1]) : rate / 2;
  const fmin = Math.min(o.range ? o.range[0] : o.scale === 1 ? Math.max(20, rate / o.win) : 0, fmax * 0.5);
  if (!band) return { fmin, fmax };
  const lo = Math.max(fmin, Math.min(band[0], fmax)), hi = Math.min(fmax, Math.max(band[1], fmin));
  return hi > lo ? { fmin: lo, fmax: hi } : { fmin, fmax };
}

// the band after a zoom by `factor` (< 1: in) around the frequency `at`, in the scale's own coordinates (a log
// axis zooms in octaves); null when it covers the whole axis again
export function zoomBand(o, rate, band, factor, at) {
  const whole = bounds(o, rate), cur = bounds(o, rate, band);
  const t = (f) => tAt(f, o.scale, whole.fmin, whole.fmax);
  const t0 = t(cur.fmin), t1 = t(cur.fmax), tc = Math.min(t1, Math.max(t0, t(at)));
  const span = Math.min(1, Math.max(0.004, (t1 - t0) * factor));
  if (span >= 1) return null;
  let a = tc - (tc - t0) * (span / (t1 - t0));
  a = Math.min(1 - span, Math.max(0, a));
  return [freqAt(a, o.scale, whole.fmin, whole.fmax), freqAt(a + span, o.scale, whole.fmin, whole.fmax)];
}

// the stretch [lo, hi] shown of an axis from fmin to fmax after a zoom by `factor` (< 1: in) around the place tx
// (0 to 1) of what is shown, or, with no factor, moved along by `dt` of what is shown; in the scale's own
// coordinates, never narrower than `least` of the axis nor past its ends; null when it is the whole axis again
export function zoomAxis(scale, fmin, fmax, cur, { factor = null, tx = 0.5, dt = 0, least = 0.004 } = {}) {
  let a = tAt(cur[0], scale, fmin, fmax), b = tAt(cur[1], scale, fmin, fmax);
  if (factor != null) {
    const c = a + tx * (b - a), span = Math.min(1, Math.max(Math.min(least, b - a), (b - a) * factor));
    a = c - tx * span; b = a + span;
  } else { const d = dt * (b - a); a += d; b += d; }
  if (a < 0) { b -= a; a = 0; }
  if (b > 1) { a = Math.max(0, a - (b - 1)); b = 1; }
  return b - a >= 1 - 1e-9 ? null : [freqAt(a, scale, fmin, fmax), freqAt(b, scale, fmin, fmax)];
}

export function freqAt(t, scale, fmin, fmax) {
  if (scale === 0) return fmin + t * (fmax - fmin);
  if (scale === 2) return imel(mel(fmin) + t * (mel(fmax) - mel(fmin)));
  return fmin * (fmax / fmin) ** t;
}

export function tAt(f, scale, fmin, fmax) {
  if (scale === 0) return (f - fmin) / (fmax - fmin);
  if (scale === 2) return (mel(f) - mel(fmin)) / (mel(fmax) - mel(fmin));
  return Math.log(f / fmin) / Math.log(fmax / fmin);
}

export function fmtFreqTick(f) {
  return f >= 1000 ? `${+(f / 1000).toFixed(f >= 10000 ? 0 : f % 100 ? 2 : 1)}k` : `${+f.toFixed(f < 10 ? 1 : 0)}`;
}

// the labelled frequencies of an axis from fmin to fmax: 1, 2, 5 × 10ᵏ on a log or mel axis (every unit when the band is
// narrow), a round step otherwise; about `want` of them
export function freqTicks(scale, fmin, fmax, want = 7) {
  const out = [];
  if (scale !== 0) { // log, and mel (close to log above 700 Hz)
    for (const steps of [[1, 2, 5], [1, 2, 3, 4, 5, 6, 7, 8, 9]]) {
      out.length = 0;
      for (let p = 10 ** Math.floor(Math.log10(Math.max(1, fmin))); p <= fmax; p *= 10) {
        for (const k of steps) if (k * p >= fmin && k * p <= fmax) out.push(k * p);
      }
      if (out.length >= 3) return out;
    }
  }
  const raw = (fmax - fmin) / want, p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((k) => k * p).find((x) => x >= raw);
  for (let f = Math.ceil(fmin / step) * step; f <= fmax; f += step) out.push(+f.toPrecision(12));
  return out;
}
