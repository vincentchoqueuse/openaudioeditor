<!-- InstSettings.svelte — the settings of the Instantaneous view (r: its representation): how one component is
     demodulated (the analytic signal, or the Teager-Kaiser operator), which component (the whole sound, or a band
     of frequencies: typed, or a band marker's), the frequency axis, and the channel of a stereo sound. Every change
     computes again. -->
<script>
  import { session as s } from './session.svelte.js';
  import Seg from './Seg.svelte';
  import { DEMODS, CHANNELS } from './reps.js';
  import { SCALES } from './freqscale.js';
  import { parseFreq, fmtFreq } from './timefmt.js';
  import { blurOnEnter as enter } from './fields.js';

  let { r } = $props();
  const f = $derived(s.file);
  const ny = $derived((f?.rate ?? 44100) / 2);
  const banded = $derived(r.hi > 0);
  const bands = $derived((f?.markers ?? []).filter((m) => m.kind === 'band'));
  const WHAT = [{ id: false, label: 'All', title: 'The whole sound: right for a single tone or voice, meaningless for a mix' }, { id: true, label: 'Band', title: 'One component: only the frequencies between two bounds' }];
  function setBand(on) {
    if (on === banded) return;
    if (on) { r.lo = Math.min(200, ny / 4); r.hi = Math.min(2000, ny); } else { r.lo = 0; r.hi = 0; }
  }
  // a bound typed (1.5k understood), kept in order and under Nyquist
  function type(which, e) {
    const v = parseFreq(e.target.value);
    if (Number.isFinite(v) && v >= 0) {
      if (which === 'lo') r.lo = Math.min(v, r.hi * 0.99);
      else r.hi = Math.min(ny, Math.max(v, r.lo * 1.01, 1));
    }
    e.target.value = fmtFreq(which === 'lo' ? r.lo : r.hi);
  }
  function fromMarker(e) {
    const m = bands.find((x) => String(x.id) === e.target.value);
    if (m) { r.lo = m.at; r.hi = Math.min(ny, m.to); }
    e.target.value = '';
  }
</script>

<div class="ptable">
  <div class="param" title="How the amplitude and the frequency are told apart">
    <span class="label">Method</span>
    <div class="cell"><Seg wide items={DEMODS} value={r.demod ?? 0} onpick={(id) => (r.demod = id)} label="Demodulation" /></div>
  </div>
  <div class="param" title="An instantaneous frequency means something for one component at a time: a band picks it">
    <span class="label">On</span>
    <div class="cell"><Seg wide items={WHAT} value={banded} onpick={setBand} label="What is demodulated" /></div>
  </div>
  {#if banded}
    <div class="param" title="The band kept (its edges fade over a tenth of its width)">
      <span class="label">Band</span>
      <span class="cell two">
        <input class="fld mono" value={fmtFreq(r.lo)} onchange={(e) => type('lo', e)} onkeydown={enter} aria-label="Lowest frequency of the band" spellcheck="false" />
        <span class="muted">–</span>
        <input class="fld mono" value={fmtFreq(r.hi)} onchange={(e) => type('hi', e)} onkeydown={enter} aria-label="Highest frequency of the band" spellcheck="false" />
      </span>
    </div>
    {#if bands.length}
      <div class="param" title="Take the bounds of a band marker (drawn on a time-frequency view or the spectrum)">
        <span class="label">From</span>
        <select class="select" onchange={fromMarker} aria-label="Bounds from a band marker">
          <option value="">a band marker…</option>
          {#each bands as m (m.id)}<option value={m.id}>{m.name} · {s.markerText(m)}</option>{/each}
        </select>
      </div>
    {/if}
  {/if}
  <div class="param">
    <span class="label">Axis</span>
    <div class="cell"><Seg wide items={SCALES.slice(0, 2)} value={r.scale ?? 0} onpick={(id) => (r.scale = id)} label="Frequency axis" /></div>
  </div>
  {#if (f?.channels ?? 1) > 1}
    <div class="param">
      <span class="label">Channel</span>
      <div class="cell"><Seg wide items={CHANNELS} value={r.chan ?? -1} onpick={(id) => (r.chan = id)} label="Channel" /></div>
    </div>
  {/if}
</div>

<style>
  .two { display: flex; align-items: center; gap: 6px; }
  .fld { flex: 1; min-width: 0; height: 26px; padding: 0 7px; border: 1px solid var(--line); border-radius: 6px; background: var(--bg); color: var(--text); font-size: 12px; }
  .fld:focus { outline: none; border-color: var(--accent); }
</style>
