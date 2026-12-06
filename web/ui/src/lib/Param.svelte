<!-- Param.svelte — one setting of a catalog effect as a row: its label, its control (a slider, or a Seg when the
     parameter has a few named choices, a select past four, chips to toggle for a set) and its value in its unit. As in Figma, drag the label
     sideways to scrub the value and click the value to type it; double-click the label or the slider to reset it; a
     dot after the label when it is not at its default. -->
<script>
  import Seg from './Seg.svelte';
  import { precise, parseValue, fmtParam, toTravel, fromTravel } from './slider.js';
  let { p, value, onchange } = $props();
  let typing = $state(false);
  // a log parameter (a frequency, a time, a ratio) slides on a logarithmic travel 0 … 1
  const lo = $derived(p.log ? 0 : p.min), hi = $derived(p.log ? 1 : p.max);
  const pos = $derived(toTravel(p, value));
  const pct = $derived(((pos - lo) / (hi - lo)) * 100);
  const shown = $derived(fmtParam(p, value));
  const snap = (v) => Math.min(p.max, Math.max(p.min, Math.round(v / p.step) * p.step));
  // the label dragged sideways: the value along its travel, 160 px for all of it (Shift: ten times finer)
  let scrub = null;
  function scrubDown(e) {
    if (p.labels.length || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    scrub = { x: e.clientX, t: pos };
  }
  function scrubMove(e) {
    if (!scrub) return;
    const t = scrub.t + ((e.clientX - scrub.x) / (e.shiftKey ? 1600 : 160)) * (hi - lo);
    onchange(snap(fromTravel(p, Math.min(hi, Math.max(lo, t)))));
  }
  function commit(e) {
    const v = parseValue(p, e.target.value);
    if (v !== null) onchange(v);
    typing = false;
  }
</script>

<div class="param" class:changed={value !== p.default} title={p.help}>
  <span class="label" class:scrub={!p.labels.length} role="button" tabindex="-1" ondblclick={() => onchange(p.default)}
        onpointerdown={scrubDown} onpointermove={scrubMove} onpointerup={() => (scrub = null)} onpointercancel={() => (scrub = null)}>{p.name}</span>
  {#if p.mask}
    <div class="cell chips" role="group" aria-label={p.name}>
      {#each p.labels as l, i}
        {@const on = ((value >> i) & 1) === 1}
        <button class="chip" class:on aria-pressed={on} title="{l}: {on ? 'kept' : 'left out'}" onclick={() => onchange(value ^ (1 << i))}>{l}</button>
      {/each}
    </div>
  {:else if p.labels.length > 4}
    <select class="select cell" value={value} onchange={(e) => onchange(+e.target.value)} aria-label={p.name}>
      {#each p.labels as l, i}<option value={p.min + i}>{l}</option>{/each}
    </select>
  {:else if p.labels.length}
    <div class="cell"><Seg wide items={p.labels.map((l, i) => ({ id: p.min + i, label: l }))} value={value} onpick={onchange} label={p.name} /></div>
  {:else}
    <span class="rng cell">
      <input type="range" min={lo} max={hi} step={p.log ? 0.001 : p.step} value={pos} style="--p:{pct}%" aria-label={p.name}
             ondblclick={() => onchange(p.default)}
             use:precise={{ value: () => pos, set: (t) => onchange(snap(fromTravel(p, t))), step: p.log ? undefined : p.step }} />
    </span>
    {#if typing}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="val" autofocus value={value} onfocus={(e) => e.target.select()} onblur={commit} onkeydown={(e) => { if (e.key === 'Enter') commit(e); if (e.key === 'Escape') typing = false; }} />
    {:else}
      <span class="val editable mono" role="button" tabindex="0" onclick={() => (typing = true)} onkeydown={(e) => { if (e.key === 'Enter') typing = true; }} title="Click to type a value">{shown}</span>
    {/if}
  {/if}
</div>

<style>
  .chips { display: flex; flex-wrap: wrap; gap: 3px; }
  .chip { min-width: 24px; height: 22px; padding: 0 6px; border-radius: 5px; font-size: 11px; font-variant-numeric: tabular-nums;
    border: 1px solid var(--line); color: var(--muted); background: transparent; }
  .chip:hover { color: var(--text); border-color: var(--muted); }
  .chip.on { background: var(--accent-soft); border-color: var(--accent); color: var(--text); font-weight: 600; }
</style>
