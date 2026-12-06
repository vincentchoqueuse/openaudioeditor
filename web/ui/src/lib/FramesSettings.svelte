<!-- FramesSettings.svelte — what the spectrum and the cepstrum share, as rows of their settings: what is analysed
     (On: the selection, else the whole sound; the whole sound; interval markers, ticked by name), the frame (its
     bin width), the window, the overlap of the frames, and the channel of a stereo sound. -->
<script>
  import { session as s } from './session.svelte.js';
  import Seg from './Seg.svelte';
  import { SCOPES, FRAMES, SPECTRUM_WINDOWS, CHANNELS, OVERLAPS } from './reps.js';

  let { r } = $props();
  const f = $derived(s.file);
  const rate = $derived(f?.rate ?? 44100);
</script>

<div class="ptable">
  <div class="param" title="What is analysed: the selection (else the whole sound), the whole sound, or interval markers — one curve each, to compare them on the same axes">
    <span class="label">On</span>
    <div class="cell"><Seg wide items={SCOPES} value={r.scope ?? 'sel'} onpick={(id) => (r.scope = id)} label="Analysed" /></div>
  </div>
  {#if (r.scope ?? 'sel') === 'ranges'}
    {@const rs = (f?.markers ?? []).filter((m) => m.kind === 'range')}
    <div class="param ranges">
      <span class="label">Intervals</span>
      <div class="cell rlist">
        {#each rs as m (m.id)}
          <label class="rk"><input type="checkbox" checked={(r.ranges ?? []).includes(m.name)}
            onchange={(e) => (r.ranges = e.target.checked ? [...(r.ranges ?? []), m.name] : (r.ranges ?? []).filter((x) => x !== m.name))} />
            <i style="background:{m.color}"></i>{m.name}</label>
        {:else}
          <span class="muted small" title="Select a part and press M, or add one in the Markers tab">No interval marker</span>
        {/each}
      </div>
    </div>
  {/if}
  <div class="param" title="Longer frames: finer in frequency (the bin width is shown), fewer frames averaged">
    <span class="label">Frame</span>
    <select class="select" value={r.n} onchange={(e) => (r.n = +e.target.value)} aria-label="Frame">
      {#each FRAMES as k}<option value={k}>{k} · {(rate / k).toFixed(1)} Hz</option>{/each}
    </select>
  </div>
  <div class="param">
    <span class="label">Window</span>
    <div class="cell"><Seg wide items={SPECTRUM_WINDOWS} value={r.window} onpick={(id) => (r.window = id)} label="Window" /></div>
  </div>
  <div class="param" title="What two neighbouring frames share: more overlap averages more frames (a steadier curve), at more work; 50 % suits Hann, 75 % Blackman-Harris">
    <span class="label">Overlap</span>
    <div class="cell"><Seg wide items={OVERLAPS} value={r.overlap ?? 0.5} onpick={(id) => (r.overlap = id)} label="Overlap" /></div>
  </div>
  {#if (f?.channels ?? 1) > 1}
    <div class="param">
      <span class="label">Channel</span>
      <div class="cell"><Seg wide items={CHANNELS} value={r.chan ?? -1} onpick={(id) => (r.chan = id)} label="Channel" /></div>
    </div>
  {/if}
</div>

<style>
  .rlist { display: flex; flex-wrap: wrap; gap: 4px 12px; padding: 4px 0; }
  .rk { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; cursor: pointer; }
  .rk i { width: 10px; height: 10px; border-radius: 2px; }
</style>
