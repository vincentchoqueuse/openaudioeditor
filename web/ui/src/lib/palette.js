// palette.js — how the command palette reads what is typed (no state, no page; tested by web/test_palette.mjs): the
// words that find an item (each anywhere in its label or its hint, better at a word's start) and the values typed
// after them — `gain -3`, `low cut 80`, `go 1:23`, `select 10 20` —, which an item that takes values turns into what
// it will do (an effect's first settings in the catalog's order, a time). CommandPalette lists what `rank` gives.
import { parseValue, shown, fmtParam } from './slider.js';
import { parseTime } from './timefmt.js';

// a value: a number with or without a sign and a unit (-3, 2,5, 80hz, 1.5k, 250ms), or a time (1:23.5)
const VALUE = /^(?:[+\-−]?(?:\d+(?:[.,]\d*)?|[.,]\d+)(?:e[+-]?\d+)?[a-zµ%]*|\d+(?::\d+){1,2}(?:[.,]\d*)?)$/i;

// what is typed: every word, and the same split into the words of a name and the values that end it
export function splitQuery(q) {
  const words = String(q ?? '').toLowerCase().split(/\s+/).filter(Boolean);
  let n = words.length;
  while (n > 0 && VALUE.test(words[n - 1])) n--;
  return { words, name: words.slice(0, n), args: words.slice(n) };
}

// a match: every word found in the label (or its hint, or `more`: words that find it though they are not shown, a
// view's family), better at a word's start; null: no match. What cannot be done now comes last.
export function score(it, words) {
  const label = it.label.toLowerCase(), hay = `${label} ${(it.hint ?? '').toLowerCase()} ${(it.more ?? '').toLowerCase()}`;
  let sc = it.disabled ? -50 : 0;
  for (const w of words) {
    const i = hay.indexOf(w);
    if (i < 0) return null;
    sc += i === 0 ? 30 : i >= label.length ? 2 : /[\s:(]/.test(label[i - 1]) ? 20 : 10;
  }
  return sc;
}

// The values typed for an effect: its settings that are numbers (not a choice, not a tool's), in the catalog's order,
// those that matter with the values so far. { set: { id: value }, text: 'frequency 80 Hz' }, or null when a value is not
// one, or there are more values than settings.
export function effectArgs(e, args) {
  const values = Object.fromEntries(e.params.map((p) => [p.id, p.default])), set = {}, said = [];
  const free = e.params.filter((p) => !p.hidden && !p.mask && !p.labels?.length);
  let i = 0;
  for (const a of args) {
    while (i < free.length && !shown(free[i], values)) i++;
    const p = free[i++];
    if (!p || a.includes(':')) return null;
    const v = parseValue(p, a);
    if (v === null) return null;
    values[p.id] = set[p.id] = v;
    said.push(p.name.toLowerCase() === e.name.toLowerCase() ? fmtParam(p, v) : `${p.name.toLowerCase()} ${fmtParam(p, v)}`); // Gain · −3 dB, not Gain · gain −3 dB
  }
  return said.length ? { set, text: said.join(' · ') } : null;
}

// a time typed as a value, in frames: 1:23.5, 12, 12s, 250ms (in the samples unit, a bare number is a frame); null
// when it is not one
export function timeArg(text, rate, unit = 'time') {
  const t = String(text).trim().toLowerCase().replace(',', '.');
  const ms = /^(\d*\.?\d+)ms$/.exec(t);
  if (ms) return Math.round((+ms[1] / 1000) * rate);
  if (/^\d*\.?\d+s$/.test(t)) return Math.round(parseFloat(t) * rate);
  return parseTime(t, rate, t.includes(':') ? 'time' : unit);
}

// The items for what is typed, best first (at most `max`). An item with `take(args)` reads the values typed after
// its name: what it gives ({ label, hint, run… }) replaces it; null, it does not take them. Nothing typed: the list
// as it is. `recent` (labels, latest first) goes before the rest of an equal match.
export function rank(items, q, recent = [], max = 60) {
  const { words, name, args } = splitQuery(q);
  const again = (it) => { const i = recent.indexOf(it.label); return i < 0 ? 0 : Math.max(1, 5 - i); };
  if (!words.length) return items.slice(0, max);
  const out = [];
  for (const it of items) {
    let best = null;
    const plain = score(it, words);
    if (plain !== null) best = { it, sc: plain + again(it) };
    if (args.length && name.length && it.take) {
      const sc = score(it, name), got = sc === null ? null : it.take(args);
      if (got && (best === null || sc + 40 > best.sc)) best = { it: { ...it, ...got }, sc: sc + 40 + again(it) };
    }
    if (best) out.push(best);
  }
  return out.sort((a, b) => b.sc - a.sc).slice(0, max).map((x) => x.it);
}
