<!-- DynamicsView.svelte — the static curve of a level effect, at the top of its card in the Processing stack (as
     FilterView for the filters): the output level against the input level, both in dBFS, over the diagonal of a sound
     left as it is (dyncurve.js, the engine's formulas; checked by web/test_dyn_curve.mjs). Compressor: the point at
     the threshold is dragged sideways (the wheel over it sets the knee, shaded), the point at full scale up and down
     (the ratio; a double-click puts it back). Limiter: the point at the ceiling is dragged. The times (attack,
     release) are not drawn: the curve is where the level settles. Dimmed while the effect is off. -->
<script>
  import { outDb, ratioFor } from './dyncurve.js';

  // id: the effect's; values: its settings by id; params: the catalog's (their bounds); set(id, value)
  let { id, values, params, on = true, set } = $props();

  const comp = $derived(id === 'compressor');
  const W = 360, H = 190, PX = 28, PR = 10, PT = 8, PB = 16, LO = -60, HI = 0;
  const GRID = [-48, -36, -24, -12, 0];
  const X = (db) => PX + ((Math.max(LO, Math.min(HI, db)) - LO) / (HI - LO)) * (W - PX - PR);
  const Y = (db) => PT + ((HI - Math.max(LO, Math.min(HI, db))) / (HI - LO)) * (H - PT - PB);
  const IN = (x) => LO + ((x - PX) / (W - PX - PR)) * (HI - LO);
  const OUT = (y) => HI - ((y - PT) / (H - PT - PB)) * (HI - LO);
  const curve = $derived.by(() => {
    let d = '';
    for (let i = 0; i <= 240; i++) {
      const l = LO + ((HI - LO) * i) / 240;
      d += `${d ? 'L' : 'M'}${X(l).toFixed(1)},${Y(outDb(id, values, l)).toFixed(1)}`;
    }
    return d;
  });
  const at = $derived(comp ? values.threshold : values.ceiling); // where the curve bends
  const full = $derived(outDb(id, values, 0)); // what a full-scale input comes out at
  const dB = (v) => `${v > 0 ? '+' : ''}${(+v.toFixed(1)).toString().replace('-', '−')}`;

  let svg = $state(), drag = null;
  const P = (n) => params.find((q) => q.id === n);
  const put = (n, v) => {
    const q = P(n);
    if (!q || v === null || Number.isNaN(v)) return;
    const step = q.step || 0.01, w = Math.min(q.max, Math.max(q.min, Math.round(v / step) * step));
    if (w !== values[n]) set(n, +w.toFixed(4));
  };
  function down(e, what) {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = what;
  }
  function move(e) {
    if (!drag) return;
    const r = svg.getBoundingClientRect(), x = ((e.clientX - r.left) / r.width) * W, y = ((e.clientY - r.top) / r.height) * H;
    if (drag === 'at') put(comp ? 'threshold' : 'ceiling', IN(x));
    else put('ratio', ratioFor(values, OUT(y)));
  }
  function wheel(e) {
    if (!comp) return;
    e.preventDefault();
    put('knee', values.knee + (e.deltaY < 0 ? 1 : -1));
  }
</script>

<svg bind:this={svg} class="dv" class:off={!on} viewBox="0 0 {W} {H}" role="img" aria-label="Output level against input level"
     onpointermove={move} onpointerup={() => (drag = null)} onpointercancel={() => (drag = null)}>
  {#each GRID as db}
    <line x1={PX} x2={W - PR} y1={Y(db)} y2={Y(db)} /><text class="ax" x={PX - 4} y={Y(db) + 3} text-anchor="end">{db}</text>
    <line class="v" x1={X(db)} x2={X(db)} y1={PT} y2={H - PB} /><text class="ax" x={X(db)} y={H - 4} text-anchor="middle">{db}</text>
  {/each}
  <text class="ax cap" x={PX + 4} y={PT + 9}>out, dBFS</text>
  <text class="ax cap" x={W - PR - 4} y={H - PB - 5} text-anchor="end">in, dBFS</text>
  {#if comp && values.knee > 0}
    <rect class="knee" x={X(at - values.knee / 2)} y={PT} width={X(at + values.knee / 2) - X(at - values.knee / 2)} height={H - PT - PB}><title>The knee: {values.knee} dB around the threshold</title></rect>
  {/if}
  <line class="unity" x1={X(LO)} y1={Y(LO)} x2={X(HI)} y2={Y(HI)}><title>Left as it is: out = in</title></line>
  <line class="at" x1={X(at)} x2={X(at)} y1={PT} y2={H - PB} />
  <path class="whole" d={curve} />
  {#if comp && values.threshold < 0}
    <circle class="pt ratio" cx={X(0)} cy={Y(full)} r="6" role="slider" tabindex="0" aria-label="Ratio" aria-valuenow={values.ratio} aria-valuetext="{values.ratio}:1"
            onpointerdown={(e) => down(e, 'ratio')} ondblclick={() => put('ratio', P('ratio')?.default)}>
      <title>Ratio {values.ratio}:1 — full scale comes out at {dB(full)} dBFS ({dB(full)} dB). Drag up or down; double-click: back</title>
    </circle>
  {/if}
  <circle class="pt" cx={X(at)} cy={Y(outDb(id, values, at))} r="6" role="slider" tabindex="0" aria-label={comp ? 'Threshold' : 'Ceiling'} aria-valuenow={at} aria-valuetext="{dB(at)} dBFS"
          onpointerdown={(e) => down(e, 'at')} onwheel={wheel}>
    <title>{comp ? `Threshold ${dB(at)} dBFS: drag sideways; the wheel sets the knee (${values.knee} dB)` : `Ceiling ${dB(at)} dBFS: no sample goes past it. Drag sideways`}</title>
  </circle>
</svg>

<style>
  .dv { display: block; width: 100%; height: auto; margin: 2px 0 8px; touch-action: none; user-select: none; }
  line { stroke: var(--line); stroke-width: 1; }
  line.v { opacity: .6; }
  line.unity { stroke: var(--muted); opacity: .6; stroke-dasharray: 3 3; }
  line.at { stroke: var(--accent); opacity: .5; stroke-dasharray: 2 3; }
  .ax { fill: var(--muted); font: 9.5px var(--mono); }
  .cap { opacity: .8; }
  .knee { fill: var(--accent-soft); }
  .whole { fill: none; stroke: var(--text); stroke-width: 1.8; }
  .pt { fill: var(--accent); stroke: var(--surface); stroke-width: 2; cursor: ew-resize; }
  .pt.ratio { fill: #e09422; cursor: ns-resize; }
  .pt:focus-visible { outline: none; stroke: var(--text); }
  .off .whole, .off .pt, .off .knee, .off .at { opacity: .3; }
</style>
