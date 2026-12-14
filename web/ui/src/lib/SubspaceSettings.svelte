<!-- SubspaceSettings.svelte — the model of the subspace methods (MUSIC, root-MUSIC, ESPRIT), shared by their
     time-frequency views and the Spectrum's lines: the covariance size m (longer snapshots: finer, slower, fewer
     of them in a segment) and the number of sinusoids, from the eigenvalues (MDL, AIC) or set. -->
<script>
  import Seg from './Seg.svelte';
  import Select from './Select.svelte';
  import { COV_SIZES, ORDERS } from './methods.js';

  // sp: the representation's settings (subM, order, sines); len: the samples analysed (snapshots = len − m + 1)
  let { sp, len = 0, defaultM = 32 } = $props();
  const maxSines = $derived(Math.max(1, Math.floor(((sp.subM ?? defaultM) - 2) / 2)));
</script>

<div class="ptable">
  <div class="param" class:changed={(sp.subM ?? defaultM) !== defaultM} title="Size m of a band's covariance matrix (the snapshots' length, in the band's decimated samples): larger = finer and able to hold more sinusoids (up to (m − 2)/2), slower (∝ m³), and fewer snapshots averaged">
    <span class="label">Covariance</span>
    <Select value={sp.subM ?? defaultM} label="Covariance size" options={COV_SIZES.filter((k) => !len || k <= len / 2).map((k) => ({ value: k, label: `m = ${k}` }))}
            onchange={(v) => { sp.subM = v; if (sp.sines > Math.floor((sp.subM - 2) / 2)) sp.sines = Math.floor((sp.subM - 2) / 2); }} />
  </div>
  {#if len}
    <div class="param" title="Snapshots averaged in the covariance: n − m + 1 (more: a steadier estimate)">
      <span class="label">Snapshots</span>
      <span class="cell mono">{Math.max(0, len - (sp.subM ?? defaultM) + 1)}</span>
    </div>
  {/if}
  <div class="param" title="How many sinusoids the signal subspace holds (2 dimensions each)">
    <span class="label">Sinusoids</span>
    <div class="cell"><Seg wide items={ORDERS} value={sp.order ?? 'mdl'} onpick={(id) => (sp.order = id)} label="Number of sinusoids" /></div>
  </div>
  {#if sp.order === 'set'}
    <div class="param" class:changed={sp.sines !== 4}>
      <span class="label" role="button" tabindex="-1" ondblclick={() => (sp.sines = 4)}>Count</span>
      <span class="rng"><input type="range" min="1" max={maxSines} step="1" value={Math.min(sp.sines ?? 4, maxSines)} style="--p:{((Math.min(sp.sines ?? 4, maxSines) - 1) / Math.max(1, maxSines - 1)) * 100}%" aria-label="Number of sinusoids"
        oninput={(e) => (sp.sines = +e.target.value)} ondblclick={() => (sp.sines = 4)} /></span>
      <span class="val mono">{Math.min(sp.sines ?? 4, maxSines)}</span>
    </div>
  {/if}
</div>
