// operations.js — how an operation of the processing list reads (the engine's recipe entries, ops.rs): its name,
// icon and class (edit, effect, insert), its range and the summary of its settings. Shared by the Processing table
// and the side panel.
import { fmtTime } from './timefmt.js';
import { fmtParam, shown } from './slider.js';

const EDITS = {
  cut: { name: 'Cut', icon: 'cut' },
  delete: { name: 'Delete', icon: 'delete' },
  trim: { name: 'Trim', icon: 'trim' },
  paste: { name: 'Paste', icon: 'paste' },
  insert: { name: 'Recording', icon: 'record' },
};

export function describe(op, effects) {
  if (op.op === 'effect') {
    const e = effects.find((x) => x.id === op.effect);
    return { name: e?.name ?? op.effect, icon: e?.icon ?? 'gain', cls: 'effect', effect: e };
  }
  return { ...(EDITS[op.op] ?? { name: op.op, icon: 'edit' }), cls: op.op === 'insert' ? 'insert' : 'edit' };
}

// where it acts, in the page's unit
export function where(op, rate, unit) {
  const t = (fr) => fmtTime(fr, rate, unit);
  if (op.op === 'insert') return `at ${t(op.at)}`;
  if (op.op === 'paste' && op.start === op.end) return `at ${t(op.start)}`;
  return `${t(op.start)} – ${t(op.end)}`;
}

export const paramText = fmtParam;

// what it does, in a few words; `short`: an effect's values alone (a list where the name is already said)
export function summary(op, d, rate, unit, short = false) {
  if (op.op === 'effect') {
    if (op.on === false) return 'off';
    // an effect that changed the length of its range (Remove silences) says by how much
    if (op.out != null) {
      const diff = `${fmtTime(Math.abs(op.end - op.start - op.out), rate, unit)} ${op.out < op.end - op.start ? 'removed' : 'added'}`;
      return short ? diff : `${diff} · ${summary({ ...op, out: null }, d, rate, unit)}`;
    }
    const all = d.effect?.params ?? [];
    const values = Object.fromEntries(all.map((p) => [p.id, op.params?.[p.id] ?? p.default]));
    const ps = all.filter((p) => shown(p, values)); // those that matter with the others' values
    const text = (p) => paramText(p, values[p.id]);
    if (!ps.length) return short ? '' : '—';
    if (!short) return ps.map((p) => `${p.name} ${text(p)}`).join(' · ');
    // short: a single setting alone; of several, the ones moved from their defaults (three at most)
    if (ps.length === 1) return text(ps[0]);
    const moved = ps.filter((p) => Math.abs((op.params?.[p.id] ?? p.default) - p.default) > 1e-6);
    if (!moved.length) return text(ps[0]); // at its defaults: the first setting says what it is
    return moved.slice(0, 3).map((p) => `${p.name.toLowerCase()} ${text(p)}`).join(' · ') + (moved.length > 3 ? ' …' : '');
  }
  if (op.op === 'paste' || op.op === 'insert') return `${fmtTime(op.length, rate, unit)} added`;
  if (op.op === 'trim') return 'keeps this range only';
  return `${fmtTime(op.end - op.start, rate, unit)} removed`;
}
