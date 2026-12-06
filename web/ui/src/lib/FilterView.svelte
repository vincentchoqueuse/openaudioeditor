<!-- FilterView.svelte — the frequency response of a filtering effect, at the top of its card in the Processing stack
     (as OASynth's EQ view): the gain over a log axis 20 Hz .. 20 kHz, computed as the engine filters (eqcurve.js;
     checked against the engine by web/test_eq_curve.mjs), each band's own curve faint in its colour under the whole
     one, and a point per band. Equalizer: drag a point (sideways its frequency, up and down its gain), the wheel
     over the peak sets its width (Q), a double-click puts its gain back to 0 dB. Low cut / high cut: drag the point
     sideways (its −3 dB frequency). Band pass / band stop: drag the centre sideways, the wheel over it narrows or
     widens the band. Dimmed while the effect is off. -->
<script>
  import { bands, bandDb, totalDb } from './eqcurve.js';
  import { fmtFreqTick as fmt } from './freqscale.js';
  import { fmtFreq } from './timefmt.js';

  // id: the effect's; values: its settings by id; params: the catalog's (their bounds); set(id, value)
  let { id, values, params, rate, on = true, set } = $props();

  const eq = $derived(id === 'eq');
  const W = 360, H = 150, PX = 28, PY = 10, F0 = 20, F1 = 20000;
  const TOP = $derived(eq ? 18 : 6), BOT = $derived(eq ? -18 : -42);
  const GRID = $derived(eq ? [-12, -6, 0, 6, 12] : [-36, -24, -12, 0]);
  const bs = $derived(bands(id, values, rate));
  const COLORS = ['#e09422', '#22a67a', '#3b8fd9'];
  const band = $derived(id === 'bandpass' || id === 'bandstop');
  const NAMES = $derived(eq ? ['Low shelf', 'Mid peak', 'High shelf'] : [{ highpass: 'Low cut', lowpass: 'High cut', bandpass: 'Band pass', bandstop: 'Band stop' }[id]]);
  // each band's settings: [frequency, gain, what the wheel changes (Q, or a band's width)]
  const KEYS = $derived(eq ? [['low_freq', 'low_gain', null], ['mid_freq', 'mid_gain', 'mid_q'], ['high_freq', 'high_gain', null]] : [['freq', null, band ? 'width' : null]]);

  const X = (f) => PX + ((W - 2 * PX) * Math.log(f / F0)) / Math.log(F1 / F0);
  const F = (x) => F0 * Math.pow(F1 / F0, (x - PX) / (W - 2 * PX));
  const Y = (db) => PY + ((TOP - Math.max(BOT, Math.min(TOP, db))) / (TOP - BOT)) * (H - 2 * PY);
  const curve = (fn) => {
    let d = '';
    for (let i = 0; i <= 240; i++) {
      const f = F0 * Math.pow(F1 / F0, i / 240);
      if (f >= rate / 2) break;
      d += `${d ? 'L' : 'M'}${X(f).toFixed(1)},${Y(fn(f)).toFixed(1)}`;
    }
    return d;
  };
  const whole = $derived(curve((f) => totalDb(bs, f, rate)));
  const each = $derived(eq ? bs.map((b) => (b.sections.length ? curve((f) => bandDb(b, f, rate)) : null)) : []);
  // where a band's point sits: an EQ band at its gain, a cut at its −3 dB, a band's centre at 0 dB (or its bottom, stopped)
  const pointDb = (b) => (eq ? b.gain : id === 'bandpass' ? 0 : id === 'bandstop' ? BOT : -3);

  let svg = $state(), drag = null;
  const P = (n) => params.find((q) => q.id === n);
  const put = (n, v) => {
    const q = P(n);
    if (!q) return;
    const step = q.step || 0.01, w = Math.min(q.max, Math.max(q.min, Math.round(v / step) * step));
    if (w !== values[n]) set(n, +w.toFixed(4));
  };
  function down(e, k) {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = k;
  }
  function move(e) {
    if (drag === null) return;
    const r = svg.getBoundingClientRect(), x = ((e.clientX - r.left) / r.width) * W, y = ((e.clientY - r.top) / r.height) * H;
    const [fk, gk] = KEYS[drag];
    put(fk, F(x));
    if (gk) put(gk, TOP - ((y - PY) / (H - 2 * PY)) * (TOP - BOT));
  }
  function wheel(e, k) {
    const qk = KEYS[k][2];
    if (!qk) return;
    e.preventDefault();
    // up: narrower (a peak's Q up, a band's width down)
    put(qk, values[qk] * Math.pow(1.1, (e.deltaY < 0 ? 1 : -1) * (band ? -1 : 1)));
  }
</script>

<svg bind:this={svg} class="fv" class:off={!on} viewBox="0 0 {W} {H}" role="img" aria-label="Frequency response"
     onpointermove={move} onpointerup={() => (drag = null)} onpointercancel={() => (drag = null)}>
  {#each GRID as db}<line class:zero={db === 0} x1={PX} x2={W - PX} y1={Y(db)} y2={Y(db)} /><text class="ax" x={PX - 4} y={Y(db) + 3} text-anchor="end">{db > 0 ? '+' : ''}{db}</text>{/each}
  {#each [50, 100, 200, 500, 1000, 2000, 5000, 10000] as f}<line class="v" x1={X(f)} x2={X(f)} y1={PY} y2={H - PY} /><text class="ax" x={X(f)} y={H - 1} text-anchor="middle">{fmt(f)}</text>{/each}
  {#if rate / 2 < F1}<rect class="nyq" x={X(rate / 2)} y={PY} width={W - PX - X(rate / 2)} height={H - 2 * PY}><title>Above half the sample rate</title></rect>{/if}
  {#each each as d, k}{#if d}<path class="band" d={d} style="stroke:{COLORS[k]}" />{/if}{/each}
  <path class="whole" d={whole} />
  {#each bs as b, k}
    {@const flat = eq && b.gain === 0}
    <circle class="pt" class:flat cx={X(Math.min(F1, Math.max(F0, b.freq)))} cy={Y(pointDb(b))} r="6" style="--c:{COLORS[eq ? k : 2]}"
            role="slider" tabindex="0" aria-label={NAMES[k]} aria-valuenow={eq ? b.gain : b.freq}
            aria-valuetext={eq ? `${fmtFreq(b.freq)}, ${b.gain.toFixed(1)} dB` : fmtFreq(b.freq)}
            onpointerdown={(e) => down(e, k)} onwheel={(e) => wheel(e, k)} ondblclick={() => KEYS[k][1] && put(KEYS[k][1], 0)}>
      <title>{NAMES[k]}: {fmtFreq(b.freq)}{eq ? `, ${b.gain > 0 ? '+' : ''}${b.gain.toFixed(1)} dB` : band ? `, ${fmtFreq(b.lo)} – ${fmtFreq(b.hi)} at −3 dB` : ' (−3 dB)'}{KEYS[k][2] ? (band ? `, ${values.width.toFixed(2)} oct (wheel)` : `, Q ${b.q.toFixed(2)} (wheel)`) : ''} · drag it{eq ? ', double-click: 0 dB' : ''}</title>
    </circle>
  {/each}
</svg>

<style>
  .fv { display: block; width: 100%; height: auto; margin: 2px 0 8px; touch-action: none; user-select: none; }
  line { stroke: var(--line); stroke-width: 1; }
  line.zero { stroke: var(--muted); opacity: .5; }
  line.v { opacity: .6; }
  .ax { fill: var(--muted); font: 9.5px var(--mono); }
  .nyq { fill: var(--faint); }
  .band { fill: none; stroke-width: 1; opacity: .5; }
  .whole { fill: none; stroke: var(--text); stroke-width: 1.8; }
  .pt { fill: var(--c); stroke: var(--surface); stroke-width: 2; cursor: grab; }
  .pt:active { cursor: grabbing; }
  .pt.flat { fill: var(--surface); stroke: var(--c); }
  .pt:focus-visible { outline: none; stroke: var(--text); }
  .off .whole, .off .band, .off .pt { opacity: .3; }
</style>
