<!-- ContextMenu.svelte — a right-click menu where the pointer is: items { label, kbd?, run, disabled? } or 'sep'.
     An item run, a click elsewhere, Escape or a scroll closes it (onclose). Kept inside the window. -->
<script>
  let { x, y, items, onclose } = $props();
  let el = $state(), at = $state({ x: 0, y: 0 });

  $effect(() => {
    if (!el) return;
    const r = el.getBoundingClientRect();
    at = { x: Math.min(x, innerWidth - r.width - 6), y: Math.min(y, innerHeight - r.height - 6) };
    el.querySelector('button:not(:disabled)')?.focus();
    const away = (e) => { if (!el.contains(e.target)) onclose(); };
    const key = (e) => { if (e.key === 'Escape') { e.stopPropagation(); onclose(); } };
    addEventListener('pointerdown', away, true);
    addEventListener('keydown', key, true);
    addEventListener('wheel', onclose, { passive: true });
    addEventListener('blur', onclose);
    return () => {
      removeEventListener('pointerdown', away, true);
      removeEventListener('keydown', key, true);
      removeEventListener('wheel', onclose);
      removeEventListener('blur', onclose);
    };
  });
</script>

<div class="ctx menu" role="menu" bind:this={el} style="left:{at.x || x}px;top:{at.y || y}px" oncontextmenu={(e) => e.preventDefault()}>
  {#each items as it, i (i)}
    {#if it === 'sep'}<hr />
    {:else}
      <button role="menuitem" disabled={it.disabled} onclick={() => { onclose(); it.run(); }}>
        <span class="lbl">{it.label}</span>{#if it.kbd}<kbd>{it.kbd}</kbd>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .ctx { position: fixed; z-index: 60; min-width: 210px; display: grid; padding: 5px; background: var(--surface); border: 1px solid var(--line);
    border-radius: 10px; box-shadow: 0 8px 28px rgba(0, 0, 0, .25); }
  .ctx button { display: flex; align-items: center; gap: 16px; padding: 6px 10px; border: 0; border-radius: 6px; background: none;
    font-size: 12.5px; color: var(--text); text-align: left; white-space: nowrap; }
  .ctx button:hover:not(:disabled), .ctx button:focus-visible { background: var(--faint); outline: none; }
  .ctx button:disabled { color: var(--muted); opacity: .6; }
  .lbl { flex: 1; }
  kbd { font: 10.5px var(--mono); color: var(--muted); }
  hr { border: 0; border-top: 1px solid var(--line); margin: 4px 2px; }
</style>
