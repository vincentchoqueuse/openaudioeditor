// projectdoc.js — a project as a document that is saved, shared and opened again (pure: no state, no engine): the
// views as data (each kind and what differs from its defaults) and back, a document fitted to the sound it is
// opened on (its effects alone, at that sound's rate and within its length), and the document carried by a link
// (#p=…). The session writes the document (codeText) and carries it out (openProject, applyCode).
// Tested by web/test_codeplan.mjs.
import { newRep, defaultsOf, readReps, VIEWS_REV } from './reps.js';
import { packLink, unpackLink } from './generator.js';

// a project's document: what the Code view shows (a recipe exported is one too: its effects alone)
export const isProject = (doc) => !!doc && typeof doc === 'object' && !Array.isArray(doc) && Array.isArray(doc.ops);

const OWN = ['id', 'kind', 'method']; // what a view is, apart from its settings
const EXTRA = { roll: 'boolean' }; // settings with no default (chosen by the view until set)
const kindOf = (x) => (Array.isArray(x) ? 'array' : x === null ? 'null' : typeof x);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// the views as data: { views: [{ kind, method (a time-frequency one's), …the settings that are not the defaults }],
// shown: the place of the one shown (left out when it is the first) }
export function viewsDoc(reps, active = null) {
  const views = reps.map((r) => {
    const d = defaultsOf(r), out = r.kind === 'tf' ? { kind: r.kind, method: r.method } : { kind: r.kind };
    for (const [k, v] of Object.entries(r)) if (!OWN.includes(k) && v !== undefined && !same(v, d[k])) out[k] = v;
    return out;
  });
  const shown = reps.findIndex((r) => r.id === active);
  return { views, ...(shown > 0 ? { shown } : {}) };
}

// the views of a document, each with an id of its own: the kinds the page knows (the others left out), their
// settings where they are of the kind the default is (a number for a number…), the rest at their defaults; 24 at
// most; null when the document has no list
export function viewsFrom(list) {
  if (!Array.isArray(list)) return null;
  const known = readReps(list.filter((v) => v && typeof v === 'object' && (v.kind !== 'tf' || Number.isInteger(v.method))), VIEWS_REV);
  return known.slice(0, 24).map((v) => {
    const r = newRep(v.kind === 'tf' ? v.method : v.kind), d = defaultsOf(r);
    for (const [k, x] of Object.entries(v)) {
      const want = OWN.includes(k) ? null : k in d ? kindOf(d[k]) : EXTRA[k];
      if (want && kindOf(x) === want && (typeof x !== 'number' || Number.isFinite(x))) r[k] = x;
    }
    return r;
  });
}

// a document as it can be done on a sound of `rate` Hz whose file is `full` frames long: the crop within the file
// (the whole file when it is none, or not a part of it), the effects alone — an edit holds audio, which no
// document has — at that rate, one made on the whole sound over all of it, the others within what the crop keeps
// (one wholly past the end left out). Returns { doc, edits, past }: how many edits and effects were left out.
export function fitDoc(doc, rate, full) {
  const k = doc.rate > 0 ? rate / doc.rate : 1, at = (v) => Math.round(v * k);
  let crop = [0, full];
  if (Array.isArray(doc.crop) && doc.crop.length === 2 && doc.crop.every(Number.isFinite)) {
    const a = Math.max(0, Math.min(at(doc.crop[0]), full)), b = Math.max(0, Math.min(at(doc.crop[1]), full));
    if (b > a) crop = [a, b];
  }
  const length = crop[1] - crop[0], ops = [];
  let edits = 0, past = 0;
  for (const op of doc.ops) {
    if (op?.op !== 'effect') { edits++; continue; }
    const a = op.whole === true ? 0 : Math.max(0, Math.min(at(op.start), length)), b = op.whole === true ? length : Math.min(at(op.end), length);
    if (!(b > a)) { past++; continue; }
    const { out: _out, ...rest } = op; // what the effect gave: the sound's, not the document's
    ops.push({ ...rest, start: a, end: b });
  }
  return { doc: { ...doc, rate, crop, ops }, edits, past };
}

// the page's address with this document in it, and the document of an address (#p=…), or null
export const projectLink = (doc) => packLink('p', JSON.stringify(doc));
export async function projectFromLink(hash) {
  const text = await unpackLink('p', hash);
  if (text == null) return null;
  try { const doc = JSON.parse(text); return isProject(doc) ? doc : null; } catch { return null; }
}
