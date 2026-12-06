// test_codeplan.mjs — the Code view's JSON checked and planned (ui/src/lib/codeplan.js): effects changed, removed,
// added at the end; edits kept as they are or removed, never written; the crop; every error said.
// Run: node web/test_codeplan.mjs
import assert from 'node:assert/strict';
import { planCode, effectValues } from './ui/src/lib/codeplan.js';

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

console.log('code plan ok: changes, removals, additions, crop, errors');
