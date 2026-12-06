// player-worklet.js — AudioWorkletProcessor that plays what the engine worker renders: stereo blocks arrive on a
// MessagePort straight from the worker and are queued; each block played is reported back ('consumed') so the
// worker keeps about half a second ahead. A block marked `replace` (the sound changed: an effect, an edit) takes the
// place of everything queued, the old sound crossfaded into the new over FADE frames. The page hears the playhead
// ('pos', about 30 times a second, with the context time of its frame, so the page can interpolate it) and the end.

const FADE = 256;

class Player extends AudioWorkletProcessor {
  constructor() {
    super();
    this.queue = []; // { at, l, r, off }
    this.fade = null; // { queue, done }: the sound being replaced, fading out
    this.worker = null;
    this.ending = false;
    this.playing = false;
    this.tick = 0;
    this.port.onmessage = (e) => {
      if (e.data.type === 'port') {
        this.worker = e.data.port;
        this.worker.onmessage = (ev) => this.fromWorker(ev.data);
      }
    };
  }

  fromWorker(m) {
    if (m.type === 'chunk') {
      if (m.replace) {
        this.fade = this.queue.length ? { queue: this.queue, done: 0 } : null;
        this.queue = [];
      }
      this.queue.push({ at: m.at, l: m.l, r: m.r, off: 0 });
      this.playing = true;
      this.ending = false;
    } else if (m.type === 'flush') {
      this.queue = [];
      this.fade = null;
      this.playing = false;
      this.ending = false;
    } else if (m.type === 'end') {
      this.ending = true;
    }
  }

  process(_inputs, outputs) {
    const [L, R] = outputs[0];
    let i = 0;
    while (i < L.length && this.queue.length) {
      const c = this.queue[0];
      const n = Math.min(L.length - i, c.l.length - c.off);
      L.set(c.l.subarray(c.off, c.off + n), i);
      R?.set(c.r.subarray(c.off, c.off + n), i);
      c.off += n;
      i += n;
      if (c.off >= c.l.length) {
        this.queue.shift();
        this.worker?.postMessage({ type: 'consumed', frames: c.l.length });
      }
    }
    if (i < L.length) { L.fill(0, i); R?.fill(0, i); }
    if (this.fade) this.crossfade(L, R ?? L);
    if (this.playing) {
      const head = this.queue[0];
      // the frame at the start of this quantum, and when it plays (context time): the page interpolates between
      if (head && ++this.tick % 12 === 0) this.port.postMessage({ type: 'pos', frame: head.at + head.off - L.length, t: currentTime });
      if (!head && this.ending) {
        this.playing = false;
        this.ending = false;
        this.port.postMessage({ type: 'ended' });
      }
    }
    return true;
  }
}

// the old sound, read on from where it was, mixed in with a falling gain over what is left of FADE frames
Player.prototype.crossfade = function (L, R) {
  const f = this.fade;
  for (let i = 0; i < L.length && f.done < FADE; i++, f.done++) {
    let c = f.queue[0];
    while (c && c.off >= c.l.length) { f.queue.shift(); c = f.queue[0]; }
    if (!c) { f.done = FADE; break; }
    const g = 1 - f.done / FADE; // old: 1 → 0, new: 0 → 1
    L[i] = L[i] * (1 - g) + c.l[c.off] * g;
    if (R !== L) R[i] = R[i] * (1 - g) + c.r[c.off] * g;
    c.off++;
  }
  if (f.done >= FADE) this.fade = null;
};

registerProcessor('player', Player);
