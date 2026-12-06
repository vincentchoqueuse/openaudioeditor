<!-- CropCard.svelte — the crop, as the first card of the Effects stack, there for every sound from a file (it is done
     first: the effects under it are done again on what it keeps, each staying where it was on the sound). Folded:
     Crop and the part kept. Unfolded: its start and end typed, the selection or the whole file in one click. Its
     ends are the Start and End flags on the waveform (Waveform, `crop`). Not destructive. -->
<script>
  import { session as s } from './session.svelte.js';
  import Icon from './Icon.svelte';
  import { fmtTime, parseTime } from './timefmt.js';
  import { blurOnEnter as enter } from './fields.js';

  const f = $derived(s.file);
  let open = $state(false);
  const full = $derived(f?.full ?? f?.length ?? 0);
  const crop = $derived(f?.crop ?? [0, full]);
  const cropped = $derived(crop[0] > 0 || crop[1] < full);
  const t = (fr) => fmtTime(fr, f.rate, s.unit);

  // a typed bound: kept when it reads as a time inside the file and leaves a range, else the field shows the old one
  function bound(which, e) {
    const v = parseTime(e.target.value, f.rate, s.unit);
    const a = which === 0 ? v : crop[0], b = which === 1 ? v : crop[1];
    if (v === null || a < 0 || b > full || a >= b) { e.target.value = t(crop[which]); return; }
    s.setCrop(a, b);
  }
</script>

<div class="item crop" class:open class:whole={!cropped}>
  <div class="item-row">
    <button class="fold" onclick={() => (open = !open)} aria-expanded={open} title="{open ? 'Fold' : 'Unfold'} Crop (its ends: the flags on the waveform)">
      <span class="chev"><Icon name="chevright" size={11} /></span>
      <span class="ic"><Icon name="selrange" size={12} /></span>
      <span class="nm">Crop</span>
      <span class="sm">{cropped ? `${t(crop[0])} – ${t(crop[1])}` : 'the whole file'}</span>
    </button>
  </div>
  {#if open}
    <div class="item-body">
      <div class="irow">
        <span class="lab">Keep</span>
        <span class="fpair">
          <span class="fld bare">{#key crop[0]}<input class="ff mono" value={t(crop[0])} onchange={(e) => bound(0, e)} onkeydown={enter} aria-label="Start" title="Start" />{/key}</span>
          <span class="fld bare">{#key crop[1]}<input class="ff mono" value={t(crop[1])} onchange={(e) => bound(1, e)} onkeydown={enter} aria-label="End" title="End" />{/key}</span>
          <button class="ibtn" disabled={!f.sel} onclick={s.cropToSelection} title="The selection" aria-label="Crop to the selection"><Icon name="selrange" size={14} /></button>
          <button class="ibtn" disabled={!cropped} onclick={s.uncrop} title="The whole file" aria-label="Whole file"><Icon name="wholefile" size={14} /></button>
        </span>
      </div>
    </div>
  {/if}
</div>
