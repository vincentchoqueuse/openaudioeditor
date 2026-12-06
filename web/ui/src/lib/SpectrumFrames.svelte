<!-- SpectrumFrames.svelte — in the spectrum's settings (the View tab), above them as the equalizer's curve is above
     its own: how the Welch average is made. The first frames drawn with their window's shape, as far apart as the
     overlap puts them (the first in the accent, the hop marked between the first two); under them, the analysed
     stretch as a bar with every frame's start ticked (to scale; when they are too many to tell apart, the bar is
     filled); then in words: window, frame length and resolution, overlap and hop, frames averaged. -->
<script>
  let { n, window = 0, overlap = 0.5, len, rate } = $props(); // len: samples analysed (the sound, or the selection: the settings' scope)

  const SHAPES = {
    0: (t) => 0.5 - 0.5 * Math.cos(2 * Math.PI * t),
    1: (t) => 0.54 - 0.46 * Math.cos(2 * Math.PI * t),
    2: (t) => 0.35875 - 0.48829 * Math.cos(2 * Math.PI * t) + 0.14128 * Math.cos(4 * Math.PI * t) - 0.01168 * Math.cos(6 * Math.PI * t),
    3: () => 1,
  };
  const NAMES = { 0: 'Hann', 1: 'Hamming', 2: 'Blackman-Harris', 3: 'Rectangular' };
  // as the analysis does it (analysis/src/spectrum.rs `frames`, the worker's hop)
  const hop = $derived(Math.max(1, Math.round(n * (1 - overlap))));
  const frames = $derived(len <= n ? 1 : 1 + Math.floor((len - n) / hop));

  let w = $state(300);
  const H = 46, BAR = 10;
  const shapes = $derived.by(() => {
    const shape = SHAPES[window] ?? SHAPES[0], frac = hop / n, shown = Math.min(6, frames);
    const L = (w - 2) / (1 + (shown - 1) * frac), P = 40;
    const paths = Array.from({ length: shown }, (_, k) => {
      const x0 = 1 + k * frac * L;
      const pts = Array.from({ length: P + 1 }, (_, i) => `${(x0 + (i / P) * L).toFixed(1)},${(H - 1 - shape(i / P) * (H - 6)).toFixed(1)}`);
      return `M${x0.toFixed(1)},${H - 1} L${pts.join(' L')} L${(x0 + L).toFixed(1)},${H - 1}`;
    });
    return { paths, hopPx: frac * L, more: frames > shown };
  });
  // the stretch analysed, to scale: each frame's start; the part past the last frame (not averaged) left pale
  const span = $derived(Math.max(len, n));
  const ticks = $derived(frames <= 120 ? Array.from({ length: frames }, (_, k) => 1 + ((k * hop) / span) * (w - 2)) : null);
  const covered = $derived(((frames - 1) * hop + n) / span);
  const t = (k) => { const s = k / rate; return s >= 1 ? `${s.toFixed(2)} s` : `${(s * 1000).toFixed(s < 0.01 ? 1 : 0)} ms`; };
</script>

<div class="sf" bind:clientWidth={w} title="How the spectrum is averaged: frames of the window's length, each one hop after the last (the overlap is what two neighbours share)">
  <svg width={w} height={H + 6} aria-hidden="true">
    {#each shapes.paths as d, k}<path {d} class:first={k === 0} />{/each}
    {#if shapes.paths.length > 1}<line x1="1" x2={1 + shapes.hopPx} y1="2" y2="2" class="hop" /><text x={3 + shapes.hopPx} y="6" class="lab">hop</text>{/if}
  </svg>
  <svg width={w} height={BAR + 2} aria-hidden="true" class="bar">
    <rect x="1" y="1" width={w - 2} height={BAR} rx="2" class="all" />
    <rect x="1" y="1" width={Math.max(2, covered * (w - 2))} height={BAR} rx="2" class="cov" />
    {#if ticks}{#each ticks as x}<line x1={x} x2={x} y1="1" y2={BAR + 1} class="tk" />{/each}{/if}
  </svg>
  <p class="mono" title="{NAMES[window] ?? 'Hann'}, {n} samples ({t(n)}), overlap {Math.round(overlap * 1000) / 10} %: a hop of {hop} samples; {frames} frame{frames === 1 ? '' : 's'} averaged over {t(len)}{len < n ? ' (zero-padded)' : ''}"><b>{frames}</b> frame{frames === 1 ? '' : 's'} · hop {t(hop)} · Δf {(rate / n).toFixed(1)} Hz</p>
</div>

<style>
  .sf { padding: 4px 0 8px; color: var(--muted); font-size: 11.5px; }
  svg { display: block; overflow: visible; }
  path { fill: none; stroke: var(--muted); stroke-width: 1; opacity: .7; }
  path.first { fill: var(--accent-soft); stroke: var(--accent); stroke-width: 1.5; opacity: 1; }
  line.hop { stroke: var(--accent); stroke-width: 2; }
  .lab { font: 10px var(--mono); fill: var(--accent); }
  .bar { margin: 4px 0 6px; }
  .all { fill: var(--faint); stroke: var(--line); }
  .cov { fill: var(--accent-soft); }
  .tk { stroke: var(--accent); stroke-width: 1; opacity: .8; }
  p { margin: 1px 0; }
  b { color: var(--text); font-weight: 600; }
</style>
