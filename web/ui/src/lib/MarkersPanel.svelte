<!-- MarkersPanel.svelte — the Markers tab of the panel on the right: marks on the sound, named and coloured, of three
     kinds — a time, an interval of time (a range: what the Denoise learns its noise from, what the Spectrum can
     analyse), a band of frequencies — drawn on the views (times and ranges across the waveform and the
     time-frequency views; bands across the time-frequency views and the spectrum). All editable here:
     colour (a palette), name, place (times as the editor writes them, frequencies in Hz, 1.5k understood); go to
     (a time: the cursor there; a range: selected), remove. Added with their values typed (empty: the cursor, the
     selection, around the frequency pointed), or M (the cursor; on a selection, the interval). Kept with the sound and in its JSON (Code); exported alone as JSON, imported back.
     Under them, Tempo: the tempo and the beats found in the sound (session.detectBeats), as markers on demand. -->
<script>
  import { session as s } from './session.svelte.js';
  import { fmtTime, fmtBpm } from './timefmt.js';
  import { blurOnEnter as enter } from './fields.js';
  import { COLORS, isTime, isPair, valueText, readValue } from './markers.js';
  import Icon from './Icon.svelte';

  const f = $derived(s.file);
  const KINDS = [{ id: 'time', label: 'Time', sym: 't' }, { id: 'range', label: 'Range', sym: 't↔' }, { id: 'band', label: 'Band', sym: 'f↕' }];
  const order = (k) => KINDS.findIndex((x) => x.id === k);
  const list = $derived(f?.markers ? [...f.markers].sort((a, b) => order(a.kind) - order(b.kind) || a.at - b.at) : []);
  let picking = $state(null); // the marker whose colour is being picked
  let picker; // the JSON file to import

  const show = (m, v = m.at) => valueText(m.kind, v, f.rate, s.unit);
  const read = (text, k) => readValue(text, k, f.rate, s.unit);
  // a bound edited in the list: the marker moves (an interval carries the effects that learn from it)
  function place(m, which, e) {
    s.placeMarker(m, which, e.target.value);
    e.target.value = show(m, which === 'to' ? m.to : m.at);
  }

  // a new marker typed: its kind, its value(s) (empty: the cursor or the selection, the frequency pointed), its name
  let kind = $state('time'), v1 = $state(''), v2 = $state(''), nm = $state(''), bad = $state('');
  function add() {
    const a = read(v1, kind), b = isPair(kind) ? read(v2, kind) : null;
    if (Number.isNaN(a) || Number.isNaN(b)) {
      bad = isTime(kind) ? `A time as ${fmtTime(Math.round(1.5 * f.rate), f.rate, s.unit)}` : `A frequency in Hz, 0 to ${+(f.rate / 2).toPrecision(6)} (1.5k is understood)`;
      return;
    }
    if (isPair(kind) && (a == null) !== (b == null)) { bad = 'Both ends, or neither (the selection, or the frequency pointed)'; return; }
    if (isPair(kind) && a != null && !(b > a)) { bad = 'The end after the start'; return; }
    bad = '';
    if (s.addMarker(kind, a, nm.trim() || null, b)) { v1 = ''; v2 = ''; nm = ''; }
  }
  const addKey = (e) => { if (e.key === 'Enter') add(); };
  const hint = $derived(!f ? '' : kind === 'time' ? fmtTime(f.cursor, f.rate, s.unit) : kind === 'range' ? (f.sel ? fmtTime(f.sel.a, f.rate, s.unit) : 'from') : `${s.hoverFreq ? Math.round(s.hoverFreq) : 1000} Hz`);
  const hint2 = $derived(!f ? '' : kind === 'range' ? (f.sel ? fmtTime(f.sel.b, f.rate, s.unit) : 'to') : 'to (Hz)');
  // the effects that learn their noise from an interval
  // the marker picked on a view: its row in sight
  let listEl = $state();
  $effect(() => {
    const id = s.markerFocus;
    listEl?.querySelector(`li[data-id="${id}"]`)?.scrollIntoView({ block: 'nearest' });
  });
</script>

{#if f}
  <section class="is">
    <header class="is-head">
      <span class="grow">Markers</span>
      <button class="ibtn" onclick={() => picker.click()} title="Add markers from a JSON file (as exported here)" aria-label="Import markers"><Icon name="open" size={14} /></button>
      <button class="ibtn" onclick={s.exportMarkers} disabled={!f.markers?.length} title="Save the markers as JSON: kind, values with their unit, name, colour" aria-label="Export markers"><Icon name="download" size={14} /></button>
      <input type="file" accept=".json,application/json" hidden bind:this={picker} onchange={(e) => { s.importMarkers(e.target.files[0]); e.target.value = ''; }} />
    </header>
    <div class="new">
      <div class="seg2" role="radiogroup" aria-label="Kind of marker">
        {#each KINDS as k}<button role="radio" aria-checked={kind === k.id} class:on={kind === k.id} onclick={() => { kind = k.id; bad = ''; }}
          title={{ time: 'A time', range: 'An interval of time: a noise sample, a part to analyse', band: 'A band of frequencies' }[k.id]}>{k.label}</button>{/each}
      </div>
      <div class="row">
        <input class="v mono" bind:value={v1} onkeydown={addKey} aria-label="Value of the new marker" placeholder={hint} title="Empty: the cursor, the selection or the frequency pointed" />
        {#if isPair(kind)}<input class="v mono" bind:value={v2} onkeydown={addKey} aria-label="End of the new marker" placeholder={hint2} />{/if}
        <input class="n" bind:value={nm} onkeydown={addKey} aria-label="Name of the new marker" placeholder="Name" spellcheck="false" />
        <button class="primary addb" onclick={add} title="Add the marker (Enter). Or M at the cursor (on a selection: the interval)">Add</button>
      </div>
      {#if bad}<p class="bad">{bad}</p>{/if}
    </div>
    {#if list.length}
      <ul class="mk" bind:this={listEl}>
        {#each list as m (m.id)}
          <li class:focus={m.id === s.markerFocus} data-id={m.id} onfocusin={() => (s.markerFocus = m.id)} onpointerdown={() => (s.markerFocus = m.id)}>
            <span class="swwrap">
              <button class="sw" style="background:{m.color}" onclick={() => (picking = picking === m.id ? null : m.id)} aria-label="Colour of {m.name}" title="Its colour"></button>
              {#if picking === m.id}
                <span class="pal" role="radiogroup" aria-label="Colour">
                  {#each COLORS as c}<button class="sw" style="background:{c}" class:on={m.color === c} role="radio" aria-checked={m.color === c} aria-label={c} onclick={() => { m.color = c; picking = null; }}></button>{/each}
                </span>
              {/if}
            </span>
            <span class="kind" title={{ time: 'A time', range: 'An interval of time', band: 'A band' }[m.kind]}>{KINDS[order(m.kind)].sym}</span>
            <input class="nm" value={m.name} onchange={(e) => (m.name = e.target.value)} onkeydown={enter} aria-label="Name" spellcheck="false" />
            {#key `${m.at}`}<input class="at mono" value={show(m)} onchange={(e) => place(m, 'at', e)} onkeydown={enter} aria-label={isPair(m.kind) ? 'Start' : isTime(m.kind) ? 'Time' : 'Frequency in Hz'} />{/key}
            {#if isPair(m.kind)}{#key `${m.to}`}<input class="at mono" value={show(m, m.to)} onchange={(e) => place(m, 'to', e)} onkeydown={enter} aria-label="End" />{/key}{/if}
            <span class="u mono">{isTime(m.kind) ? '' : 'Hz'}</span>
            {#if isTime(m.kind)}<button class="ibtn" onclick={() => s.goToMarker(m)} title={m.kind === 'range' ? 'Select it' : 'The cursor there'} aria-label="Go to {m.name}"><Icon name="chevright" size={12} /></button>{:else}<span class="ibtn ph"></span>{/if}
            <button class="ibtn" onclick={() => s.removeMarker(m.id)} title="Remove it{m.kind === 'range' && s.learnersOf(m) ? ' (the Denoise keeps its times)' : ''}" aria-label="Remove {m.name}"><Icon name="close" size={11} /></button>
          </li>
          {#if m.kind === 'range' && s.learnersOf(m)}<li class="use"><span class="ph2"></span>the Denoise learns its noise here</li>{/if}
        {/each}
      </ul>
    {:else}
      <p class="is-empty" title="Drawn on the views and the images saved. An interval can be the Denoise's noise sample and a part the Spectrum analyses">No marker</p>
    {/if}
  </section>
  <section class="is">
    <header class="is-head">
      <span class="grow">Tempo</span>
      {#if f.grid}
        <button class="ibtn" onclick={s.beatsToMarkers} title="The beats as time markers, to move, name or export them" aria-label="Beats as markers"><Icon name="mtime" size={14} /></button>
        <button class="ibtn" onclick={s.clearBeats} title="Remove the beats" aria-label="Remove the beats"><Icon name="close" size={11} /></button>
      {/if}
    </header>
    <div class="row tempo">
      <span class="mono grow" class:muted={!f.grid} title={f.grid ? `${f.grid.beats.length - (f.grid.lead ?? 0) - (f.grid.tail ?? 0)} beats found; the grid continued to both ends at their spacing (${f.grid.lead ?? 0} before, ${f.grid.tail ?? 0} after, drawn fainter)` : ''}>{f.grid ? `${fmtBpm(f.grid.bpm)} · ${f.grid.beats.length} beats` : 'Not detected'}</span>
      <button class="addb" class:primary={!f.grid} onclick={s.detectBeats}
        title="The tempo and the beats of {f.sel ? 'the selection' : 'the whole sound'} (onset strength, then dynamic programming): drawn on the views; Alt + ← → goes from one to the next">Detect</button>
    </div>
  </section>
{:else}
  <p class="is-empty">No sound open.</p>
{/if}

<style>
  .new { padding: 2px 12px 10px 16px; display: flex; flex-direction: column; gap: 6px; border-bottom: 1px solid var(--line); margin-bottom: 6px; }
  .seg2 { display: inline-flex; align-self: flex-start; padding: 2px; border-radius: 8px; background: var(--faint); }
  .seg2 button { padding: 3px 10px; border-radius: 6px; font-size: 12px; color: var(--muted); }
  .seg2 button.on { background: var(--surface); color: var(--text); box-shadow: 0 0 0 1px var(--line); }
  .row { display: flex; gap: 6px; }
  .new input { border-color: var(--line); background: var(--bg); height: 28px; }
  .new .v { flex: 1 1 30%; }
  .new .n { flex: 1 1 30%; }
  .addb { height: 28px; padding: 0 14px; border-radius: 7px; font-size: 12px; }
  .tempo { align-items: center; padding: 0 12px 4px 16px; }
  .tempo .grow { flex: 1; min-width: 0; }
  .tempo .muted { color: var(--muted); }
  .addb:not(.primary) { border: 1px solid var(--line); background: var(--bg); color: var(--text); }
  .bad { margin: 0; color: var(--hot); font-size: 11px; }
  .keys { margin: 0; color: var(--muted); font-size: 11px; }
  .keys kbd { font: inherit; font-size: 10.5px; padding: 0 4px; border: 1px solid var(--line); border-radius: 4px; }
  .mk { list-style: none; margin: 0; padding: 0 8px 8px 12px; }
  li { display: flex; align-items: center; gap: 5px; padding: 3px 0; }
  li.use { padding: 0 0 4px; font-size: 10.5px; color: var(--muted); }
  .ph2 { width: 40px; flex: none; }
  .swwrap { position: relative; }
  .sw { width: 16px; height: 16px; border-radius: 4px; border: 1px solid rgba(0, 0, 0, .15); padding: 0; }
  .sw.on { outline: 2px solid var(--text); outline-offset: 1px; }
  .pal { position: absolute; left: 0; top: 22px; z-index: 5; display: grid; grid-template-columns: repeat(4, 16px); gap: 6px; padding: 8px;
    background: var(--surface); border: 1px solid var(--line); border-radius: 8px; box-shadow: 0 6px 18px rgba(0, 0, 0, .18); }
  .kind { width: 18px; flex: none; color: var(--muted); font: italic 11px var(--mono); text-align: center; }
  input { min-width: 0; height: 26px; padding: 0 6px; border: 1px solid var(--line); border-radius: 6px; background: var(--bg); color: var(--text); font: inherit; font-size: 12px; }
  input:hover { border-color: var(--muted); }
  input:focus { outline: none; border-color: var(--accent); background: var(--bg); }
  .nm { flex: 1 1 34%; }
  .at { flex: 1 1 28%; text-align: right; font-size: 11.5px; }
  .u { width: 16px; flex: none; color: var(--muted); font-size: 11px; }
  .ph { width: 24px; }
  .mk li.focus { background: var(--accent-soft); border-radius: 6px; }
</style>
