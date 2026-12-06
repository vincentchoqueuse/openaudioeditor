<!-- MarkerTools.svelte — the marker tools, in the editor's bar beside Before (as a drawing tool's): Select (the views' own
     gestures), then a tool per kind of marker — Time and Interval on the waveform and the time-frequency views,
     Frequency and Band on the time-frequency views and the spectrum: a click adds one, a drag draws an interval or a
     band (markertools.js). With any tool, a marker's end is dragged to move it. The markers are the session's, so
     the Markers tab follows (and the marker picked is outlined in both). A tool clicked again, or Escape: Select. -->
<script>
  import { session as s } from './session.svelte.js';
  import Icon from './Icon.svelte';
  import { TOOLS } from './markertools.js';

  const pick = (id) => { s.markerTool = s.markerTool === id ? null : id; };
  const tips = {
    time: 'Time marker: click on the waveform or a time-frequency view',
    range: 'Interval: drag across the waveform or a time-frequency view',
    freq: 'Frequency marker: click on a time-frequency view or the spectrum',
    band: 'Band: drag across the frequencies of a time-frequency view or the spectrum',
  };
</script>

<div class="mtools" role="toolbar" aria-label="Marker tools">
  {#each TOOLS as t, i (t.label)}
    {#if i === 1}<span class="sep"></span>{/if}
    <button class:on={s.markerTool === t.id} aria-pressed={s.markerTool === t.id} aria-label={t.label} onclick={() => pick(t.id)}
            title={t.id ? `${tips[t.id]} · a marker's end: drag it` : 'Select: the views\' own gestures (Escape)'}>
      <Icon name={t.icon} size={14} />
    </button>
  {/each}
  <span class="sep"></span>
  <button aria-label="The markers' list" title="The markers: the list in the panel (K)" class:on={s.stage === 'markers'} onclick={() => (s.stage = 'markers')}>
    <Icon name="marker" size={14} />{#if s.file?.markers?.length}<span class="n mono">{s.file.markers.length}</span>{/if}
  </button>
</div>

<style>
  .mtools { display: inline-flex; align-items: center; gap: 1px; padding: 2px; border-radius: 8px; background: var(--faint); }
  button { position: relative; display: grid; place-items: center; width: 26px; height: 26px; border-radius: 6px; color: var(--muted); padding: 0; border: 0; background: none; }
  button:hover { color: var(--text); background: var(--surface); }
  button.on { color: var(--accent); background: var(--accent-soft); }
  .sep { width: 1px; height: 16px; margin: 0 3px; background: var(--line); }
  .n { position: absolute; right: 1px; bottom: 1px; font-size: 8.5px; color: var(--muted); }
</style>
