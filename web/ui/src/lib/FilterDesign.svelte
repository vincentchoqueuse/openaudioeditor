<!-- FilterDesign.svelte — the Filter effect's analysis, at the top of its card in the Processing stack, as a filter
     design tool shows it: what was designed (method, response, order or taps, and why not, if the template cannot
     be met), then one plot among Magnitude (over the template: the passband floor and the stopband ceiling, shaded),
     Phase (unwrapped), Group delay, Impulse response and Poles and zeros (the unit circle, × poles, ○ zeros); the
     gain as heard (zero-phase: an IIR's squared), the rest one pass as designed. The pointer reads the curve. Export
     saves the coefficients as a C header (double and float, and a reference implementation), JSON or CSV. -->
<script>
  import { session as s } from './session.svelte.js';
  import Seg from './Seg.svelte';
  import Menu from './Menu.svelte';
  import { responses, impulse, impulseLength, title, cHeader, json, csv } from './filterdesign.js';
  import { fmtFreqTick } from './freqscale.js';
  import { download } from './download.js';

  // params: the catalog's; values: by id; rate: the sound's
  let { params, values, rate } = $props();

  const PLOTS = [
    { id: 'mag', label: 'Gain' },
    { id: 'phase', label: 'Phase' },
    { id: 'delay', label: 'Delay' },
    { id: 'impulse', label: 'Impulse' },
    { id: 'pz', label: 'Z-plane' },
  ];
  let plot = $state('mag'), d = $state(null), error = $state(''), hover = $state(null);
  const hatch = `hatch-${Math.random().toString(36).slice(2, 8)}`; // one pattern id per card
  const methods = $derived(params.find((q) => q.id === 'method')?.labels ?? []);
  const HINTS = {
    mag: 'Gain as heard (zero-phase: an IIR\'s twice); hatched, what the template forbids.',
    phase: 'Phase of one pass, unwrapped.',
    delay: 'Group delay of one pass, in samples.',
    impulse: 'Impulse response of one pass.',
    pz: '× poles, ○ zeros, on the unit circle\'s plane.',
  };

  // the design, again on every change of a setting (the engine's own, the one the sound runs through)
  let req = 0;
  $effect(() => {
    const arr = params.map((q) => values[q.id] ?? q.default), id = ++req;
    s.engine.call('filterDesign', [arr, rate]).then((r) => {
      if (id !== req) return;
      error = r.error ?? '';
      d = r.error ? null : r;
    });
  });

  const W = 360, H = 170, PX = 34, PY = 10, F0 = 20;
  const F1 = $derived(rate / 2);
  const X = (f) => PX + ((W - PX - 8) * Math.log(f / F0)) / Math.log(F1 / F0);
  const freqs = $derived(Array.from({ length: 300 }, (_, i) => F0 * Math.pow(F1 / F0, i / 299)));
  const resp = $derived(d ? responses(d, freqs) : null);
  const ticks = $derived([50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000].filter((f) => f < F1));

  // the y range and its grid for the plot shown
  const range = $derived.by(() => {
    if (!resp) return [0, 1];
    if (plot === 'mag') return [-Math.max(20, (values.atten ?? 60) * (d.zeroPhase && d.kind === 'iir' ? 2 : 1) + 20), 6];
    const v = plot === 'phase' ? resp.phase : resp.delay;
    const lo = Math.min(...v), hi = Math.max(...v);
    return hi - lo < 1e-9 ? [lo - 1, hi + 1] : [lo - 0.05 * (hi - lo), hi + 0.05 * (hi - lo)];
  });
  const Y = (v) => PY + ((range[1] - Math.max(range[0], Math.min(range[1], v))) / (range[1] - range[0])) * (H - 2 * PY);
  const path = (v) => v.map((y, i) => `${i ? 'L' : 'M'}${X(freqs[i]).toFixed(1)},${Y(y).toFixed(1)}`).join('');
  const grid = $derived.by(() => {
    const [lo, hi] = range, step = niceStep((hi - lo) / 5);
    const out = [];
    for (let v = Math.ceil(lo / step) * step; v <= hi; v += step) out.push(+v.toFixed(6));
    return out;
  });
  function niceStep(x) {
    const p = 10 ** Math.floor(Math.log10(x)), m = x / p;
    return (m < 1.5 ? 1 : m < 3 ? 2 : m < 7 ? 5 : 10) * p;
  }
  const unit = $derived(plot === 'mag' ? 'dB' : plot === 'phase' ? 'rad' : 'samples');

  // the impulse response
  const imp = $derived(d && plot === 'impulse' ? impulse(d, Math.min(impulseLength(d), 4096)) : null);
  const impPath = $derived.by(() => {
    if (!imp) return '';
    const peak = imp.reduce((m, v) => Math.max(m, Math.abs(v)), 1e-12), n = imp.length;
    return Array.from(imp, (v, i) => `${i ? 'L' : 'M'}${(PX + ((W - PX - 8) * i) / Math.max(1, n - 1)).toFixed(1)},${(H / 2 - (v / peak) * (H / 2 - PY)).toFixed(1)}`).join('');
  });

  // poles and zeros on the unit circle's plane
  const pz = $derived.by(() => {
    if (!d || plot !== 'pz') return null;
    const all = [...d.zeros, ...d.poles], r = Math.max(1.15, ...all.map(([a, b]) => Math.hypot(a, b) * 1.05));
    const R = (H - 2 * PY) / 2, cx = W / 2, cy = H / 2;
    const at = ([a, b]) => [cx + (a / r) * R, cy - (b / r) * R];
    return { R: R / r, cx, cy, zeros: d.zeros.map(at), poles: d.poles.map(at), drawn: d.kind === 'iir' || d.zeros.length > 0 };
  });

  function readout(e) {
    if (!resp || plot === 'pz' || plot === 'impulse') return (hover = null);
    const r = e.currentTarget.getBoundingClientRect(), x = ((e.clientX - r.left) / r.width) * W;
    const f = F0 * Math.pow(F1 / F0, (x - PX) / (W - PX - 8));
    if (f < F0 || f > F1) return (hover = null);
    const i = Math.round((Math.log(f / F0) / Math.log(F1 / F0)) * 299);
    const v = plot === 'mag' ? resp.db[i] : plot === 'phase' ? resp.phase[i] : resp.delay[i];
    hover = { x: X(freqs[i]), y: Y(v), text: `${fmtFreqTick(freqs[i])}Hz · ${v.toFixed(plot === 'mag' ? 1 : 2)} ${unit}` };
  }

  const name = $derived(`filter_${['lowpass', 'highpass', 'bandpass', 'bandstop'][values.response ?? 0]}`);
  const exports = $derived([
    { label: 'C header (.h)', run: () => download(cHeader(d, values, methods, name), `${name}.h`, 'text/x-c') },
    { label: 'JSON', run: () => download(json(d, values, methods), `${name}.json`, 'application/json') },
    { label: 'CSV', run: () => download(csv(d), `${name}.csv`, 'text/csv') },
  ]);
</script>

<div class="fd">
  <div class="fd-head">
    {#if error}
      <span class="bad">{error}</span>
    {:else if d}
      <span class="what">{title(d, values, methods)}{d.kind === 'iir' ? ` · ${d.sos.length} section${d.sos.length > 1 ? 's' : ''}` : ` · delay ${((d.taps.length - 1) / 2 / rate * 1000).toFixed(2)} ms`}</span>
      {#if d.note}<span class="bad">{d.note}</span>{/if}
    {/if}
    <span class="grow"></span>
    {#if d}<Menu label="Export" icon="download" items={exports} align="right" title="Export the coefficients" />{/if}
  </div>
  <Seg items={PLOTS} value={plot} onpick={(id) => (plot = id)} wide label="Plot" />
  <svg viewBox="0 0 {W} {H}" class:off={!d} onpointermove={readout} onpointerleave={() => (hover = null)} role="img" aria-label="The filter's {plot}">
    <title>{HINTS[plot] + (d?.zeroPhase && plot !== 'mag' && plot !== 'pz' ? ' Zero-phase: heard without it.' : '')}</title>
    {#if d && plot === 'pz' && pz}
      <line class="axis" x1={PX} x2={W - 8} y1={pz.cy} y2={pz.cy} /><line class="axis" x1={pz.cx} x2={pz.cx} y1={PY} y2={H - PY} />
      <circle class="unit" cx={pz.cx} cy={pz.cy} r={pz.R} />
      {#if pz.drawn}
        {#each pz.zeros as [x, y]}<circle class="zero" cx={x} cy={y} r="3.2" />{/each}
        {#each pz.poles as [x, y]}<path class="pole" d="M{x - 3},{y - 3}L{x + 3},{y + 3}M{x - 3},{y + 3}L{x + 3},{y - 3}" />{/each}
      {:else}
        <text class="tick" x={W / 2} y={H / 2 + 20} text-anchor="middle">more than 512 taps: zeros not computed</text>
      {/if}
    {:else if d && plot === 'impulse'}
      <line class="axis" x1={PX} x2={W - 8} y1={H / 2} y2={H / 2} />
      <path class="curve" d={impPath} />
      <text class="tick" x={W - 8} y={H - 2} text-anchor="end">{imp.length} samples · {(imp.length / rate * 1000).toFixed(1)} ms</text>
    {:else if resp}
      {#each grid as g}<line class="grid" x1={PX} x2={W - 8} y1={Y(g)} y2={Y(g)} /><text class="tick" x={PX - 4} y={Y(g) + 3} text-anchor="end">{+g.toFixed(2)}</text>{/each}
      {#each ticks as f}<line class="grid" x1={X(f)} x2={X(f)} y1={PY} y2={H - PY} /><text class="tick" x={X(f)} y={H - 1} text-anchor="middle">{fmtFreqTick(f)}</text>{/each}
      {#if plot === 'mag'}
        {@const twice = d.zeroPhase && d.kind === 'iir' ? 2 : 1}
        <!-- the template: no lower than the ripple in a passband, no higher than the attenuation in a stopband -->
        <defs><pattern id={hatch} width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><line class="hatch" x1="0" y1="0" x2="0" y2="5" /></pattern></defs>
        {#each d.pass as [a, b]}
          {@const x0 = X(Math.max(a, F0))}
          {@const x1 = X(Math.min(b, F1))}
          {@const y = Y(-d.ripple * twice)}
          <rect fill="url(#{hatch})" x={x0} width={Math.max(0, x1 - x0)} {y} height={Math.max(0, H - PY - y)} /><line class="edge" x1={x0} x2={x1} y1={y} y2={y} />
        {/each}
        {#each d.stop as [a, b]}
          {@const x0 = X(Math.max(a, F0))}
          {@const x1 = X(Math.min(b, F1))}
          {@const y = Y(-d.atten * twice)}
          <rect fill="url(#{hatch})" x={x0} width={Math.max(0, x1 - x0)} y={PY} height={Math.max(0, y - PY)} /><line class="edge" x1={x0} x2={x1} y1={y} y2={y} />
        {/each}
      {/if}
      <path class="curve" d={path(plot === 'mag' ? resp.db : plot === 'phase' ? resp.phase : resp.delay)} />
      {#if hover}<circle class="dot" cx={hover.x} cy={hover.y} r="3" />{/if}
    {/if}
  </svg>
  <p class="hint readout mono">{hover ? hover.text : '\u00a0'}</p>
</div>

<style>
  .fd { display: grid; gap: 6px; margin-bottom: 8px; }
  .fd-head { display: flex; align-items: center; gap: 8px; min-height: 24px; font-size: 11.5px; }
  .fd-head .what { color: var(--muted); }
  .fd-head .bad { color: var(--hot); }
  .grow { flex: 1; }
  svg { width: 100%; height: auto; background: var(--faint); border-radius: 8px; touch-action: none; }
  svg.off { opacity: .4; }
  .grid { stroke: var(--line); stroke-width: 1; }
  .axis { stroke: var(--line); }
  .tick { font-size: 8.5px; fill: var(--muted); font-family: var(--mono); }
  .curve { fill: none; stroke: var(--accent); stroke-width: 1.6; }
  .hatch { stroke: color-mix(in srgb, var(--muted) 45%, transparent); stroke-width: 1; }
  .edge { stroke: var(--muted); stroke-width: 1.2; }
  .unit { fill: none; stroke: var(--muted); stroke-dasharray: 3 3; }
  .zero { fill: none; stroke: var(--accent); stroke-width: 1.4; }
  .pole { stroke: var(--hot); stroke-width: 1.6; }
  .dot { fill: var(--accent); }
  .hint { margin: 0; min-height: 15px; }
</style>
