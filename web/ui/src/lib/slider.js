// slider.js — what every value slider of the page shares (as in OASynth): precise(), a Svelte action on an
// <input type=range> that makes it exact to set (Shift while dragging moves ten times less; the arrows step 1 % of
// the travel, with Shift 0.1 %, Page Up / Down 10 %; a parameter with a step moves one step at a time), and
// parseValue(), a typed value for a catalog parameter ("−3", "-3 dB", "2,5", "1.2 kHz").
// The action reads and writes the slider's position through opt: { value(), set(position), step? }.

import { parseFreq } from './timefmt.js';

export function precise(node, opt) {
  let o = opt, shift = false, last = null, anchor = null;
  const lo = () => +node.min, hi = () => +node.max;
  const clamp = (n) => Math.min(hi(), Math.max(lo(), n));
  const down = (e) => { shift = e.shiftKey; last = +node.value; anchor = null; };
  const move = (e) => { shift = e.shiftKey; };
  function input() {
    const raw = +node.value;
    if (shift) { // from where Shift went down, a tenth of the way the pointer travels
      anchor ??= { raw: last ?? raw, at: o.value() };
      o.set(clamp(anchor.at + (raw - anchor.raw) * 0.1));
    } else {
      anchor = null;
      o.set(raw);
    }
    last = raw;
  }
  function key(e) {
    const dir = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1, PageUp: 10, PageDown: -10 }[e.code];
    if (!dir || e.metaKey || e.ctrlKey || e.altKey) return;
    e.preventDefault();
    const whole = o.step !== undefined; // a step given is the smallest there is (a whole number)
    const step = o.step ?? (hi() - lo()) * 0.01;
    o.set(clamp(o.value() + dir * step * (e.shiftKey && !whole ? 0.1 : 1)));
  }
  node.addEventListener('pointerdown', down);
  node.addEventListener('pointermove', move);
  node.addEventListener('input', input);
  node.addEventListener('keydown', key);
  return {
    update(next) { o = next; },
    destroy() {
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointermove', move);
      node.removeEventListener('input', input);
      node.removeEventListener('keydown', key);
    },
  };
}

// A typed value for a catalog parameter, clamped to its range, or null when it is not a number. A frequency reads as
// it is written (1.2 kHz, 1.2k: parseFreq).
export function parseValue(p, text) {
  if (p.unit === 'Hz') {
    const f = parseFreq(text);
    return Number.isFinite(f) ? Math.min(p.max, Math.max(p.min, f)) : null;
  }
  const m = /^\s*([+\-−]?\d*[.,]?\d+(?:e[+-]?\d+)?)/i.exec(text ?? '');
  if (!m) return null;
  const v = parseFloat(m[1].replace(',', '.').replace('−', '-'));
  return Number.isFinite(v) ? Math.min(p.max, Math.max(p.min, v)) : null;
}

// Whether a catalog parameter matters with these values (by id): its `when` is alternatives joined by |, each
// conditions joined by &, each id=v,v… or id!=v,v… (empty: always).
export function shown(p, values) {
  if (p.hidden) return false; // set by a tool of the UI (the denoiser's noise sample), never a control
  if (!p.when) return true;
  return p.when.split('|').some((alt) =>
    alt.split('&').every((term) => {
      const neg = term.includes('!='), [id, list] = term.split(neg ? '!=' : '=');
      const hit = list.split(',').map(Number).includes(Math.round(values[id]));
      return neg ? !hit : hit;
    }));
}

// A catalog parameter's value as it reads: its choice's label, the labels of a set's toggles on, or the number to its
// step and its unit (kHz past 1000 Hz; a ratio reads 3:1).
export function fmtParam(p, v) {
  if (p.mask) {
    const on = p.labels.filter((_, i) => ((v >> i) & 1) === 1), off = p.labels.filter((_, i) => ((v >> i) & 1) === 0);
    if (!off.length) return 'all';
    if (!on.length) return 'none';
    return on.length > off.length ? `all but ${off.join(' ')}` : on.join(' ');
  }
  if (p.labels?.length) return p.labels[Math.round(v - p.min)] ?? String(v);
  if (p.unit === 'Hz' && v >= 1000) return `${+(v / 1000).toFixed(v >= 10000 ? 1 : 2)} kHz`;
  const digits = p.step >= 1 ? 0 : p.step >= 0.1 ? 1 : 2;
  const n = Math.abs(v) < 1e-9 ? 0 : +v.toFixed(digits);
  const unit = !p.unit ? '' : p.unit.startsWith(':') ? p.unit : ` ${p.unit}`;
  return `${n}${unit}`.replace('-', '−');
}

// A log slider's travel (0 … 1) for a value, and back; a linear one is its own value.
export const toTravel = (p, v) => (p.log ? Math.log(v / p.min) / Math.log(p.max / p.min) : v);
export const fromTravel = (p, t) => (p.log ? p.min * (p.max / p.min) ** t : t);
