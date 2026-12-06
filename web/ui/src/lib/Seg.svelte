<!-- Seg.svelte — a segmented control: a mode or a value among a few words (a fade curve, Wave /
     Spectrogram, time / samples…). `wide` fills its cell (a parameter row).
     items: [{id, label, title?, icon?, disabled?}] (an icon of icons.js before the label). -->
<script>
  import Icon from './Icon.svelte';
  let { items, value, onpick, wide = false, label = '' } = $props();
</script>

<div class="seg" class:wide role="group" aria-label={label}>
  {#each items as it (it.id)}
    <button class:on={value === it.id} aria-pressed={value === it.id} title={it.title} disabled={it.disabled} onclick={() => onpick(it.id)}>
      {#if it.icon}<Icon name={it.icon} size={13} />{/if}{it.label}
    </button>
  {/each}
</div>
