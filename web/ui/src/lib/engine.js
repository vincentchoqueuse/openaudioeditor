// engine.js — the page's side of the audio: compiles editor.wasm once and hands it to the engine worker (typed
// requests with promises, a timeout on start so a crash never hangs the page), runs the AudioContext at the open
// file's sample rate (rebuilt when another rate is needed) with the player worklet → Out meter → listening volume →
// speakers, decodes compressed files with decodeAudioData, and records the microphone or the system's sound through
// the recorder worklet. The analyses have threads of their own (analysis-worker.js): at the first view that needs
// one, analysis.wasm is compiled once and a few workers are started, each joined to the engine worker by a port.

// the requests that need analysis.wasm
const ANALYSES = new Set(['tile', 'modes', 'inst', 'spectrum', 'cepstrum', 'subspace', 'beats', 'notes']);
// how many analysis threads: the cores less two (the page, the engine and the sound keep theirs), 1 to 4
const THREADS = Math.max(1, Math.min(4, (globalThis.navigator?.hardwareConcurrency || 4) - 2));

// a video, by its type, else its extension: only its sound is read
export const isVideo = (file) => (file.type ? file.type.startsWith('video/') : /\.(mp4|m4v|mov|mkv|webm|avi|mpe?g|3gp|ogv|wmv)$/i.test(file.name));

export class Engine {
  constructor() {
    this.worker = null;
    this.ctx = null;
    this.player = null;
    this.analyser = null;
    this.volume = null;
    this.catalog = null;
    this.pending = new Map();
    this.side = new Set(); // what the page itself is doing for a while (a file read and decoded)
    this.next = 1;
    this.listeners = {};
    this.gainDb = 0;
  }

  on(type, fn) {
    (this.listeners[type] ||= []).push(fn);
    return () => { this.listeners[type] = this.listeners[type].filter((g) => g !== fn); };
  }
  emit(type, data) { (this.listeners[type] || []).forEach((f) => f(data)); }

  async start() {
    const module = await WebAssembly.compileStreaming(fetch('editor.wasm'));
    this.worker = new Worker('engine-worker.js', { type: 'module' });
    const ready = await new Promise((res, rej) => {
      const timer = setTimeout(() => rej(new Error('the audio engine did not start (timeout)')), 15000);
      this.worker.onerror = (e) => { clearTimeout(timer); rej(new Error(e.message || 'the engine worker failed to load')); };
      this.worker.onmessage = (e) => {
        if (e.data.type === 'ready') { clearTimeout(timer); res(e.data); }
        else if (e.data.type === 'error') { clearTimeout(timer); rej(new Error(e.data.message)); }
      };
      this.worker.postMessage({ type: 'init', module });
    });
    this.worker.onmessage = (e) => (e.data.type === 'store' ? this.emit('store', e.data) : this.reply(e.data));
    this.catalog = ready.catalog;
    performance.mark('oae:engine');
  }

  reply({ id, ok, value, error }) {
    const p = this.pending.get(id);
    if (!p) return;
    this.pending.delete(id);
    this.emit('busy', this.inFlight());
    if (ok) p.res(value); else p.rej(new Error(error));
  }

  // one request to the worker; `transfer`: buffers handed over
  call(op, args = [], transfer = []) {
    const id = this.next++;
    return new Promise((res, rej) => {
      this.pending.set(id, { res, rej, op, t0: performance.now() });
      const send = () => this.worker.postMessage({ id, op, args }, transfer);
      if (ANALYSES.has(op)) this.analyses().then(send); else send();
      this.emit('busy', this.inFlight());
    });
  }

  // the analysis threads, started once: analysis.wasm compiled here and given to each, and to the engine worker
  // with a port to each of them. If that fails the engine worker loads it itself and analyses there, as one thread.
  analyses() {
    return (this.analysing ??= (async () => {
      try {
        const module = await WebAssembly.compileStreaming(fetch('analysis.wasm'));
        const ports = [];
        this.threads = Array.from({ length: THREADS }, () => {
          const w = new Worker('analysis-worker.js', { type: 'module' }), ch = new MessageChannel();
          w.postMessage({ type: 'init', module, port: ch.port1 }, [ch.port1]);
          ports.push(ch.port2);
          return w;
        });
        this.worker.postMessage({ type: 'analysis', module, ports }, ports);
      } catch { /* the engine worker's own way */ }
    })());
  }

  // what the worker is doing: the requests not answered yet, { op, t0 } (one at a time is done, in order)
  inFlight() { return [...this.pending.values(), ...this.side].map(({ op, t0 }) => ({ op, t0 })); }
  // work done on the page's side, said as the engine's own requests are (the `busy` event)
  async during(op, fn) {
    const t = { op, t0: performance.now() };
    this.side.add(t);
    this.emit('busy', this.inFlight());
    try { return await fn(); } finally { this.side.delete(t); this.emit('busy', this.inFlight()); }
  }

  // the AudioContext at `rate` (the open file's), its player and the output chain; rebuilt when the rate changes.
  // The browsers play 8 to 192 kHz: data sampled slower or faster (a 250 Hz ECG, a 1 MHz probe) is played
  // at the nearest of those, so faster or slower than it was taken (the session says by how much)
  // One at a time, in the order asked. Showing a sound never waits for it (`prepare`): only playing, recording and
  // decoding do (in Safari a context made before any click can take seconds, and closing one may never answer).
  ensureRate(rate) {
    return (this.contexts = (this.contexts ?? Promise.resolve()).catch(() => {}).then(() => this.makeContext(rate)));
  }
  prepare(rate) { this.ensureRate(rate).catch(() => {}); }
  // the context there is, once the one being made is there; made at 48 kHz when none was asked yet
  async context() {
    await this.contexts?.catch(() => {});
    if (!this.ctx) await this.ensureRate(48000);
    return this.ctx;
  }
  async makeContext(rate) {
    const want = Math.min(192000, Math.max(8000, Math.round(rate)));
    if (this.ctx && this.ctx.sampleRate === want) return;
    if (this.ctx) { this.call('stop'); this.ctx.close().catch(() => {}); this.ctx = null; }
    let ctx;
    try { ctx = new AudioContext({ sampleRate: want, latencyHint: 'interactive' }); } catch { ctx = new AudioContext({ latencyHint: 'interactive' }); }
    await ctx.audioWorklet.addModule('player-worklet.js');
    await ctx.audioWorklet.addModule('recorder-worklet.js');
    const player = new AudioWorkletNode(ctx, 'player', { numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [2] });
    const ch = new MessageChannel();
    player.port.postMessage({ type: 'port', port: ch.port1 }, [ch.port1]);
    this.worker.postMessage({ type: 'player', port: ch.port2 }, [ch.port2]);
    player.port.onmessage = (e) => {
      if (e.data.type === 'pos') this.anchor = { frame: e.data.frame, t: e.data.t };
      this.emit(e.data.type, e.data); // 'pos', 'ended'
    };
    this.analyser = ctx.createAnalyser();
    this.analyser.fftSize = 2048;
    this.volume = ctx.createGain();
    this.volume.gain.value = 10 ** (this.gainDb / 20);
    player.connect(this.analyser).connect(this.volume).connect(ctx.destination);
    this.ctx = ctx;
    this.player = player;
    this.emit('context', ctx);
  }

  setVolume(db) {
    this.gainDb = db;
    if (this.volume) this.volume.gain.value = db <= -60 ? 0 : 10 ** (db / 20);
  }

  async play(pid, rate, from, to, loop = false) {
    await this.ensureRate(rate);
    this.anchor = null;
    if (this.ctx.state !== 'running') await this.ctx.resume();
    return this.call('play', [pid, from, to, loop]);
  }
  stop() { this.anchor = null; return this.call('stop'); }

  // the frame being heard now: the worklet's last report (a frame and the context time it plays at) carried to the
  // time the speakers are at (getOutputTimestamp: after the output's latency, Bluetooth included). null before the
  // first report.
  heardFrame() {
    const ctx = this.ctx, a = this.anchor;
    if (!ctx || !a) return null;
    const ts = ctx.getOutputTimestamp?.();
    const t = ts && ts.contextTime > 0 && ts.performanceTime > 0
      ? ts.contextTime + (performance.now() - ts.performanceTime) / 1000
      : ctx.currentTime - (ctx.outputLatency || 0) - (ctx.baseLatency || 0);
    return a.frame + (t - a.t) * ctx.sampleRate;
  }

  // a file → { pid, length, rate, channels, … }: WAV parsed in Rust (native rate), anything else decoded by the browser.
  // A video is decoded the same way: the browser reads its sound and leaves the image. What cannot be opened says
  // why: a file past what the browser reads at once (about 2 GB), a video with no sound, a format it does not know.
  async open(file) {
    const video = isVideo(file);
    const buf = await this.during(video ? 'video' : 'decode', async () => {
      let bytes;
      try { bytes = await file.arrayBuffer(); } catch {
        throw new Error(file.size > 2 ** 30 ? `${file.name} is ${(file.size / 2 ** 30).toFixed(1)} GB: more than this browser reads at once` : `${file.name} could not be read`);
      }
      const head = new Uint8Array(bytes, 0, Math.min(12, bytes.byteLength));
      const isWav = String.fromCharCode(...head.subarray(0, 4)) === 'RIFF' && String.fromCharCode(...head.subarray(8, 12)) === 'WAVE';
      if (isWav) {
        try { return { info: await this.call('openWav', [bytes], [bytes]) }; } catch (e) { if (!/unsupported/.test(e.message)) throw e; }
        bytes = await file.arrayBuffer();
      }
      const ctx = await this.context();
      try { return await ctx.decodeAudioData(bytes); } catch {
        throw new Error(video ? `${file.name}: no sound this browser can read in this video` : `${file.name}: not a sound this browser can read`);
      }
    });
    if (buf.info) return buf.info;
    const chans = Array.from({ length: buf.numberOfChannels }, (_, c) => buf.getChannelData(c).slice());
    return this.call('openPcm', [buf.sampleRate, chans], chans.map((c) => c.buffer));
  }

  // the microphones (id, label); their labels once the page has been allowed to record
  async microphones() {
    const all = await navigator.mediaDevices?.enumerateDevices?.() ?? [];
    return all.filter((d) => d.kind === 'audioinput' && d.deviceId !== 'default' && d.deviceId !== 'communications')
      .map((d, i) => ({ id: d.deviceId, label: d.label || `Microphone ${i + 1}` }));
  }

  // a recording, raw: onblock({chans, peak}) for each block; returns { label, stop() → Promise<{rate, chans}> }.
  // source 'mic': the microphone `device` (its id; '' the default). source 'system': what the computer plays, through
  // a screen or tab share (getDisplayMedia, Chrome and Edge: the person picks the screen or a tab and its audio;
  // the image is not used); onend() when the share is stopped from the browser.
  async record(onblock, { source = 'mic', device = '', onend = null } = {}) {
    await this.context();
    if (this.ctx.state !== 'running') await this.ctx.resume();
    const raw = { echoCancellation: false, noiseSuppression: false, autoGainControl: false };
    const stream = source === 'system'
      ? await navigator.mediaDevices.getDisplayMedia({ video: true, audio: { ...raw, suppressLocalAudioPlayback: false }, systemAudio: 'include', selfBrowserSurface: 'exclude', surfaceSwitching: 'exclude' })
      : await navigator.mediaDevices.getUserMedia({ audio: { ...raw, ...(device ? { deviceId: { exact: device } } : {}) } });
    const track = stream.getAudioTracks()[0];
    if (!track) {
      stream.getTracks().forEach((t) => t.stop());
      throw new Error('No sound shared: pick the screen or a tab and tick “Share audio”');
    }
    if (onend) track.addEventListener('ended', onend);
    const ctx = this.ctx;
    const src = ctx.createMediaStreamSource(stream);
    const rec = new AudioWorkletNode(ctx, 'recorder', { numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [1] });
    const mute = ctx.createGain();
    mute.gain.value = 0;
    src.connect(rec).connect(mute).connect(ctx.destination); // keeps the recorder pulled
    const blocks = [];
    let done;
    rec.port.onmessage = (e) => {
      if (e.data.type === 'block') { blocks.push(e.data.chans); onblock?.(e.data); }
      else if (e.data.type === 'stopped') done?.();
    };
    const label = source === 'system' ? 'the system sound' : track.label || 'the microphone';
    return {
      label,
      stop: async () => {
        await new Promise((res) => { done = res; rec.port.postMessage({ type: 'stop' }); });
        stream.getTracks().forEach((t) => t.stop());
        src.disconnect(); rec.disconnect(); mute.disconnect();
        const nch = blocks[0]?.length ?? 1;
        const frames = blocks.reduce((n, b) => n + b[0].length, 0);
        const chans = Array.from({ length: nch }, () => new Float32Array(frames));
        let at = 0;
        for (const b of blocks) { for (let c = 0; c < nch; c++) chans[c].set(b[c], at); at += b[0].length; }
        return { rate: ctx.sampleRate, chans };
      },
    };
  }
}
