// markertools.js — the marker tools on the views (the strip of MarkerTools.svelte): what a pointer does there, given
// how a view maps times and frequencies to its pixels. Shared by the waveform and the time-frequency views
// (Waveform.svelte) and the spectrum (Spectrum.svelte); pure, the session keeps the markers.
//
// A view's map: { tx(seconds) → x }, { fy(Hz) → y } (a time-frequency view: frequencies upward), { fx(Hz) → x } (the
// spectrum), in CSS px of its canvas; what a view does not show is left out. And { tag(m) → { x, y, w, h } | null }:
// where the marker's name is drawn, a handle too: a point marker's moves it, an interval's or a band's moves all
// of it (its 'body').
import { isTime, isPair } from './markers.js';

// the tools: Select (null: the view's own gestures), then one per kind of marker
export const TOOLS = [
  { id: null, label: 'Select', icon: 'cursor', key: '' },
  { id: 'time', label: 'Time marker', icon: 'mtime', key: '' },
  { id: 'range', label: 'Interval of time', icon: 'mrange', key: '' },
  { id: 'freq', label: 'Frequency marker', icon: 'mfreq', key: '' },
  { id: 'band', label: 'Band of frequencies', icon: 'mband', key: '' },
];

// where a marker of `kind` is drawn on a view: 'x' (times, or the spectrum's frequencies), 'y' (a time-frequency
// view's frequencies), or null (not on this view)
export function axisOf(kind, map) {
  if (isTime(kind)) return map.tx ? 'x' : null;
  return map.fx ? 'x' : map.fy ? 'y' : null;
}

// what of a marker is under the pointer (x, y): its name tag (a point marker: 'at'; a pair: 'body', all of it), else
// the end nearest, within `tol` px: { m, part: 'at' | 'to' | 'body', axis } or null
export function hitMarker(markers, x, y, map, tol = 6) {
  for (const m of [...(markers ?? [])].reverse()) { // the last drawn is on top
    const axis = axisOf(m.kind, map), r = axis && map.tag?.(m);
    if (r && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h) return { m, part: isPair(m.kind) ? 'body' : 'at', axis };
  }
  let best = null, bestD = tol;
  for (const m of markers ?? []) {
    const axis = axisOf(m.kind, map);
    if (!axis) continue;
    const to = isTime(m.kind) ? map.tx : axis === 'x' ? map.fx : map.fy;
    for (const part of isPair(m.kind) ? ['at', 'to'] : ['at']) {
      const d = Math.abs(to(m[part]) - (axis === 'x' ? x : y));
      if (d < bestD) { bestD = d; best = { m, part, axis }; }
    }
  }
  return best;
}

// a drag of marker m (`part`: an end, or 'body' from `grab`, the value under the pointer, within [lo, hi]): its
// values before, to put back for the session's moveMarker
export const startDrag = (m, part, axis, grab = null, lo = 0, hi = Infinity) => ({ m, part, axis, old: [m.at, m.to], moved: false, grab, lo, hi });

// the drag to v (seconds or Hz): an interval moved whole (by the difference; a band by the ratio, as frequencies are
// heard), kept within [lo, hi]; else the dragged end, an interval's ends crossing over (they swap, the drag goes on
// with the other)
export function dragTo(d, v) {
  const m = d.m;
  d.moved = true;
  if (d.part === 'body') {
    const [a, b] = d.old;
    if (m.kind === 'band' && d.grab > 0 && v > 0) {
      const k = Math.min(d.hi / b, Math.max(d.lo / a, v / d.grab));
      [m.at, m.to] = [a * k, b * k];
    } else {
      const dv = Math.min(d.hi - b, Math.max(d.lo - a, v - d.grab));
      [m.at, m.to] = [a + dv, b + dv];
    }
    return;
  }
  if (!isPair(m.kind)) { m.at = v; return; }
  if (d.part === 'to') {
    if (v > m.at) m.to = v; else { m.to = m.at; m.at = v; d.part = 'at'; }
  } else if (v < m.to) m.at = v; else { m.at = m.to; m.to = v; d.part = 'to'; }
}
