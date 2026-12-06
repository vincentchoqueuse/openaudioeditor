// draw.js — what the small canvases of the page share (the overview, the source strip, the spectrum): a canvas sized
// to its box in device pixels with the page's colours, and a sound's envelope.
import { theme } from './theme.svelte.js';
export const DPR = typeof devicePixelRatio === 'number' ? devicePixelRatio : 1;
// the margin on the right of every time view (the waveform's amplitude scale, a time-frequency view's colour bar),
// so that they and the crop strip above them stay aligned: their plots are this much narrower (CSS px)
export const GUTTER = 48;

// the canvas resized to w × h CSS px (only when it changed: a resize clears it); its context, its size in device
// px, and col(name): a CSS variable of the page (the theme's colours; a drawing made through it is made again when the
// theme changes)
export function prepare(canvas, w, h) {
  void theme.rev;
  const W = Math.round(w * DPR), H = Math.round(h * DPR);
  if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
  const g = canvas.getContext('2d'), css = getComputedStyle(document.documentElement);
  g.clearRect(0, 0, W, H);
  return { g, W, H, col: (name) => css.getPropertyValue(name).trim() };
}

// the envelope of peaks as the engine gives them (per channel, per bin: min then max) over `bins` columns: the
// loudest channel at each bin, mirrored around the middle of W × H; fill(i) is the colour of bin i
export function envelope(g, peaks, bins, nch, W, H, fill) {
  const mid = H / 2, amp = H * 0.45, bw = W / bins;
  for (let i = 0; i < bins; i++) {
    let hi = 0;
    for (let ch = 0; ch < nch; ch++) hi = Math.max(hi, Math.abs(peaks[(ch * bins + i) * 2]), Math.abs(peaks[(ch * bins + i) * 2 + 1]));
    const y = Math.min(1, hi) * amp;
    g.fillStyle = fill(i);
    g.fillRect(i * bw, mid - y, Math.max(1, bw), Math.max(1, 2 * y));
  }
}

// ---- markers on a plot (Waveform, Spectrum): positions in device pixels, g's font set by the caller ----

// a line across the plot: vertical at x = `at` (from y = `from` over `len`), or horizontal at y = `at`
export function markLine(g, color, vertical, at, from, len, dpr) {
  const p = Math.round(at), t = Math.max(1, 1.5 * dpr);
  g.fillStyle = color;
  g.globalAlpha = 0.9;
  vertical ? g.fillRect(p, from, t, len) : g.fillRect(from, p, len, t);
  g.globalAlpha = 1;
}

// a span between a and b, tinted, with its two edges
export function markSpan(g, color, vertical, a, b, from, len, dpr, tint = 0.16) {
  g.fillStyle = color;
  g.globalAlpha = tint;
  vertical ? g.fillRect(a, from, b - a, len) : g.fillRect(from, a, len, b - a);
  g.globalAlpha = 0.9;
  for (const p of [Math.round(a), Math.round(b)]) vertical ? g.fillRect(p, from, dpr, len) : g.fillRect(from, p, len, dpr);
  g.globalAlpha = 1;
}

// a name in a tag of its colour, its top-left corner at (x, y), outlined when `focus` (the marker picked); returns
// the tag's width
export function markTag(g, name, color, x, y, dpr, focus = false) {
  const w = g.measureText(name).width + 8 * dpr;
  g.fillStyle = color;
  g.fillRect(x, y, w, 14 * dpr);
  if (focus) {
    g.strokeStyle = getComputedStyle(document.documentElement).getPropertyValue('--text').trim() || '#000';
    g.lineWidth = 2 * dpr;
    g.strokeRect(x - dpr, y - dpr, w + 2 * dpr, 16 * dpr);
  }
  g.fillStyle = '#fff';
  const base = g.textBaseline;
  g.textBaseline = 'top';
  g.fillText(name, x + 4 * dpr, y + 2 * dpr);
  g.textBaseline = base;
  return w;
}

// the size of a marker's name tag (markTag) in CSS px: it is a handle on the views too (markertools.js)
let measure = null;
export function tagSize(name) {
  measure ??= document.createElement('canvas').getContext('2d');
  measure.font = `600 10px ${getComputedStyle(document.documentElement).getPropertyValue('--mono')}`;
  return { w: measure.measureText(name).width + 8, h: 14 };
}
