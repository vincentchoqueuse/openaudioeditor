<!-- AnalysisPanel.svelte — the views' settings in the panel on the right (V, or a representation's gear), as a Figma section: the representations stacked in
     the middle (reps.js), in their order, one item each: folded, its kind, name and settings in one row; up, down and
     − (remove it) on hover; unfolded, its settings, live (or by a click on its head in the middle). Add a view, on
     top as the Effects tab's Add effect (the palette, the views only: reps.js VIEW_KINDS), adds one at the bottom: any time-frequency method, the empirical modes, the spectrum (with its subspace lines:
     MUSIC, root-MUSIC, ESPRIT), the cepstrum. The spectrum's and the cepstrum's settings open on a drawing of their
     frames (SpectrumFrames), then what they share (FramesSettings). -->
<script>
  import { session as s } from './session.svelte.js';
  import Icon from './Icon.svelte';
  import Seg from './Seg.svelte';
  import AnalysisSettings from './AnalysisSettings.svelte';
  import SubspaceSettings from './SubspaceSettings.svelte';
  import SpectrumFrames from './SpectrumFrames.svelte';
  import FramesSettings from './FramesSettings.svelte';
  import InstSettings from './InstSettings.svelte';
  import { spectrumScopes, QMAXES } from './reps.js';
  import { SCALES } from './freqscale.js';
  import { dbRef, dbRefLong } from './units.js';
  import { repName, repIcon, repSummary, LINE_METHODS } from './reps.js';

  const f = $derived(s.file);
  const rate = $derived(f?.rate ?? 44100);
</script>

<section class="is">
  <div class="addrow">
    <button class="addmain" onclick={() => s.openPalette('view')} title="Add a view under the others: find it by typing a few letters of its name">
      <Icon name="plus" size={14} /><span>Add a view</span>
    </button>
  </div>
  <header class="is-head">
    <span class="grow">Under the waveform</span>
  </header>
  {#each s.reps as r, i (r.id)}
    {@const open = s.repOpen === r.id}
    <div class="item" class:open>
      <div class="item-row">
        <button class="fold" onclick={() => s.toggleRep(r.id)} aria-expanded={open} title="{open ? 'Fold' : 'Unfold'} {repName(r)}">
          <span class="chev"><Icon name="chevright" size={11} /></span>
          <span class="ic"><Icon name={repIcon(r)} size={12} /></span>
          <span class="nm">{repName(r)}</span>
          <span class="sm">{repSummary(r, rate, f?.channels ?? 1)}</span>
        </button>
        <span class="acts">
          <button class="ibtn" disabled={i === 0} onclick={() => s.moveRep(r.id, -1)} aria-label="Move {repName(r)} up" title="Up"><Icon name="up" size={13} /></button>
          <button class="ibtn" disabled={i === s.reps.length - 1} onclick={() => s.moveRep(r.id, 1)} aria-label="Move {repName(r)} down" title="Down"><Icon name="down" size={13} /></button>
          <button class="ibtn danger" onclick={() => s.removeRep(r.id)} aria-label="Remove {repName(r)}" title="Remove it"><Icon name="minus" size={14} /></button>
        </span>
      </div>
      {#if open}
        <div class="item-body">
          {#if r.kind === 'tf' || r.kind === 'modes'}
            <AnalysisSettings sp={r} status={s.repStatus[r.id]} onreset={() => s.resetRep(r.id)} />
          {:else if r.kind === 'inst'}
            <InstSettings {r} />
          {:else if r.kind === 'cepstrum'}
            {#if f}{@const sc = spectrumScopes(f, r)[0]}<SpectrumFrames n={r.n} window={r.window} overlap={r.overlap ?? 0.5} rate={f.rate} len={Math.min(sc.b - sc.a, 48000 * 120)} />{/if}
            <FramesSettings {r} />
            <div class="ptable">
              <div class="param" title="The quefrencies shown: a period of 20 ms is a fundamental of 50 Hz">
                <span class="label">Up to</span>
                <div class="cell"><Seg wide items={QMAXES} value={r.qmax ?? 25} onpick={(id) => (r.qmax = id)} label="Quefrency up to" /></div>
              </div>
            </div>
          {:else if r.kind === 'spectrum'}
            {#if f}{@const sc = spectrumScopes(f, r)[0]}<SpectrumFrames n={r.n} window={r.window} overlap={r.overlap ?? 0.5} rate={f.rate} len={Math.min(sc.b - sc.a, 48000 * 120)} />{/if}
            <FramesSettings {r} />
            <div class="ptable">
              <div class="param" title="Welch average of overlapping frames, no detrending, in {f ? dbRef(f) : 'dBFS'}{r.density ? '/Hz' : ''}. Power: a sinusoid of amplitude A reads 20·log10(A), whatever the frame (noise reads lower the longer the frame). Density: power per hertz, for noise (a level that does not depend on the frame; sinusoids then read higher the longer the frame)">
                <span class="label">Levels</span>
                <div class="cell"><Seg wide items={[{ id: false, label: 'Power' }, { id: true, label: 'Density' }]} value={!!r.density} onpick={(id) => (r.density = id)} label="Levels" /></div>
              </div>
              <div class="param" title="The frequency axis. Linear, from 0 Hz: the harmonics of a periodic sound are evenly apart. Log: an octave is the same width everywhere, as the ear hears">
                <span class="label">Axis</span>
                <div class="cell"><Seg wide items={SCALES.slice(0, 2)} value={r.scale ?? 1} onpick={(id) => (r.scale = id)} label="Frequency axis" /></div>
              </div>
            </div>
            <h3 class="sub">Lines (high resolution)</h3>
            <div class="ptable">
              <div class="param" title="A model of sinusoids in white noise, fitted to the central 16384 samples, at most, of what is analysed, band by band (each brought down and decimated, so partials close together are told apart): its lines (frequency, level, decay) and the MUSIC pseudospectrum, drawn over the spectrum">
                <span class="label">Method</span>
                <div class="cell"><Seg wide items={LINE_METHODS} value={r.lines ?? 'off'} onpick={(id) => (r.lines = id)} label="Lines" /></div>
              </div>
            </div>
            {#if (r.lines ?? 'off') !== 'off'}
              <SubspaceSettings sp={r} defaultM={64} />
            {/if}
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <p class="is-empty">No view</p>
  {/each}
</section>

<style>
  .scope { margin-top: 6px; font-size: 11px; }
</style>
