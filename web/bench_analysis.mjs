// bench_analysis.mjs — what the analyses cost, on the real .wasm under Node: each time-frequency method on a tile of
// the size of a screen (1200 columns, 400 rows), the Welch spectrum, a demodulation and an EMD, the median of a few
// runs in ms. Compares builds: node web/bench_analysis.mjs [dir of analysis.wasm …] (default: the release build);
// with two or more, the last column is the first build's time over the last one's. `just analysis-bench`.
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { instantiate, Analysis } from './ui/public/wasm-api.js';

const here = dirname(fileURLToPath(import.meta.url));
const dirs = process.argv.slice(2);
if (!dirs.length) dirs.push(resolve(here, '../target/wasm32-unknown-unknown/release'));

const rate = 44100, COLS = 1200, ROWS = 400;
// a busy signal: two chirps, a tone and noise (seeded)
let seed = 1;
const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32) - 0.5;
const sig = (n) => Float32Array.from({ length: n }, (_, i) => {
  const t = i / rate;
  return 0.3 * Math.sin(2 * Math.PI * (500 + 400 * t) * t) + 0.3 * Math.sin(2 * Math.PI * (4000 - 300 * t) * t) + 0.2 * Math.sin(2 * Math.PI * 1000 * t) + 0.1 * rnd();
});

const median = (v) => v.sort((a, b) => a - b)[v.length >> 1];
function time(f, runs = 5) {
  f(); // warm up (the plans cached, the code compiled)
  const ms = [];
  for (let k = 0; k < runs; k++) { const t0 = performance.now(); f(); ms.push(performance.now() - t0); }
  return median(ms);
}

// [name, method, p, len, columns]: the heavy ones on fewer columns, as the viewer's budget would make them
const TILES = [
  ['Spectrogram 2048', 0, 0, 2048, COLS], ['Reassigned 2048', 1, 0, 2048, COLS], ['Synchrosqueezed STFT 2048', 3, 0, 2048, COLS],
  ['Scalogram (Morlet) 4096', 4, 6, 4096, COLS], ['Synchrosqueezed CWT 4096', 5, 6, 4096, 300],
  ['Pseudo Wigner-Ville 1024', 6, 0, 1024, COLS], ['Smoothed pseudo WV 1024', 7, 128, 1024, 300], ['Choi-Williams 512', 13, 1, 512, 150],
];

function bench(dir) {
  return instantiate(readFileSync(resolve(dir, 'analysis.wasm'))).then((inst) => {
    const A = new Analysis(inst), out = [];
    for (const [name, method, p, len, cols] of TILES) {
      const seg = A.segment(method, p, len), frames = sig(cols * seg);
      out.push([`${name} · ${cols} col`, time(() => A.tile(frames, cols, len, { t0: 0, t1: cols * 512, rate, height: ROWS, method, p }))]);
    }
    const x = sig(rate * 30);
    out.push(['Welch spectrum 8192 · 30 s', time(() => A.spectrum(x, 8192, 0, 4096))]);
    const y = sig(1 << 18);
    out.push(['Instantaneous (Hilbert, band) · 262144', time(() => A.inst(y, { method: 0, lo: 0.01, hi: 0.1, bins: COLS }))]);
    out.push(['Instantaneous (Teager-Kaiser) · 262144', time(() => A.inst(y, { method: 1, bins: COLS }))]);
    const z = sig(rate);
    out.push(['EMD · 1 s', time(() => A.emd(z, { kind: 0, sift: 1, k: 10 }), 3)]);
    out.push(['pYIN · 5 s', time(() => A.pyin(sig(rate * 5), rate, { fmin: 65.41, fmax: 2093, frame: 2048, hop: 512, minNote: 5 }), 3)]);
    return out;
  });
}

const all = [];
for (const d of dirs) all.push(await bench(d));
const pad = (s, n) => String(s).padEnd(n);
console.log(pad('', 44) + dirs.map((d, i) => pad(`build ${i + 1} (ms)`, 16)).join('') + (dirs.length > 1 ? 'gain' : ''));
all[0].forEach(([name], r) => {
  const ms = all.map((b) => b[r][1]);
  console.log(pad(name, 44) + ms.map((v) => pad(v.toFixed(1), 16)).join('') + (ms.length > 1 ? `×${(ms[0] / ms[ms.length - 1]).toFixed(2)}` : ''));
});
dirs.forEach((d, i) => console.log(`build ${i + 1}: ${d}`));
