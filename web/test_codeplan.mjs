// test_codeplan.mjs — the Code view's JSON checked and planned (ui/src/lib/codeplan.js): effects changed, removed,
// added at the end; edits kept as they are or removed, never written; the crop; every error said. Then a project as
// a document (ui/src/lib/projectdoc.js): the views written and read back, a document fitted to another sound, a link.
// Run: node web/test_codeplan.mjs
import assert from 'node:assert/strict';
import { planCode, effectValues } from './ui/src/lib/codeplan.js';
globalThis.location = { origin: 'https://example.org', pathname: '/openaudioeditor/', hash: '' };
const { isProject, viewsDoc, viewsFrom, fitDoc, projectLink, projectFromLink } = await import('./ui/src/lib/projectdoc.js');
const { newRep, defaultReps } = await import('./ui/src/lib/reps.js');

const effects = [
  { id: 'gain', params: [{ id: 'gain', min: -48, max: 24, default: 0 }] },
  { id: 'highpass', params: [{ id: 'freq', min: 20, max: 2000, default: 80 }, { id: 'slope', min: 0, max: 1, default: 0 }] },
  { id: 'dc', params: [] },
];
const ops = [
  { op: 'effect', effect: 'gain', start: 0, end: 100, params: { gain: -6 } },
  { op: 'cut', start: 10, end: 20 },
  { op: 'effect', effect: 'highpass', start: 0, end: 90, params: {} },
];
const plan = (doc) => planCode(doc, ops, effects, 1000);

// as it is: nothing removed or added
assert.deepEqual(plan({ ops }), { removed: [], kept: ops, added: [], crop: null });
// an effect changed and one removed; one added at the end; the crop
const g = { ...ops[0], params: { gain: 3 } }, add = { op: 'effect', effect: 'gain', start: 5, end: 50 };
assert.deepEqual(plan({ ops: [g, ops[1], add], crop: [0, 500] }), { removed: [2], kept: [g, ops[1]], added: [add], crop: [0, 500] });
// the edit removed: the operations after it keep their place in the list
assert.deepEqual(plan({ ops: [ops[0], ops[2]] }).removed, [1]);
assert.deepEqual(plan({ ops: [] }).removed, [0, 1, 2]);

// errors
const err = (doc) => plan(doc).error;
assert.match(err(null), /a list of operations/);
assert.match(err({ ops: [{}] }), /ops\[0\]: "op" is missing/);
assert.match(err({ ops: [{ op: 'effect', effect: 'reverb', start: 0, end: 1 }] }), /no effect "reverb" \(gain, highpass, dc\)/);
assert.match(err({ ops: [{ op: 'effect', effect: 'gain', start: 5, end: 5 }] }), /start < end/);
assert.match(err({ ops: [{ op: 'effect', effect: 'gain', start: 0, end: 5, params: { q: 1 } }] }), /no setting "q" \(gain\)/);
assert.match(err({ ops: [{ op: 'effect', effect: 'gain', start: 0, end: 5, params: { gain: 'loud' } }] }), /params\.gain: a number/);
assert.match(err({ ops: [ops[0], { ...ops[1], end: 30 }] }), /an edit cannot be changed here/);
assert.match(err({ ops: [{ op: 'paste', at: 0, length: 9 }] }), /cannot be written here: it holds audio/);
assert.match(err({ ops: [{ op: 'effect', effect: 'dc', start: 0, end: 9 }, ops[0]] }), /New effects go at the end/);
for (const crop of [[0, 2000], [5, 5], [1.5, 9], 'all']) assert.match(err({ ops, crop }), /crop: \[start, end\) in frames.*0 – 1000/);

// settings: catalog order, defaults filled, kept in range
assert.deepEqual(effectValues(effects[1], { params: { slope: 4 } }), [80, 1]);
assert.deepEqual(effectValues(effects[0], { params: { gain: -100 } }), [-48]);

// ---- projectdoc.js ----
// the views as data: the default ones are their kinds alone; a setting changed is written, and read back; the one
// shown is said when it is not the first; ids are not written, and are new when read
{
  const reps = defaultReps();
  assert.deepEqual(viewsDoc(reps, reps[0].id), { views: [{ kind: 'tf', method: 0 }, { kind: 'spectrum' }] });
  const r = [newRep(1), newRep('spectrum'), newRep('inst'), newRep(15)];
  Object.assign(r[0], { win: 4096, scale: 0, cmap: 'viridis' });
  Object.assign(r[1], { scale: 0, lines: 'esprit', scope: 'ranges', ranges: ['Noise 1'] });
  Object.assign(r[2], { lo: 500, hi: 3000 });
  r[3].roll = false;
  const doc = viewsDoc(r, r[2].id);
  assert.deepEqual(doc, { views: [{ kind: 'tf', method: 1, win: 4096, scale: 0, cmap: 'viridis' }, { kind: 'spectrum', scale: 0, scope: 'ranges', ranges: ['Noise 1'], lines: 'esprit' },
    { kind: 'inst', lo: 500, hi: 3000 }, { kind: 'tf', method: 15, roll: false }], shown: 2 });
  const back = viewsFrom(JSON.parse(JSON.stringify(doc.views)));
  assert.deepEqual(viewsDoc(back, back[2].id), doc);
  assert.deepEqual(back.map(({ id, ...x }) => x), r.map(({ id, ...x }) => x));
  assert.ok(back.every((x, i) => x.id && x.id !== r[i].id) && new Set(back.map((x) => x.id)).size === 4);
  // what is not a view, a kind unknown, a setting unknown or of another kind than its default: left out, the rest read
  const odd = viewsFrom([null, 7, { kind: 'levels' }, { kind: 'tf', method: 'x' }, { kind: 'tf', method: 999 },
    { kind: 'spectrum', n: '8192', window: 2, nope: 1, overlap: Infinity, id: 'mine' }, { kind: 'tf', method: 2 }]);
  assert.equal(odd.length, 2);
  assert.deepEqual([odd[0].kind, odd[0].n, odd[0].window, odd[0].overlap, odd[0].nope, odd[0].id === 'mine'], ['spectrum', 8192, 2, 0.5, undefined, false]);
  assert.deepEqual([odd[1].kind, odd[1].method], ['tf', 1]); // the reassignment no longer offered, as the classical one
  assert.equal(viewsFrom(undefined), null);
  assert.equal(viewsFrom(Array.from({ length: 40 }, () => ({ kind: 'spectrum' }))).length, 24);
}
// a document fitted to a sound: the effects alone (the edits counted), their ranges at the sound's rate and within
// what the crop keeps, one on the whole sound over all of it, one past the end left out, what an effect gave
// (`out`) not kept; the crop within the file, the whole file when it is none or makes no sense
{
  const doc = { format: 'oaeditor-recipe', version: 1, file: 'a', rate: 48000, crop: [4800, 96000], ops: [
    { op: 'effect', effect: 'gain', start: 0, end: 91200, whole: true, params: { gain: -3 } },
    { op: 'cut', start: 100, end: 200 },
    { op: 'effect', effect: 'silences', start: 4800, end: 9600, params: {}, out: 3000 },
    { op: 'effect', effect: 'dc', start: 90000, end: 91000, on: false },
  ], markers: [{ kind: 'time', at: 1 }], views: [{ kind: 'spectrum' }] };
  assert.ok(isProject(doc) && !isProject({ markers: [] }) && !isProject([]) && !isProject(null));
  const same = fitDoc(doc, 48000, 96000);
  assert.deepEqual([same.edits, same.past, same.doc.crop], [1, 0, [4800, 96000]]);
  assert.deepEqual(same.doc.ops.map((o) => [o.effect, o.start, o.end, o.on, o.out]), [['gain', 0, 91200, undefined, undefined], ['silences', 4800, 9600, undefined, undefined], ['dc', 90000, 91000, false, undefined]]);
  assert.deepEqual([same.doc.markers, same.doc.views, same.doc.file], [doc.markers, doc.views, 'a']);
  // a sound at half the rate and shorter: 1 s of file, the crop from 0.1 s to its end
  const half = fitDoc(doc, 24000, 24000);
  assert.deepEqual([half.doc.rate, half.doc.crop, half.edits, half.past], [24000, [2400, 24000], 1, 1]);
  assert.deepEqual(half.doc.ops.map((o) => [o.effect, o.start, o.end]), [['gain', 0, 21600], ['silences', 2400, 4800]]);
  assert.deepEqual(fitDoc({ ops: [], crop: [5, 5] }, 8000, 100).doc.crop, [0, 100]);
  assert.deepEqual(fitDoc({ ops: [], crop: 'x' }, 8000, 100).doc.crop, [0, 100]);
  assert.deepEqual(fitDoc({ ops: [{ op: 'effect', effect: 'gain', start: 'a', end: 9 }] }, 8000, 100), { doc: { rate: 8000, crop: [0, 100], ops: [] }, edits: 0, past: 1 });
  // fitted, a document is one the plan accepts on a sound with no operation: its effects are all to add
  const plan = planCode(same.doc, [], [{ id: 'gain', params: [{ id: 'gain', min: -48, max: 24, default: 0 }] }, { id: 'silences', params: [] }, { id: 'dc', params: [] }], 96000);
  assert.deepEqual([plan.error, plan.added.length, plan.removed, plan.crop], [undefined, 3, [], [4800, 96000]]);
}
// a document in a link comes back whole (accents included); what is not a project's link gives null
{
  const doc = { format: 'oaeditor-recipe', file: 'Série de Fourier', ops: [{ op: 'effect', effect: 'decimate', start: 0, end: 9, params: { factor: 3 } }], formula: 'function signal(t) { return sin(TAU * 440 * t); } // é ∑',
    views: [{ kind: 'spectrum', scale: 0 }] };
  const url = await projectLink(doc);
  assert.ok(url.startsWith('https://example.org/openaudioeditor/#p='));
  assert.deepEqual(await projectFromLink(new URL(url).hash), doc);
  assert.equal(await projectFromLink('#p=not-a-project'), null);
  assert.equal(await projectFromLink('#f=abc'), null);
  assert.equal(await projectFromLink(''), null);
}

console.log('code plan ok: changes, removals, additions, crop, errors; a project: views both ways, fitted to a sound, in a link');
