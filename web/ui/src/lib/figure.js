// figure.js — a view saved as an image (PNG), as a figure for a report or a course: a title (the sound) and a line of
// what is drawn (the method and its settings, the levels' unit, the stretch), the view as it is on the screen (twice
// its pixels on a regular screen, as many as a sharp one has), a time axis under a time-frequency view (it has none
// of its own: it shares the waveform's), the colour bar with its levels and unit, and the date and the tool in a
// corner. The colours are the theme's.
import { ANCHOR_LIST, shownMap } from './colormap.js';

// a round step for about `want` labels over `span`
function niceStep(span, want = 8) {
  const raw = span / want, p = 10 ** Math.floor(Math.log10(raw));
  return [1, 2, 5, 10].map((k) => k * p).find((x) => x >= raw);
}
const fmtSec = (t, step) => `${t.toFixed(Math.max(0, -Math.floor(Math.log10(step) + 1e-9)))}`;

/**
 * @param {HTMLCanvasElement} src the view's canvas
 * @param {{ title: string, subtitle?: string, plot?: number, time?: { start: number, span: number, rate: number }, cbar?: { map: string, floor: number, top: number, unit: string }, name: string }} o
 * @returns {Promise<Blob>}
 */
export async function figure(src, o) {
  const css = getComputedStyle(document.documentElement);
  const col = (v, d) => css.getPropertyValue(v).trim() || d;
  const mono = col('--mono', 'monospace'), sans = col('--sans', 'sans-serif');
  // the canvas is in device pixels: draw on twice the page's pixels at least
  const k = Math.max(2, src.width / Math.max(1, src.clientWidth || src.width));
  const up = k / (src.width / Math.max(1, src.clientWidth || src.width)); // how much the view itself is enlarged
  // the source's plot ends at o.plot (device px; the rest a margin with its scale): kept with the margin, but the
  // colour bar drawn here instead of the source's own
  const plot = Math.min(src.width, o.plot ?? src.width), sw = o.cbar ? plot : src.width;
  const vw = sw * up, vh = src.height * up, pw = plot * up;
  const L = 16 * k, T = (o.subtitle ? 50 : 34) * k, R = (o.cbar ? 84 : 16) * k, B = (o.time ? 40 : 14) * k + 18 * k;
  const c = document.createElement('canvas');
  c.width = Math.round(L + vw + R);
  c.height = Math.round(T + vh + B);
  const g = c.getContext('2d');
  g.fillStyle = col('--surface', '#fff');
  g.fillRect(0, 0, c.width, c.height);
  // title and what is drawn
  g.fillStyle = col('--text', '#111');
  g.font = `600 ${15 * k}px ${sans}`;
  g.fillText(o.title, L, 22 * k);
  if (o.subtitle) {
    g.fillStyle = col('--muted', '#666');
    g.font = `${11 * k}px ${mono}`;
    g.fillText(o.subtitle, L, 40 * k);
  }
  // the view
  g.imageSmoothingEnabled = true;
  g.imageSmoothingQuality = 'high';
  g.drawImage(src, 0, 0, sw, src.height, L, T, vw, vh);
  g.strokeStyle = col('--line', '#ddd');
  g.lineWidth = k;
  g.strokeRect(L - k / 2, T - k / 2, vw + k, vh + k);
  // the time axis under the view, in seconds
  if (o.time) {
    const { start, span, rate } = o.time, t0 = start / rate, t1 = (start + span) / rate, step = niceStep(t1 - t0);
    g.fillStyle = col('--muted', '#666');
    g.font = `${10.5 * k}px ${mono}`;
    g.textAlign = 'center';
    for (let t = Math.ceil(t0 / step) * step; t <= t1 + 1e-12; t += step) {
      const x = L + ((t - t0) / (t1 - t0)) * pw;
      g.fillRect(x, T + vh, k, 5 * k);
      g.fillText(fmtSec(t, step), x, T + vh + 18 * k);
    }
    g.fillText('Time (s)', L + pw / 2, T + vh + 34 * k);
    g.textAlign = 'start';
  }
  // the colour bar: the levels from the floor to the top, with their unit
  if (o.cbar) {
    const { map, floor, top, unit } = o.cbar, x = L + vw + 18 * k, w = 12 * k, y0 = T + 14 * k, h = vh - 14 * k;
    const grad = g.createLinearGradient(0, y0 + h, 0, y0);
    const stops = ANCHOR_LIST(shownMap(map));
    stops.forEach((s, i) => grad.addColorStop(i / (stops.length - 1), s));
    g.fillStyle = grad;
    g.fillRect(x, y0, w, h);
    g.strokeStyle = col('--line', '#ddd');
    g.strokeRect(x, y0, w, h);
    g.fillStyle = col('--text', '#111');
    g.font = `${10 * k}px ${mono}`;
    g.fillText(unit, x - 4 * k, T + 6 * k);
    const step = [5, 10, 20, 30].find((d) => (top - floor) / d <= 8) ?? 40, marks = [floor, top];
    for (let v = Math.ceil(floor / step) * step; v < top; v += step) if (v - floor >= step / 2 && top - v >= step / 2) marks.push(v);
    for (const v of marks) {
      const y = y0 + h - ((v - floor) / (top - floor)) * h;
      g.fillRect(x + w, y, 4 * k, k);
      g.fillText(`${v}`, x + w + 7 * k, y + 3.5 * k);
    }
  }
  // the tool and the date, small, in the corner
  g.fillStyle = col('--muted', '#666');
  g.font = `${9.5 * k}px ${mono}`;
  g.textAlign = 'right';
  g.fillText(`OpenAudioEditor · ${new Date().toISOString().slice(0, 10)}`, c.width - 16 * k, c.height - 7 * k);
  return await new Promise((res) => c.toBlob(res, 'image/png'));
}
