// analysis-worker.js — one of the analysis threads: its own instance of analysis.wasm (compiled once by the page,
// which starts a few of these the first time a view needs one), given jobs by the engine worker through a
// MessagePort: { id, method, args } → the Analysis method of that name (wasm-api.js) → { id, ok, value, ms }. The
// audio stays in the engine worker, which sends only the samples a job needs; here nothing is kept between jobs.
import { instantiate, Analysis } from './wasm-api.js';

let module = null, an = null;
async function analysis() {
  if (an?.a.broken) an = null; // after a panic a fresh instance takes over (the analysis keeps no state)
  return (an ??= new Analysis(await instantiate(module)));
}

// the buffers of a result (a typed array, or an object holding some), handed over rather than copied
function buffers(v) {
  if (ArrayBuffer.isView(v)) return [v.buffer];
  if (!v || typeof v !== 'object') return [];
  return [...new Set(Object.values(v).filter(ArrayBuffer.isView).map((x) => x.buffer))];
}

async function job(port, { id, method, args }) {
  try {
    const A = await analysis();
    const t0 = performance.now();
    const value = A[method](...args);
    const ms = performance.now() - t0;
    // a property set on a typed array (the spectrum's `frames`) does not cross a postMessage: sent beside it
    const frames = ArrayBuffer.isView(value) ? value.frames : undefined;
    port.postMessage({ id, ok: true, value, ms, frames }, buffers(value));
  } catch (err) {
    port.postMessage({ id, ok: false, error: String(err?.message ?? err) });
  }
}

self.onmessage = (e) => {
  if (e.data.type !== 'init') return;
  module = e.data.module;
  const port = e.data.port;
  port.onmessage = (ev) => job(port, ev.data);
};
