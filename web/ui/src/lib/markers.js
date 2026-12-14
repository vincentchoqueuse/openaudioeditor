// markers.js — the markers of a sound, as data (no state, no page): their kinds, how a new one is named and
// coloured, how they read in words, the JSON they export to and are read back from (checked), which interval an
// effect's part is, which survive a change of rate, where the cursor stops when it jumps (stopsOf), and the beats
// found continued into a grid over the whole stretch (beatGrid). The session (session.svelte.js) keeps them per sound and
// says what happened; MarkersPanel, Waveform and Spectrum show them. Tested by web/test_markers.mjs.
//
// A marker: { id, kind, at, to?, name, color }. kind: 'time' (at, s), 'range' (at → to, s: an interval of time)
// or 'band' (at → to, Hz: a band of frequencies). (A point frequency, 'freq', was a kind once: read from a file, it
// is left out.)
import { fmtTime, parseTime, parseFreq } from './timefmt.js';

export const KINDS = ['time', 'range', 'band'];
export const COLORS = ['#e5484d', '#f5a524', '#30a46c', '#0091ff', '#8e4ec6', '#e93d82', '#12a594', '#8d8d8d'];
const PREFIX = { time: 'T', range: 'R', band: 'B' };

// a time (s) or a frequency (Hz); a pair (at → to) or a point
export const isTime = (kind) => kind === 'time' || kind === 'range';
export const isPair = (kind) => kind === 'range' || kind === 'band';
export const unitOf = (kind) => (isTime(kind) ? 's' : 'Hz');

// two intervals are the same when their ends agree to a microsecond (an effect keeps a copy of its interval's times)
const EPS = 1e-6;
export const sameSpan = (a0, b0, a1, b1) => Math.abs(a0 - a1) < EPS && Math.abs(b0 - b1) < EPS;

// a new marker among `markers`: named `name`, else by its kind and rank (T1, R1, B1…), coloured the next of the
// palette. Throws when an interval does not end after it starts.
export function newMarker(markers, id, kind, at, to = null, name = null) {
  if (!KINDS.includes(kind)) throw new Error(`No marker kind "${kind}"`);
  if (isPair(kind) && !(to > at)) throw new Error('An interval needs its end after its start');
  const rank = markers.filter((m) => m.kind === kind).length + 1;
  return { id, kind, at, ...(isPair(kind) ? { to } : {}), name: name ?? `${PREFIX[kind]}${rank}`, color: COLORS[markers.length % COLORS.length] };
}

// The beats found (seconds, rising) continued into a grid over the stretch analysed [start, end): a beat tracker
// leaves out the weak beats at both ends (a quiet start, a last chord that rings, a first beat at the very start,
// which no rise announces), so the grid goes on from the first beat back to the start and from the last on to the
// end, at the spacing found there (the median of the three intervals at that end). A beat that would fall just
// before the start (a tenth of a beat at most) is the start; none is put at the end itself. → { beats (all of
// them), lead, tail (how many were added before and after: drawn fainter, they were not heard) }.
export function beatGrid(beats, start, end) {
  if (!(beats?.length >= 2)) return { beats: [...(beats ?? [])], lead: 0, tail: 0 };
  const period = (xs) => {
    const d = xs.slice(1).map((t, i) => t - xs[i]).sort((a, b) => a - b);
    return d[d.length >> 1];
  };
  const before = [], after = [], p0 = period(beats.slice(0, 4)), p1 = period(beats.slice(-4));
  if (p0 > 0) for (let t = beats[0] - p0; t >= start - p0 / 10 && before.length < 1e5; t -= p0) before.unshift(Math.max(start, t));
  if (p1 > 0) for (let t = beats[beats.length - 1] + p1; t < end && after.length < 1e5; t += p1) after.push(t);
  return { beats: [...before, ...beats, ...after], lead: before.length, tail: after.length };
}

// where the cursor stops when it jumps along the sound (frames, in order, once each): its start, its end, every
// time marker and both ends of every interval
export function stopsOf(markers, rate, length, beats = null) {
  const at = [0, length, ...(beats ?? []).map((t) => Math.round(t * rate))];
  for (const m of markers ?? []) {
    if (!isTime(m.kind)) continue;
    at.push(Math.round(m.at * rate));
    if (isPair(m.kind)) at.push(Math.round(m.to * rate));
  }
  return [...new Set(at.filter((x) => x >= 0 && x <= length))].sort((a, b) => a - b);
}
// the stop after `from` (dir 1) or before it (dir -1); the last one that way when there is none further
export function nextStop(stops, from, dir) {
  if (dir > 0) return stops.find((x) => x > from) ?? stops[stops.length - 1] ?? from;
  return stops.findLast((x) => x < from) ?? stops[0] ?? from;
}

// a marker's value in a field: a time as the editor writes it (at `rate`, in `unit`), or Hz
export const valueText = (kind, v, rate, unit = 'time') => (isTime(kind) ? fmtTime(Math.round(v * rate), rate, unit) : `${+v.toPrecision(6)}`);
// a value typed for a marker of `kind`: seconds or Hz (1.5k understood, up to `rate` / 2); null when empty, NaN when wrong
export function readValue(text, kind, rate, unit = 'time') {
  const v = String(text).trim();
  if (!v) return null;
  if (isTime(kind)) {
    const fr = parseTime(v, rate, unit);
    return fr != null && Number.isFinite(fr) && fr >= 0 ? fr / rate : NaN;
  }
  const hz = parseFreq(v);
  return Number.isFinite(hz) && hz >= 0 && hz <= rate / 2 ? hz : NaN;
}

// where a marker is, in words: "0:01.250", "0:01.000 – 0:02.000", "500 – 1000 Hz" (times at `rate`, in
// `unit`: 'time' or 'samples')
export function markerText(m, rate, unit = 'time') {
  const t = (x) => fmtTime(Math.round(x * rate), rate, unit), hz = (x) => `${+x.toPrecision(5)}`;
  if (m.kind === 'time') return t(m.at);
  if (m.kind === 'range') return `${t(m.at)} – ${t(m.to)}`;
  return `${hz(m.at)} – ${hz(m.to)} Hz`;
}

// the interval marker whose times are [a, b] (an effect's part), if any
export const rangeAt = (markers, a, b) => markers?.find((m) => m.kind === 'range' && sameSpan(m.at, m.to, a, b)) ?? null;

// one marker as JSON: { kind, at, to?, unit, name, color } (its unit said: s or Hz)
export const markerData = ({ kind, at, to, name, color }) => ({ kind, at, ...(to != null ? { to } : {}), unit: unitOf(kind), name, color });

// the markers as their JSON file: { file, rate, markers: [...] }, by kind then place
export function markersDoc(file, rate, markers) {
  const order = (m) => KINDS.indexOf(m.kind);
  return { file, rate, markers: [...markers].sort((a, b) => order(a) - order(b) || a.at - b.at).map(markerData) };
}

// markers read from JSON (a file as exported, a project's), checked: the kinds and values that make no sense are left
// out; times may be in ms; a missing colour is the palette's next after `after` markers. Ids from `nextId()`.
export function readMarkers(list, nextId, after = 0) {
  return list.filter((m) => KINDS.includes(m?.kind) && Number.isFinite(m.at) && (!isPair(m.kind) || (Number.isFinite(m.to) && m.to > m.at)))
    .map((m, j) => {
      const k = isTime(m.kind) && m.unit === 'ms' ? 1e-3 : 1;
      return { id: nextId(), kind: m.kind, at: m.at * k, ...(isPair(m.kind) ? { to: m.to * k } : {}), name: String(m.name ?? ''),
        color: /^#[0-9a-f]{6}$/i.test(m.color) ? m.color : COLORS[(after + j) % COLORS.length] };
    });
}

// the markers that still mean something at sample rate `rate`: the bands that start below its Nyquist (cut there)
export function markersAtRate(markers, rate) {
  const ny = rate / 2;
  return markers.filter((m) => isTime(m.kind) || m.at < ny).map((m) => (m.kind === 'band' ? { ...m, to: Math.min(m.to, ny) } : { ...m }));
}
