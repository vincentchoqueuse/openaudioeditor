// eqcurve.js — the frequency response of the filtering effects, computed as the engine filters (engine/src/dsp/
// biquad.rs: Robert Bristow-Johnson's cookbook sections in f64, the same formulas): the equalizer (a low shelf, a
// peak, a high shelf), the low cut and the high cut (Butterworth, 2 or 4 poles); the band pass and the band stop
// (Butterworth by the bilinear transform, effects.rs band_sos: their magnitude in closed form). Pure: shared by the response view
// of the Processing stack (FilterView.svelte) and web/test_eq_curve.mjs, which checks it against the real engine.

// one section's coefficients [b0, b1, b2, a1, a2] (a0 = 1); kind: 'lp' | 'hp' | 'peak' | 'lowshelf' | 'highshelf',
// db the gain of a peak or a shelf, q its quality (a shelf's slope: 1 the steepest without a bump)
export function design(kind, freq, q, rate, db = 0) {
  const w = (2 * Math.PI * Math.min(Math.max(freq, 1), 0.49 * rate)) / rate;
  const sn = Math.sin(w), cs = Math.cos(w), aq = sn / (2 * Math.max(q, 1e-3));
  let c;
  if (kind === 'lp') c = [(1 - cs) / 2, 1 - cs, (1 - cs) / 2, 1 + aq, -2 * cs, 1 - aq];
  else if (kind === 'hp') c = [(1 + cs) / 2, -(1 + cs), (1 + cs) / 2, 1 + aq, -2 * cs, 1 - aq];
  else if (kind === 'peak') {
    const a = 10 ** (db / 40);
    c = [1 + aq * a, -2 * cs, 1 - aq * a, 1 + aq / a, -2 * cs, 1 - aq / a];
  } else {
    const a = 10 ** (db / 40), s = kind === 'lowshelf' ? 1 : -1;
    const alpha = (sn / 2) * Math.sqrt(Math.max(0, (a + 1 / a) * (1 / Math.max(q, 1e-3) - 1) + 2)), k = 2 * Math.sqrt(a) * alpha;
    c = [a * (a + 1 - s * (a - 1) * cs + k), s * 2 * a * (a - 1 - s * (a + 1) * cs), a * (a + 1 - s * (a - 1) * cs - k),
      a + 1 + s * (a - 1) * cs + k, -s * 2 * (a - 1 + s * (a + 1) * cs), a + 1 + s * (a - 1) * cs - k];
  }
  const [b0, b1, b2, a0, a1, a2] = c;
  return [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
}

// |H| in dB of one section at f Hz
export function sectionDb([b0, b1, b2, a1, a2], f, rate) {
  const w = (2 * Math.PI * f) / rate, c1 = Math.cos(w), c2 = Math.cos(2 * w), s1 = -Math.sin(w), s2 = -Math.sin(2 * w);
  const nr = b0 + b1 * c1 + b2 * c2, ni = b1 * s1 + b2 * s2, dr = 1 + a1 * c1 + a2 * c2, di = a1 * s1 + a2 * s2;
  return 10 * Math.log10((nr * nr + ni * ni) / (dr * dr + di * di));
}

const BUTTERWORTH = { 2: [Math.SQRT1_2], 4: [0.541196100146197, 1.3065629648763765] };

// the bands of an effect, from its settings (by the catalog's ids): what the view draws and lets you drag.
// Each band: { kind, freq, gain, q, sections }; a band of the equalizer at 0 dB is left out by the engine (no sections).
export function bands(id, p, rate) {
  if (id === 'eq') {
    return [
      { kind: 'lowshelf', freq: p.low_freq, gain: p.low_gain, q: 1 },
      { kind: 'peak', freq: p.mid_freq, gain: p.mid_gain, q: p.mid_q },
      { kind: 'highshelf', freq: p.high_freq, gain: p.high_gain, q: 1 },
    ].map((b) => ({ ...b, sections: b.gain === 0 ? [] : [design(b.kind, b.freq, b.q, rate, b.gain)] }));
  }
  if (id === 'highpass' || id === 'lowpass') {
    const kind = id === 'highpass' ? 'hp' : 'lp', order = p.slope >= 0.5 ? 4 : 2; // the slope: 0 is 12 dB/oct, 1 is 24
    return [{ kind, freq: p.freq, gain: 0, q: Math.SQRT1_2, sections: BUTTERWORTH[order].map((q) => design(kind, p.freq, q, rate)) }];
  }
  if (id === 'bandpass' || id === 'bandstop') {
    const n = p.slope >= 0.5 ? 4 : 2, [lo, hi] = bandEdges(p.freq, p.width, rate);
    return [{ kind: id, freq: p.freq, gain: 0, q: 0, lo, hi, db: (f) => bandFilterDb(id === 'bandstop', lo, hi, n, f, rate) }];
  }
  return [];
}

// the edges in Hz of a band `width` octaves wide around `centre` (effects.rs band_edges): between 1 Hz and 0.49 × rate
export function bandEdges(centre, width, rate) {
  const h = 2 ** (Math.max(width, 0.01) / 2), hi = Math.min(centre * h, 0.49 * rate);
  return [Math.min(Math.max(centre / h, 1), hi * 0.999), hi];
}

// |H| in dB at f of a Butterworth band-pass (stop: band-stop) between lo and hi, n poles per edge, as scipy's
// iirfilter designs it (prewarped edges, bilinear transform): the low-pass prototype 1 / (1 + x^2n) at
// x = (t² − t₁t₂) / (t (t₂ − t₁)), t = tan(π f / rate) (the band-stop: 1 / x)
export function bandFilterDb(stop, lo, hi, n, f, rate) {
  const t = Math.tan((Math.PI * Math.min(f, 0.4999 * rate)) / rate), t1 = Math.tan((Math.PI * lo) / rate), t2 = Math.tan((Math.PI * hi) / rate);
  let x = Math.abs((t * t - t1 * t2) / (t * (t2 - t1)));
  if (stop) x = 1 / x;
  return -10 * Math.log10(1 + x ** (2 * n));
}

// the gain in dB at f of a band, or of them all (in series: the sum)
export const bandDb = (b, f, rate) => (b.db ? b.db(f) : b.sections.reduce((sum, c) => sum + sectionDb(c, f, rate), 0));
export const totalDb = (bs, f, rate) => bs.reduce((sum, b) => sum + bandDb(b, f, rate), 0);

// the effects that have a response to draw
export const HAS_CURVE = new Set(['eq', 'highpass', 'lowpass', 'bandpass', 'bandstop']);
