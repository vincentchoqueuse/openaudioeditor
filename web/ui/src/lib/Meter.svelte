<!-- Meter.svelte — a labelled bar meter of the top bar: the output peak. `value` 0..1 fills the
     bar, `text` is read after it, `hot` turns both red. -->
<script>
  let { label, value, text, hot = false, title = '' } = $props();
</script>

<div class="meter" class:hot {title}>
  {#if label}<span class="mlabel">{label}</span>{/if}
  <div class="track"><div class="fill" style="width:{Math.min(1, Math.max(0, value)) * 100}%"></div></div>
  <span class="mono mval">{text}</span>
</div>
