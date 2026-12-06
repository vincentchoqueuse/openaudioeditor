<!-- EmdSettings.svelte — the settings of an empirical mode decomposition (sp: the modes' lanes or the Hilbert-Huang
     spectrum): the kind (EMD, EEMD, CEEMDAN), when a mode's sifting stops, the noise of the noise-assisted kinds and
     the number of modes. Every change decomposes again. -->
<script>
  import Seg from './Seg.svelte';
  import { EMD_KINDS, SIFTINGS, SIFT_COUNTS, TRIALS, MAX_MODES } from './methods.js';
  import { EMD_DEFAULTS } from './reps.js';

  let { sp } = $props();
  const kind = $derived(EMD_KINDS.find((k) => k.id === sp.emd) ?? EMD_KINDS[0]);
  const sift = $derived(SIFTINGS.find((k) => k.id === sp.sift) ?? SIFTINGS[1]);

  function pickSift(id) {
    sp.sift = id;
    const counts = SIFT_COUNTS[id];
    if (counts && !counts.includes(sp.siftK)) sp.siftK = id === 2 ? 4 : 10;
  }
</script>

<h3 class="sub">Decomposition</h3>
<Seg wide items={EMD_KINDS} value={sp.emd} onpick={(id) => (sp.emd = id)} label="Decomposition" />

<h3 class="sub">Sifting</h3>
<div class="ptable">
  <div class="param" title="When the sifting of a mode stops">
    <span class="label">Stop</span>
    <div class="cell"><Seg wide items={SIFTINGS} value={sp.sift} onpick={pickSift} label="When the sifting stops" /></div>
  </div>
  {#if SIFT_COUNTS[sp.sift]}
    <div class="param" class:changed={sp.siftK !== (sp.sift === 2 ? 4 : 10)}>
      <span class="label">{sp.sift === 2 ? 'S' : 'Siftings'}</span>
      <select class="select" value={sp.siftK} onchange={(e) => (sp.siftK = +e.target.value)} aria-label={sp.sift === 2 ? 'S-number' : 'Siftings per mode'}>
        {#each SIFT_COUNTS[sp.sift] as k}<option value={k}>{k}</option>{/each}
      </select>
    </div>
  {/if}
  <div class="param" class:changed={sp.maxModes !== EMD_DEFAULTS.maxModes} title="Stop after this many modes; what is left goes to the trend">
    <span class="label">Modes</span>
    <select class="select" value={sp.maxModes} onchange={(e) => (sp.maxModes = +e.target.value)} aria-label="Modes at most">
      {#each MAX_MODES as k}<option value={k}>{k ? `at most ${k}` : 'all'}</option>{/each}
    </select>
  </div>
</div>

{#if sp.emd > 0}
  <h3 class="sub">Noise</h3>
  <div class="ptable">
    <div class="param" class:changed={sp.trials !== EMD_DEFAULTS.trials} title="Noisy copies averaged: more is cleaner, and as many times slower">
      <span class="label">Trials</span>
      <select class="select" value={sp.trials} onchange={(e) => (sp.trials = +e.target.value)} aria-label="Trials">
        {#each TRIALS as k}<option value={k}>{k}</option>{/each}
      </select>
    </div>
    <div class="param" class:changed={sp.noise !== EMD_DEFAULTS.noise} title="The added noise's standard deviation, relative to the sound's (0.2 is the usual choice)">
      <span class="label" role="button" tabindex="-1" ondblclick={() => (sp.noise = EMD_DEFAULTS.noise)}>Level ε</span>
      <span class="rng"><input type="range" min="0.02" max="1" step="0.01" value={sp.noise} style="--p:{((sp.noise - 0.02) / 0.98) * 100}%" aria-label="Noise level ε"
        oninput={(e) => (sp.noise = +e.target.value)} ondblclick={() => (sp.noise = EMD_DEFAULTS.noise)} /></span>
      <span class="val mono">{sp.noise.toFixed(2)}</span>
    </div>
  </div>
{/if}

<style>
  .hint { margin: 6px 0 0; }
</style>
