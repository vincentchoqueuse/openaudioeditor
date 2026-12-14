// test_palette.mjs — what the command palette reads in what is typed (ui/src/lib/palette.js), on the engine's real
// catalog: the words and the values that end them, an effect's values in its settings' order (units, clamping,
// refusals), a time typed, the ranking (a value taken, a number that is part of a name, the recent first).
// Run: node web/test_palette.mjs [wasm dir].
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Editor } from './ui/public/wasm-api.js';
import { splitQuery, score, effectArgs, timeArg, rank } from './ui/src/lib/palette.js';
import { shown } from './ui/src/lib/slider.js';

const here = dirname(fileURLToPath(import.meta.url));
const dir = process.argv[2] ?? resolve(here, '../target/wasm32-unknown-unknown/release');
const effects = new Editor(await instantiate(readFileSync(resolve(dir, 'editor.wasm')))).catalog().effects;
const fx = (id) => effects.find((e) => e.id === id) ?? assert.fail(`no effect ${id}`);

// the words, and the values that end them
assert.deepEqual(splitQuery('  Gain  -3 '), { words: ['gain', '-3'], name: ['gain'], args: ['-3'] });
assert.deepEqual(splitQuery('low cut 80hz').args, ['80hz']);
assert.deepEqual(splitQuery('select 1:02.5 90s').args, ['1:02.5', '90s']);
assert.deepEqual(splitQuery('eq 1.5k +3 2,5').args, ['1.5k', '+3', '2,5']);
assert.deepEqual(splitQuery('24 bit').args, [], 'a number before a word is part of the name');
assert.deepEqual(splitQuery('').words, []);

// an effect's values: its number settings in the catalog's order
// (the first that matters at the defaults: the Filter's order is set only when its order is not the minimum one)
const defaults = (e) => Object.fromEntries(e.params.map((p) => [p.id, p.default]));
const gain = fx('gain'), first = (e) => e.params.find((p) => !p.mask && !p.labels?.length && shown(p, defaults(e)));
assert.deepEqual(effectArgs(gain, ['-3']).set, { [first(gain).id]: -3 });
assert.match(effectArgs(gain, ['-3']).text, /−3 dB$/);
assert.deepEqual(effectArgs(gain, ['−4,5db']).set, { [first(gain).id]: -4.5 }, 'a typographic minus, a decimal comma, a unit');
assert.equal(effectArgs(gain, ['999']).set[first(gain).id], first(gain).max, 'clamped to the setting');
assert.equal(effectArgs(gain, ['1:23']), null, 'a time is not a level');
assert.equal(effectArgs(gain, ['-3', '2', '1', '0', '5', '6', '7', '8', '9']), null, 'more values than settings');
assert.equal(effectArgs(gain, []), null);
const cut = effects.find((e) => first(e)?.unit === 'Hz') ?? assert.fail('an effect whose first setting is a frequency');
assert.equal(effectArgs(cut, ['1.5k']).set[first(cut).id], Math.min(first(cut).max, 1500), 'a frequency as it is written');
// every effect: a value in range for its first number setting is taken as it is
for (const e of effects) {
  const p = first(e);
  if (!p) { assert.equal(effectArgs(e, ['1']), null, `${e.id} takes no value`); continue; }
  const got = effectArgs(e, [String(p.default)]);
  assert.ok(got && Math.abs(got.set[p.id] - p.default) < 1e-9, `${e.id}: ${p.id}`);
}

// a time typed
assert.equal(timeArg('1:23', 48000), 83 * 48000);
assert.equal(timeArg('12', 48000), 12 * 48000);
assert.equal(timeArg('1,5s', 48000), 72000);
assert.equal(timeArg('250ms', 48000), 12000);
assert.equal(timeArg('1000', 48000, 'samples'), 1000, 'a frame in the samples unit');
assert.equal(timeArg('0:01', 48000, 'samples'), 48000, 'a time written as one stays one');
assert.equal(timeArg('abc', 48000), null);

// the ranking
const items = [
  ...effects.map((e) => ({ label: e.name, hint: 'Add effect', take: (a) => { const g = effectArgs(e, a); return g && { label: `${e.name} · ${g.text}`, set: g.set }; } })),
  { label: 'Export WAV 16-bit' }, { label: 'Export WAV 24-bit' },
  { label: 'Go to a time…', hint: 'go 1:23', take: ([a]) => { const x = timeArg(a, 48000); return x === null ? null : { label: `Go to ${x}`, frame: x }; } },
  { label: 'Go to interview.wav' },
];
assert.equal(rank(items, '').length, items.length, 'nothing typed: the list as it is');
assert.equal(rank(items, '', [], 5).length, 5);
let got = rank(items, 'gain -3');
assert.equal(got[0].label, `${gain.name} · ${effectArgs(gain, ['-3']).text}`);
assert.deepEqual(got[0].set, effectArgs(gain, ['-3']).set);
assert.equal(rank(items, 'wav 24')[0].label, 'Export WAV 24-bit', 'a number that is part of the name finds it');
got = rank(items, 'go 1:23');
assert.equal(got[0].frame, 83 * 48000);
assert.ok(!got.some((x) => x.label === 'Go to interview.wav'), 'what takes no value does not match one');
assert.equal(rank(items, 'go')[0].label, 'Go to a time…', 'no value: the item as it is');
assert.deepEqual(rank(items, '-3'), [], 'a value alone names nothing');
assert.deepEqual(rank(items, 'zzz'), []);
// words that find an item though they are not shown (a view's family)
{
  const views = [{ label: 'Scalogram', hint: '|CWT|²', more: 'Wavelets (CWT)' }, { label: 'Spectrogram', hint: '|STFT|²', more: 'Fourier (STFT)' }];
  assert.deepEqual(rank(views, 'wavelet').map((x) => x.label), ['Scalogram']);
  assert.deepEqual(rank(views, 'gram').map((x) => x.label), ['Scalogram', 'Spectrogram']);
}
// the recent first among equal matches, the latest before the others
const two = effects.filter((e) => e.name.toLowerCase().includes('cut')).map((e) => e.name);
assert.ok(two.length >= 2, 'two effects with "cut" in their names');
const same = (name) => score({ label: name }, ['cut']);
const tied = two.filter((n) => same(n) === same(two[0]));
if (tied.length >= 2) assert.equal(rank(items, 'cut', [tied[1]])[0].label, tied[1]);
assert.equal(score({ label: 'Gain', disabled: true }, ['gain']), -20, 'what cannot be done now comes last');

console.log(`palette ok: words and values, ${effects.length} effects' values, times, ranking, recent first`);
