// recorder-worklet.js — AudioWorkletProcessor that captures the microphone as raw PCM: blocks of 4096 frames per
// channel are posted to the page with their peak (for the live meter and waveform), until it is told to stop; the
// last partial block is sent then.

class Recorder extends AudioWorkletProcessor {
  constructor() {
    super();
    this.size = 4096;
    this.buf = null;
    this.n = 0;
    this.on = true;
    this.port.onmessage = (e) => {
      if (e.data.type === 'stop') {
        this.flush();
        this.on = false;
        this.port.postMessage({ type: 'stopped' });
      }
    };
  }

  flush() {
    if (!this.buf || !this.n) return;
    const chans = this.buf.map((c) => c.slice(0, this.n));
    let peak = 0;
    for (const c of chans) for (const v of c) peak = Math.max(peak, Math.abs(v));
    this.port.postMessage({ type: 'block', chans, peak }, chans.map((c) => c.buffer));
    this.n = 0;
  }

  process(inputs) {
    const input = inputs[0];
    if (!this.on) return false;
    if (!input || !input.length) return true;
    if (!this.buf || this.buf.length !== input.length) {
      this.buf = input.map(() => new Float32Array(this.size));
      this.n = 0;
    }
    const len = input[0].length;
    let i = 0;
    while (i < len) {
      const k = Math.min(len - i, this.size - this.n);
      for (let c = 0; c < input.length; c++) this.buf[c].set(input[c].subarray(i, i + k), this.n);
      this.n += k;
      i += k;
      if (this.n === this.size) this.flush();
    }
    return true;
  }
}

registerProcessor('recorder', Recorder);
