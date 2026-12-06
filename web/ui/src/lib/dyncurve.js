// dyncurve.js — the static curve of the level effects, drawn at the top of their cards (DynamicsView): the output
// level for a steady input level, as the engine computes it (dynamics.rs: the compressor's soft knee and makeup,
// the limiter's ceiling). Checked against the engine by web/test_dyn_curve.mjs.

export const HAS_DYNAMICS = new Set(['compressor', 'limiter']);

// the compressor's gain reduction (≤ 0 dB) at an input level in dBFS (Compressor::reduction)
export function reductionDb(v, level) {
  const over = level - v.threshold, slope = 1 / Math.max(1, v.ratio) - 1, half = v.knee / 2;
  if (v.knee > 0 && Math.abs(over) <= half) return (slope * (over + half) ** 2) / (2 * v.knee);
  return over > 0 ? slope * over : 0;
}

// the output level (dBFS) of a steady input level (dBFS)
export const outDb = (id, v, level) => (id === 'limiter' ? Math.min(level, v.ceiling) : level + reductionDb(v, level) + v.makeup);

// the ratio that brings a full-scale input (0 dBFS) to `out` dBFS, the knee left aside (the curve's right end
// dragged): Infinity at or under the threshold's own output, null when the threshold is at 0 dBFS (nothing above it)
export function ratioFor(v, out) {
  if (!(v.threshold < 0)) return null;
  const d = out - v.makeup - v.threshold;
  return d <= 0 ? Infinity : -v.threshold / d;
}
