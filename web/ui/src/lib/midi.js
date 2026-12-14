// midi.js — notes written as a Standard MIDI File (format 0: one track), what the Export menu's "Notes as MIDI"
// saves from the notes pYIN finds. Pure: bytes out of a list of notes, read back by web/test_midi.mjs.

const PPQ = 480; // ticks per quarter note

// a number as a MIDI variable-length quantity: 7 bits a byte, the high bit set on all but the last
function vlq(n) {
  const out = [n & 0x7f];
  for (n >>>= 7; n > 0; n >>>= 7) out.unshift((n & 0x7f) | 0x80);
  return out;
}

// notes: [{ start, end (seconds), midi (0 … 127), velocity? (1 … 127; 96) }] → Uint8Array of a .mid file at `bpm`
// beats per minute (the tempo the times are written against: any player gives the seconds back), named `name`.
// A note is at least a tick long; of two events on one tick, the note that ends comes first.
export function midiFile(notes, { bpm = 120, name = '' } = {}) {
  const tempo = Math.max(1, Math.min(0xffffff, Math.round(60e6 / bpm))); // microseconds per quarter note
  const tick = (s) => Math.max(0, Math.round((s * 1e6 * PPQ) / tempo));
  const events = [];
  for (const n of notes) {
    const key = Math.round(n.midi);
    if (!(key >= 0 && key <= 127) || !(n.end > n.start)) continue;
    const on = tick(n.start), off = Math.max(on + 1, tick(n.end));
    events.push({ at: on, order: 1, bytes: [0x90, key, Math.max(1, Math.min(127, Math.round(n.velocity ?? 96)))] });
    events.push({ at: off, order: 0, bytes: [0x80, key, 0] });
  }
  events.sort((a, b) => a.at - b.at || a.order - b.order);
  const text = [...new TextEncoder().encode(name)].slice(0, 127);
  const track = [];
  if (text.length) track.push(0, 0xff, 0x03, text.length, ...text); // the track's name
  track.push(0, 0xff, 0x51, 3, tempo >>> 16, (tempo >>> 8) & 0xff, tempo & 0xff);
  let at = 0;
  for (const e of events) { track.push(...vlq(e.at - at), ...e.bytes); at = e.at; }
  track.push(0, 0xff, 0x2f, 0); // end of track
  const u32 = (n) => [n >>> 24, (n >>> 16) & 0xff, (n >>> 8) & 0xff, n & 0xff];
  return new Uint8Array([
    0x4d, 0x54, 0x68, 0x64, ...u32(6), 0, 0, 0, 1, PPQ >>> 8, PPQ & 0xff, // MThd: format 0, one track, the division
    0x4d, 0x54, 0x72, 0x6b, ...u32(track.length), ...track, // MTrk
  ]);
}
