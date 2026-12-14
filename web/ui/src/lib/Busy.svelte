<!-- Busy.svelte — that something is being computed, and what: a thin bar running under the top bar, and a word at the
     bottom of the view ("Computing the spectrogram…", "Running the code…"), shown once a request has lasted 300 ms (the quick ones,
     drawing while scrolling, never show it). It counts the time spent, so a long computation reads as going on. -->
<script>
  import { session as s } from './session.svelte.js';

  // what each request of the engine is, in words (those not listed: no word, the bar alone)
  const WORDS = {
    tile: 'Computing the view', modes: 'Decomposing into modes (EMD)', spectrum: 'Computing the spectrum', subspace: 'Fitting the lines (MUSIC / ESPRIT)',
    effect: 'Applying the effect', setEffect: 'Applying the effect', removeOp: 'Updating', setCrop: 'Cropping', openWav: 'Opening the file', openPcm: 'Opening', decode: 'Reading the sound', beats: 'Finding the tempo and the beats', notes: 'Reading the notes (pYIN)', video: 'Reading the sound of the video',
    exportWav: 'Exporting', resample: 'Resampling', exportOpus: 'Exporting (Opus)', edit: 'Editing', filterDesign: 'Designing the filter',
    restore: 'Bringing back your sounds', undo: 'Undoing', redo: 'Redoing', peaks: 'Drawing', samples: 'Drawing', basePeaks: 'Drawing',
  };
  let now = $state(performance.now());
  $effect(() => {
    if (!s.work.length && !s.formula?.busy) return;
    const t = setInterval(() => (now = performance.now()), 100);
    return () => clearInterval(t);
  });
  const slow = $derived.by(() => {
    const w = s.work.filter((x) => now - x.t0 > 300);
    if (s.formula?.busy) w.push({ op: 'code', t0: s.formula.t0 ?? now });
    return w;
  });
  const first = $derived(slow.length ? slow.reduce((a, b) => (a.t0 < b.t0 ? a : b)) : null);
  // while the page opens the editor's place says what is going on: the bar alone here
  const word = $derived(!first || s.booting ? '' : first.op === 'code' ? 'Running the code' : WORDS[first.op] ?? 'Computing');
  const secs = $derived(first ? (now - first.t0) / 1000 : 0);
</script>

{#if first}
  <div class="busy" role="progressbar" aria-label={word || 'Opening'} aria-busy="true">
    <div class="bar"><span></span></div>
    {#if word}<span class="w mono">{word}…{secs >= 1 ? ` ${secs.toFixed(secs < 10 ? 1 : 0)} s` : ''}{slow.length > 1 ? ` · ${slow.length} tasks` : ''}</span>{/if}
  </div>
{/if}

<style>
  .busy { position: fixed; top: var(--topbar-h, 49px); left: 0; right: 0; z-index: 25; pointer-events: none; }
  .bar { height: 2px; overflow: hidden; background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .bar span { display: block; width: 30%; height: 100%; background: var(--accent); animation: run 1.1s ease-in-out infinite; }
  @keyframes run { from { transform: translateX(-100%); } to { transform: translateX(340%); } }
  .w { position: fixed; left: calc(var(--side-w, 232px) + 16px); bottom: 14px; padding: 3px 10px; border-radius: 6px; font-size: 11px; color: var(--muted);
    background: color-mix(in srgb, var(--surface) 90%, transparent); box-shadow: 0 0 0 1px var(--line); }
  @media (max-width: 900px) { .w { left: 12px; } }
  @media (prefers-reduced-motion: reduce) { .bar span { animation-duration: 3s; } }
</style>
