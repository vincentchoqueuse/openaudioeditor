// codeplan.js — the Code view's JSON brought to a project, as a plan (no state, no engine): what is checked and
// what changes. The operations wanted are matched in order with the project's: an edit must stay as it is or go
// (it holds audio: it cannot be written); an effect may change its range, on / off and settings, or go; effects
// added go at the end. Then the crop. The session (applyCode) carries the plan out. Tested by web/test_codeplan.mjs.

const isFrame = (v) => Number.isInteger(v) && v >= 0;
const sameKind = (a, b) => a.op === b.op && (a.op !== 'effect' || a.effect === b.effect);

// an effect's settings in catalog order, missing ones at their default, each kept within its range
export const effectValues = (e, op) => e.params.map((q) => Math.min(q.max, Math.max(q.min, op.params?.[q.id] ?? q.default)));

// doc: the JSON parsed; ops: the project's operations; effects: the catalog's; full: the file's length in frames.
// Returns { error } (nothing to change then), or { removed: [k…] (indices, ascending), kept: [op…] (in order: the
// project's operations left, now 0, 1, 2…, as wanted), added: [op…] (new effects, at the end), crop: [a, b] | null }.
export function planCode(doc, ops, effects, full) {
  if (!doc || !Array.isArray(doc.ops)) return { error: 'ops: a list of operations is expected' };
  const byId = Object.fromEntries(effects.map((e) => [e.id, e]));
  const kept = [], added = [], keptAt = [];
  let j = 0;
  for (const [i, op] of doc.ops.entries()) {
    const at = `ops[${i}]`;
    if (!op || typeof op.op !== 'string') return { error: `${at}: "op" is missing` };
    if (op.op === 'effect') {
      const e = byId[op.effect];
      if (!e) return { error: `${at}: no effect "${op.effect}" (${effects.map((x) => x.id).join(', ')})` };
      if (!isFrame(op.start) || !isFrame(op.end) || op.start >= op.end) return { error: `${at}: start and end must be frames, start < end` };
      for (const k of Object.keys(op.params ?? {})) {
        if (!e.params.some((q) => q.id === k)) return { error: `${at}: ${e.id} has no setting "${k}" (${e.params.map((q) => q.id).join(', ')})` };
        if (!Number.isFinite(op.params[k])) return { error: `${at}.params.${k}: a number is expected` };
      }
    }
    // matched with the next operation of the project of its kind (those skipped go), or new
    let k = j;
    while (k < ops.length && !sameKind(ops[k], op)) k++;
    if (k < ops.length) {
      if (op.op !== 'effect' && ['start', 'end', 'at', 'length'].some((x) => op[x] !== ops[k][x])) return { error: `${at}: an edit cannot be changed here, only removed` };
      if (added.length) return { error: 'New effects go at the end of ops' };
      kept.push(op);
      keptAt.push(k);
      j = k + 1;
    } else if (op.op === 'effect') {
      added.push(op);
    } else {
      return { error: `${at}: an edit (${op.op}) cannot be written here: it holds audio` };
    }
  }
  const crop = doc.crop ?? null;
  if (crop != null && !(Array.isArray(crop) && crop.length === 2 && isFrame(crop[0]) && isFrame(crop[1]) && crop[0] < crop[1] && crop[1] <= full)) {
    return { error: `crop: [start, end) in frames of the file, within 0 – ${full}` };
  }
  const removed = ops.map((_, k) => k).filter((k) => !keptAt.includes(k));
  return { removed, kept, added, crop };
}
