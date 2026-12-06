<!-- ProcessingStack.svelte — the panel on the right: Add effect on top (the palette, effects only: a few letters of
     the name; A), on the selection or else the whole sound; then the effects, one item per operation in the order it
     was made: folded, its kind, name and what it does in one row, its power switch (lit when on; always shown) and −
     (remove it) on hover. Unfolded, an effect shows the response of a filter drawn and dragged (FilterView: the
     equalizer, the low and high cuts), the level curve of the compressor and the limiter (DynamicsView), or the
     designed filter's analysis and export (FilterDesign), its range (in /
     out typed, the selection, the whole sound) and its settings (Param rows from the catalog, those that matter with
     the others' values: the catalog's `when`), all live: the view and playback follow; undo takes back one effect's
     changes at a time. The crop, done first, is the first card (CropCard) of every sound from a file. -->
<script>
  import { blurOnEnter as enter } from './fields.js';
  import { sameSpan } from './markers.js';
  import { session as s } from './session.svelte.js';
  import Param from './Param.svelte';
  import CropCard from './CropCard.svelte';
  import FilterView from './FilterView.svelte';
  import FilterDesign from './FilterDesign.svelte';
  import { shown } from './slider.js';
  import { HAS_CURVE } from './eqcurve.js';
  import DynamicsView from './DynamicsView.svelte';
  import { HAS_DYNAMICS } from './dyncurve.js';
  import Icon from './Icon.svelte';
  import { fmtTime, parseTime } from './timefmt.js';
  import { describe, where, summary } from './operations.js';

  const f = $derived(s.file);
  const cards = $derived((f?.ops ?? []).map((op, k) => ({ k, op, d: describe(op, s.effects) })));
  const t = (fr) => fmtTime(fr, f.rate, s.unit);
  const showCrop = $derived(!!f && f.gen == null); // a sound from a file: its crop, first
  const whole = (op) => op.op === 'effect' && op.start === 0 && op.end >= f.length;

  // a typed bound: kept when it reads as a time inside the file and leaves a range, else the field shows the old one
  function bound(k, op, which, e) {
    const v = parseTime(e.target.value, f.rate, s.unit);
    const a = which === 'a' ? v : op.start, b = which === 'b' ? v : op.end;
    if (v === null || a < 0 || b > f.length || a >= b) { e.target.value = t(which === 'a' ? op.start : op.end); return; }
    s.changeEffect(k, { [which]: v });
  }
</script>

{#if f}
  <section class="is">
    <div class="addrow">
      <button class="addfx" onclick={() => s.openPalette('effect')} title="Find an effect by typing a few letters of its name (A)">
        <Icon name="plus" size={14} /><span>Add effect</span><kbd>A</kbd>
      </button>
      <p class="scope" title="An effect added applies to the selection, else to the whole sound. Hold B to hear the original.">{f.sel ? `On the selection (${t(f.sel.b - f.sel.a)})` : 'On the whole sound'}</p>
    </div>
    {#if showCrop}<CropCard />{/if}
    {#each cards as c (c.k)}
      {@const open = s.expanded.includes(c.k)}
      {@const fx = c.op.op === 'effect'}
      {@const off = fx && c.op.on === false}
      <div class="item" class:open class:off>
        <div class="item-row">
          <button class="fold" onclick={() => s.toggleCard(c.k)} aria-expanded={open} title="{open ? 'Fold' : 'Unfold'} {c.d.name}">
            <span class="chev"><Icon name="chevright" size={11} /></span>
            <span class="ic cls-{c.d.cls}"><Icon name={c.d.icon} size={12} /></span>
            <span class="nm">{c.d.name}</span>
            <span class="sm">{off ? 'off' : [summary(c.op, c.d, f.rate, s.unit, true), whole(c.op) ? '' : where(c.op, f.rate, s.unit)].filter(Boolean).join(' · ')}</span>
          </button>
          <span class="acts">
            <button class="ibtn danger" onclick={() => s.removeOp(c.k)} aria-label="Remove {c.d.name}" title="Remove it (the operations after it are done again)"><Icon name="minus" size={14} /></button>
          </span>
          {#if fx}
            <button class="ibtn power" class:lit={!off} class:solo={s.monitor === c.k} onclick={(e) => (e.altKey ? s.soloEffect(c.k) : s.changeEffect(c.k, { on: off }))} aria-pressed={!off}
                    aria-label="{c.d.name} on/off" title="{off ? 'Off: switch it on' : 'On: switch it off (bypass)'} · Alt-click: hear it alone">
              <Icon name={s.monitor === c.k ? 'solo' : 'power'} size={13} /></button>
          {/if}
        </div>

        {#if open}
          <div class="item-body">
            {#if fx}
              {@const values = Object.fromEntries((c.d.effect?.params ?? []).map((q) => [q.id, c.op.params?.[q.id] ?? q.default]))}
              {#if c.d.effect?.id === 'filter'}
                <FilterDesign params={c.d.effect.params} {values} rate={f.rate} />
              {:else if HAS_CURVE.has(c.d.effect?.id)}
                <FilterView id={c.d.effect.id} params={c.d.effect.params} rate={f.rate} on={!off}
                  {values}
                  set={(id, v) => s.changeEffect(c.k, { param: id, value: v })} />
              {:else if HAS_DYNAMICS.has(c.d.effect?.id)}
                <DynamicsView id={c.d.effect.id} params={c.d.effect.params} on={!off} {values}
                  set={(id, v) => s.changeEffect(c.k, { param: id, value: v })} />
              {/if}
              <div class="irow">
                <span class="lab">Range</span>
                <span class="fpair">
                  <span class="fld bare">{#key c.op.start}<input class="ff mono" value={t(c.op.start)} onchange={(e) => bound(c.k, c.op, 'a', e)} onkeydown={enter} aria-label="Start" title="Start" />{/key}</span>
                  <span class="fld bare">{#key c.op.end}<input class="ff mono" value={t(c.op.end)} onchange={(e) => bound(c.k, c.op, 'b', e)} onkeydown={enter} aria-label="End" title="End" />{/key}</span>
                  <button class="ibtn" disabled={!f.sel} onclick={() => s.changeEffect(c.k, { a: f.sel.a, b: f.sel.b })} title="The range selected on the view" aria-label="Range: the selection"><Icon name="selrange" size={14} /></button>
                  <button class="ibtn" onclick={() => s.changeEffect(c.k, { a: 0, b: f.length })} title="The whole sound" aria-label="Range: the whole sound"><Icon name="wholefile" size={14} /></button>
                </span>
              </div>
              <div class="ptable">
                {#each (c.d.effect?.params ?? []).filter((q) => shown(q, values)) as q (q.id)}
                  <Param p={q} value={c.op.params?.[q.id] ?? q.default} onchange={(v) => s.changeEffect(c.k, { param: q.id, value: v })} />
                {/each}
              </div>
              {#if c.d.effect?.id === 'bandpass' || c.d.effect?.id === 'bandstop'}
                {@const bands = (f.markers ?? []).filter((m) => m.kind === 'band')}
                {#if bands.length}
                  <div class="irow">
                    <span class="lab" title="Band markers (the Markers tab): the filter takes the edges of the one chosen">Edges from</span>
                    <select class="select small" value="" aria-label="Edges from a band marker" onchange={(e) => { const m = bands.find((x) => x.id === +e.target.value); if (m) s.fitBand(c.k, m); e.target.value = ''; }}>
                      <option value="" disabled>A band marker…</option>
                      {#each bands as m (m.id)}<option value={m.id}>{m.name} · {s.markerText(m)}</option>{/each}
                    </select>
                  </div>
                {/if}
              {/if}
              {#if c.d.effect?.id === 'denoise' && Math.round(values.noise) === 2}
                {@const regions = s.noiseRegions(c.op)}
                {@const ranges = (f.markers ?? []).filter((m) => m.kind === 'range' && !regions.some(([ra, rb]) => sameSpan(ra, rb, m.at, m.to)))}
                <div class="noise">
                  <span class="lab" title="The intervals with noise alone (a pause, the start) the noise is learnt from: interval markers, or the selection learnt (it becomes one, Noise 1). Nothing is denoised until there is one.">Noise from</span>
                  <div class="col">
                    <div class="chips">
                      {#each regions as [ra, rb, i] (i)}
                        {@const m = s.rangeOf(ra, rb)}
                        <span class="chip" title="{t(ra * f.rate)} – {t(rb * f.rate)}{m ? '' : ': its marker was removed'}">
                          {#if m}<span class="dot" style="background:{m.color}"></span>{m.name}{:else}<span class="mono">{t(ra * f.rate)} – {t(rb * f.rate)}</span>{/if}
                          <button onclick={() => s.forgetNoise(c.k, i)} aria-label="Forget this part" title="Not from this part any more"><Icon name="close" size={10} /></button></span>
                      {:else}
                        <span class="muted">no interval yet</span>
                      {/each}
                    </div>
                    <span class="acts">
                      {#if ranges.length && regions.length < 4}
                        <select class="select small" value="" aria-label="Learn from an interval" onchange={(e) => { const m = f.markers.find((x) => x.id === +e.target.value); if (m) s.useNoiseRange(m, c.k); e.target.value = ''; }}>
                          <option value="" disabled>Add an interval…</option>
                          {#each ranges as m (m.id)}<option value={m.id}>{m.name} · {s.markerText(m)}</option>{/each}
                        </select>
                      {/if}
                      <button class="btn ghost small learn" disabled={!f.sel} onclick={s.learnNoise} title="The selection as an interval marker (Noise 1…), learnt from (up to 4 parts)"><Icon name="denoise" size={12} />Learn the selection</button>
                    </span>
                  </div>
                </div>
              {/if}
            {:else}
              <p class="hint" title="An edit keeps its range: removing it does the operations after it again where they were made">{where(c.op, f.rate, s.unit)} · {summary(c.op, c.d, f.rate, s.unit)}</p>
            {/if}
          </div>
        {/if}
      </div>
    {/each}
  </section>
{/if}

<style>
  .addrow { padding: 12px 12px 6px 12px; }
  .addfx { width: 100%; display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 10px 0 12px; border-radius: 9px;
    background: var(--accent); color: var(--on-accent, #fff); font-size: 13px; font-weight: 600; }
  .addfx:hover { filter: brightness(1.08); }
  .addfx span { flex: 1; text-align: left; }
  .addfx kbd { padding: 0 6px; border-radius: 4px; font: inherit; font-size: 11px; font-weight: 500; background: rgba(255, 255, 255, .2); }
  .scope { margin: 7px 2px 4px; color: var(--muted); font-size: 11px; line-height: 1.45; }
  .noise { display: flex; align-items: flex-start; gap: 10px; margin-top: 8px; font-size: 12px; }
  .noise .lab { width: 84px; flex: none; padding-top: 4px; color: var(--muted); }
  .noise .col { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 6px; }
  .noise .chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .noise .learn { display: inline-flex; align-items: center; gap: 6px; }
  .noise .acts { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .noise .select.small { height: 26px; font-size: 11.5px; max-width: 190px; }
  .noise .dot { width: 8px; height: 8px; border-radius: 2px; }
  .noise .chip { display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; padding: 2px 4px 2px 8px; border-radius: 10px; background: var(--faint); box-shadow: 0 0 0 1px var(--line); font-size: 11px; }
  .noise .chip button { display: inline-flex; padding: 2px; border-radius: 50%; color: var(--muted); }
  .noise .chip button:hover { color: var(--text); background: var(--line); }
  .ibtn.power { color: var(--muted); }
  .ibtn.power.lit { color: var(--accent); }
  .ibtn.power.lit:hover { color: var(--accent); background: var(--accent-soft, color-mix(in srgb, var(--accent) 14%, transparent)); }
  .ibtn.solo { color: var(--on-accent, #fff); background: var(--warn); }
  .cls-edit { background: color-mix(in srgb, var(--warn) 22%, transparent); }
  .cls-effect { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .cls-insert { background: color-mix(in srgb, var(--ok) 22%, transparent); }
</style>
