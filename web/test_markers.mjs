// test_markers.mjs — the markers as data (ui/src/lib/markers.js): naming and colours, intervals checked, words,
// the JSON written and read back (ms, bad entries left out), the interval an effect's part is, a change of rate.
// Run: node web/test_markers.mjs
import assert from 'node:assert/strict';
import { KINDS, COLORS, isTime, isPair, newMarker, markerText, sameSpan, rangeAt, markersDoc, markerData, readMarkers, markersAtRate, valueText, readValue, stopsOf, nextStop, beatGrid } from './ui/src/lib/markers.js';
import { hitMarker, startDrag, dragTo } from './ui/src/lib/markertools.js';

let id = 1;
const next = () => id++;
const ms = [];
ms.push(newMarker(ms, next(), 'time', 1.25));
ms.push(newMarker(ms, next(), 'range', 0.5, 0.75));
ms.push(newMarker(ms, next(), 'band', 3000, 4000));
ms.push(newMarker(ms, next(), 'band', 500, 1000, 'Voice'));
ms.push(newMarker(ms, next(), 'time', 2));
assert.deepEqual(ms.map((m) => m.name), ['T1', 'R1', 'B1', 'Voice', 'T2']);
assert.deepEqual(ms.map((m) => m.color), COLORS.slice(0, 5));
assert.ok(!('to' in ms[0]) && ms[1].to === 0.75);
assert.throws(() => newMarker(ms, next(), 'range', 1, 1), /end after its start/);
assert.throws(() => newMarker(ms, next(), 'point', 1), /No marker kind/);
assert.throws(() => newMarker(ms, next(), 'freq', 3000), /No marker kind/, 'a point frequency is no longer a kind');
assert.ok(isTime('range') && !isTime('band') && isPair('band') && !isPair('time'));

assert.equal(markerText(ms[0], 48000), '0:01.250');
assert.equal(markerText(ms[1], 48000), '0:00.500 – 0:00.750');
assert.equal(markerText(ms[1], 48000, 'samples'), '24000 – 36000');
assert.equal(markerText(ms[3], 48000), '500 – 1000 Hz');

assert.ok(sameSpan(0.5, 0.75, 0.5 + 1e-8, 0.75) && !sameSpan(0.5, 0.75, 0.5, 0.76));
assert.equal(rangeAt(ms, 0.5, 0.75)?.name, 'R1');
assert.equal(rangeAt(ms, 0.5, 0.8), null);
assert.equal(rangeAt(undefined, 0, 1), null);

// the file: sorted by kind then place, units said; read back the same
const doc = markersDoc('take', 48000, ms);
assert.deepEqual(doc.markers.map((m) => m.name), ['T1', 'T2', 'R1', 'Voice', 'B1']);
assert.deepEqual(doc.markers.map((m) => m.unit), ['s', 's', 's', 'Hz', 'Hz']);
const back = readMarkers(JSON.parse(JSON.stringify(doc)).markers, next);
assert.deepEqual(back.map(markerData), doc.markers);
assert.ok(new Set(back.map((m) => m.id)).size === back.length && back.every((m) => m.id > 5));

// read: ms converted, nonsense left out, a missing colour the next of the palette
const read = readMarkers([
  { kind: 'time', at: 1500, unit: 'ms', name: 'a' },
  { kind: 'range', at: 2, to: 1 },
  { kind: 'what', at: 1 },
  { kind: 'freq', at: 3000 },
  { kind: 'band', at: 100, to: 200, color: 'red' },
  null,
], next, 3);
assert.deepEqual(read.map((m) => [m.kind, m.at, m.to]), [['time', 1.5, undefined], ['band', 100, 200]]);
assert.equal(read[1].color, COLORS[4]);
assert.equal(read[1].name, '');

// at 16 kHz: a band past 8 kHz goes, one across it is cut there, times stay; copies, not the same objects
const hi = [...ms, newMarker(ms, next(), 'band', 9000, 10000), newMarker(ms, next(), 'band', 6000, 12000)];
const at16 = markersAtRate(hi, 16000);
assert.deepEqual(at16.map((m) => m.name), ['T1', 'R1', 'B1', 'Voice', 'T2', 'B3']);
assert.equal(at16.at(-1).to, 8000);
assert.ok(at16.every((m, i) => m !== hi[i]));
assert.deepEqual(KINDS, ['time', 'range', 'band']);

// values in the fields: typed and read back
assert.equal(readValue(valueText('range', 1.5, 48000), 'range', 48000), 1.5);
assert.equal(readValue('', 'time', 48000), null);
assert.ok(Number.isNaN(readValue('abc', 'time', 48000)));
assert.equal(readValue('1.5k', 'band', 48000), 1500);
assert.ok(Number.isNaN(readValue('30k', 'band', 48000)), 'past Nyquist');
assert.equal(valueText('band', 1234.5678901, 48000), '1234.57');

// on a view: the name tag is a handle (a point: its time; a pair: all of it), else the nearest end
const map = { tx: (s) => s * 100, tag: (m) => (m.kind === 'range' ? { x: m.at * 100, y: 80, w: 30, h: 14 } : { x: m.at * 100, y: 0, w: 20, h: 14 }) };
const r = newMarker([], 1, 'range', 1, 2), t = newMarker([r], 2, 'time', 3);
assert.deepEqual(hitMarker([r, t], 110, 85, map), { m: r, part: 'body', axis: 'x' });
assert.deepEqual(hitMarker([r, t], 305, 5, map), { m: t, part: 'at', axis: 'x' });
assert.deepEqual(hitMarker([r, t], 198, 40, map), { m: r, part: 'to', axis: 'x' });
assert.equal(hitMarker([r, t], 150, 40, map), null, 'inside an interval, off its tag: the view selects');
// an interval moved whole, kept within the sound; a band by the ratio
let d = startDrag(r, 'body', 'x', 1.2, 0, 4);
dragTo(d, 1.7);
assert.deepEqual([r.at, r.to], [1.5, 2.5]);
dragTo(d, 4);
assert.deepEqual([r.at, r.to], [3, 4], 'stopped at the end');
dragTo(d, -5);
assert.deepEqual([r.at, r.to], [0, 1], 'and at the start');
const b = newMarker([], 3, 'band', 500, 1000);
d = startDrag(b, 'body', 'y', 600, 1, 24000);
dragTo(d, 1200);
assert.deepEqual([b.at, b.to], [1000, 2000], 'a band an octave up');

// where the cursor stops when it jumps: the ends of the sound, the time markers, both ends of an interval (no band)
const stops = stopsOf([{ kind: 'time', at: 1 }, { kind: 'range', at: 0.5, to: 1 }, { kind: 'band', at: 100, to: 200 }, { kind: 'time', at: 9 }], 1000, 2000);
assert.deepEqual(stops, [0, 500, 1000, 2000], 'in order, once each, none past the end');
assert.equal(nextStop(stops, 500, 1), 1000);
assert.equal(nextStop(stops, 501, -1), 500);
assert.equal(nextStop(stops, 500, -1), 0);
assert.equal(nextStop(stops, 2000, 1), 2000, 'at the end: it stays');
assert.equal(nextStop(stops, 0, -1), 0);
assert.deepEqual(stopsOf(null, 48000, 100), [0, 100]);
assert.deepEqual(stopsOf([{ kind: 'time', at: 1 }], 1000, 2000, [0.5, 1, 1.5, 3]), [0, 500, 1000, 1500, 2000], 'the beats are stops too');

// the beats found, continued into a grid over the stretch: four chords every 1.6 s, the first at 0 not found
{
  const near = (a, b) => a.length === b.length && a.every((x, i) => Math.abs(x - b[i]) < 1e-9);
  let g = beatGrid([1.6, 3.2, 4.8], 0, 6.4);
  assert.ok(near(g.beats, [0, 1.6, 3.2, 4.8]) && g.lead === 1 && g.tail === 0, JSON.stringify(g)); // none at the end itself
  // a quiet start and end: the grid goes on both ways at the spacing found at each end, inside the stretch only
  g = beatGrid([2, 2.5, 3, 3.5, 4.1, 4.7], 0.9, 6);
  assert.ok(near(g.beats, [1, 1.5, 2, 2.5, 3, 3.5, 4.1, 4.7, 5.3, 5.9]) && g.lead === 2 && g.tail === 2, JSON.stringify(g));
  // a first beat that would fall just before the start (a tenth of a beat at most) is the start; further, none
  assert.ok(near(beatGrid([0.49, 0.99, 1.49], 0, 1.6).beats, [0, 0.49, 0.99, 1.49]));
  assert.ok(near(beatGrid([0.4, 0.9, 1.4], 0, 1.6).beats, [0.4, 0.9, 1.4]));
  // a selection: the grid stays within it
  g = beatGrid([10.5, 11, 11.5], 10, 12);
  assert.ok(near(g.beats, [10, 10.5, 11, 11.5]) && g.lead === 1 && g.tail === 0, JSON.stringify(g));
  // one odd interval does not set the spacing (the median); fewer than two beats: as they are
  assert.ok(near(beatGrid([1, 1.5, 2.4, 2.9], 0, 3).beats, [0, 0.5, 1, 1.5, 2.4, 2.9]));
  assert.deepEqual(beatGrid([1], 0, 3), { beats: [1], lead: 0, tail: 0 });
  assert.deepEqual(beatGrid(null, 0, 3), { beats: [], lead: 0, tail: 0 });
}

console.log('markers ok: names, colours, words, JSON both ways, intervals, rates, fields, handles, whole moves, where the cursor stops, the beats as a grid');
