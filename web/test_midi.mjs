// midi.js: the notes written as a Standard MIDI File and read back here — header, tempo, each note's key and times,
// the order of the events on one tick, what is left out.
// Run: node web/test_midi.mjs
import assert from 'node:assert/strict';
import { midiFile } from './ui/src/lib/midi.js';

// a small reader of a format-0 file: { ppq, tempo (µs per quarter), name, events: [{ tick, status, key, velocity }] }
function read(bytes) {
  const str = (a, n) => String.fromCharCode(...bytes.subarray(a, a + n)), u32 = (a) => new DataView(bytes.buffer).getUint32(a);
  assert.equal(str(0, 4), 'MThd');
  assert.equal(u32(4), 6);
  assert.deepEqual([...bytes.subarray(8, 12)], [0, 0, 0, 1], 'format 0, one track');
  const ppq = (bytes[12] << 8) | bytes[13];
  assert.equal(str(14, 4), 'MTrk');
  const len = u32(18);
  assert.equal(22 + len, bytes.length, 'the track fills the file');
  let p = 22, tick = 0, tempo = null, name = '', ended = false;
  const events = [];
  const vlq = () => { let v = 0, b; do { b = bytes[p++]; v = (v << 7) | (b & 0x7f); } while (b & 0x80); return v; };
  while (p < bytes.length) {
    tick += vlq();
    const status = bytes[p++];
    if (status === 0xff) {
      const type = bytes[p++], n = vlq();
      if (type === 0x51) tempo = (bytes[p] << 16) | (bytes[p + 1] << 8) | bytes[p + 2];
      if (type === 0x03) name = new TextDecoder().decode(bytes.subarray(p, p + n));
      if (type === 0x2f) ended = true;
      p += n;
    } else events.push({ tick, status, key: bytes[p++], velocity: bytes[p++] });
  }
  assert.ok(ended, 'an end of track');
  return { ppq, tempo, name, events };
}

// three notes at 120 beats per minute: a quarter note is 0.5 s, 480 ticks
const notes = [{ start: 0, end: 0.5, midi: 60 }, { start: 0.5, end: 1, midi: 64, velocity: 40 }, { start: 1.25, end: 3, midi: 67 }];
const f = read(midiFile(notes, { bpm: 120, name: 'Voix é' }));
assert.equal(f.ppq, 480);
assert.equal(f.tempo, 500000);
assert.equal(f.name, 'Voix é');
assert.deepEqual(f.events, [
  { tick: 0, status: 0x90, key: 60, velocity: 96 },
  { tick: 480, status: 0x80, key: 60, velocity: 0 }, // the note that ends before the one that starts on its tick
  { tick: 480, status: 0x90, key: 64, velocity: 40 },
  { tick: 960, status: 0x80, key: 64, velocity: 0 },
  { tick: 1200, status: 0x90, key: 67, velocity: 96 },
  { tick: 2880, status: 0x80, key: 67, velocity: 0 }, // a delta of 1680 ticks: two bytes
]);

// another tempo: the same seconds, other ticks; the seconds come back from ticks × tempo / ppq
const g = read(midiFile(notes, { bpm: 93.7 }));
assert.equal(g.tempo, Math.round(60e6 / 93.7));
assert.equal(g.name, '');
const secs = g.events.map((e) => (e.tick * g.tempo) / g.ppq / 1e6);
for (const [i, want] of [0, 0.5, 0.5, 1, 1.25, 3].entries()) assert.ok(Math.abs(secs[i] - want) < 0.001, `event ${i}: ${secs[i]} s`);

// a long gap (a delta of three bytes), a fractional pitch rounded, a note shorter than a tick given one
const h = read(midiFile([{ start: 100, end: 100.0001, midi: 68.6 }]));
assert.deepEqual(h.events, [{ tick: 96000, status: 0x90, key: 69, velocity: 96 }, { tick: 96001, status: 0x80, key: 69, velocity: 0 }]);

// left out: a key outside 0 … 127, a note that does not end after it starts; none at all is still a file
assert.equal(read(midiFile([{ start: 0, end: 1, midi: 130 }, { start: 2, end: 1, midi: 60 }, { start: 1, end: 1, midi: 60 }, { start: 0, end: 1, midi: NaN }])).events.length, 0);
assert.equal(read(midiFile([])).tempo, 500000);

console.log('midi ok: header, tempo, names, keys and times, order on a tick, deltas of one to three bytes, what is left out');
