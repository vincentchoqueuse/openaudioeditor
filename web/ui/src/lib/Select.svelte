<!-- Select.svelte — a choice in a list, in place of the browser's <select> (which each browser draws its own way, and
     not in the theme's colours): a button showing the choice, and its list over the page. `options`: { value, label,
     group? (a heading above the first of each group), disabled? }; `onchange(value)` when another is chosen;
     `placeholder`: what the button says when no option has the value (a list that only acts: "A band marker…").
     Keys as a select's: arrows, Home / End, Enter or Space, Escape, letters go to the option that starts so. The
     list is a popover (the page's top layer: never clipped by the panel that scrolls it), placed under the button,
     above it when there is more room. The button's look is app.css's `.select`. -->
<script module>
  let count = 0;
</script>

<script>
  import Icon from './Icon.svelte';
  let { value, options = [], onchange, label = '', title = '', placeholder = '', class: cls = '', disabled = false } = $props();
  const id = `sel${++count}`;
  let open = $state(false), active = $state(-1), btn = $state(), list = $state();
  let at = $state({ left: 0, w: 0, top: null, bottom: null, h: 300 });
  const cur = $derived(options.findIndex((o) => o.value === value));
  let typed = '', typedAt = 0;

  function show() {
    if (disabled || !options.length) return;
    const r = btn.getBoundingClientRect(), below = innerHeight - r.bottom - 12, above = r.top - 12;
    const up = below < 220 && above > below;
    at = { left: r.left, w: r.width, top: up ? null : r.bottom + 4, bottom: up ? innerHeight - r.top + 4 : null, h: Math.max(100, up ? above : below) };
    active = cur >= 0 ? cur : options.findIndex((o) => !o.disabled);
    open = true;
    btn.focus({ preventScroll: true }); // Safari does not focus a button clicked: the keys would go nowhere
  }
  const close = () => { open = false; };
  function choose(i) {
    const o = options[i];
    if (!o || o.disabled) return;
    close();
    if (o.value !== value) onchange?.(o.value);
  }
  // the next option that can be chosen, `d` = ±1 from `from` (no wrapping, as a select's)
  function move(d, from = active) {
    for (let i = from + d; i >= 0 && i < options.length; i += d) if (!options[i].disabled) { active = i; return; }
  }
  function key(e) {
    if (!open) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(e.key)) { e.preventDefault(); e.stopPropagation(); show(); }
      return;
    }
    if (e.metaKey || e.ctrlKey) { close(); return; } // a shortcut of the page (the palette…): it is the page's
    e.stopPropagation(); // no key typed in the list is one of the page's shortcuts
    if (e.key === 'Tab') { close(); return; }
    e.preventDefault();
    const now = performance.now(), typing = now - typedAt < 700 && typed;
    if (e.key === 'Escape') close();
    else if (e.key === 'ArrowDown') move(1);
    else if (e.key === 'ArrowUp') move(-1);
    else if (e.key === 'Home' || e.key === 'PageUp') move(1, -1);
    else if (e.key === 'End' || e.key === 'PageDown') move(-1, options.length);
    else if (e.key === 'Enter' || (e.key === ' ' && !typing)) choose(active);
    else if (e.key.length === 1) {
      typed = typing ? typed + e.key : e.key;
      typedAt = now;
      const q = typed.toLowerCase(), i = options.findIndex((o) => !o.disabled && String(o.label).toLowerCase().startsWith(q));
      if (i >= 0) active = i;
    }
  }
  // the active option kept in sight (the list scrolled by hand: nothing else of the page moves)
  function see(center = false) {
    const el = list?.querySelector(`[data-i="${active}"]`);
    if (!el) return;
    const top = el.offsetTop, bottom = top + el.offsetHeight;
    if (center) list.scrollTop = top - (list.clientHeight - el.offsetHeight) / 2;
    else if (top < list.scrollTop) list.scrollTop = top - 5;
    else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight + 5;
  }
  $effect(() => { if (open && active >= 0) see(); });
  // shown in the top layer where the browser has popovers (else where it is, fixed), and kept inside the window
  function popup(node) {
    try { node.showPopover?.(); } catch { /* shown where it is */ }
    const r = node.getBoundingClientRect();
    if (r.right > innerWidth - 8) node.style.left = `${Math.max(8, innerWidth - 8 - r.width)}px`;
    see(true);
  }
  const outside = (e) => { if (open && !btn?.contains(e.target) && !list?.contains(e.target)) close(); };
</script>

<svelte:window onpointerdown={outside} onscrollcapture={outside} onresize={close} onblur={close} />

<button bind:this={btn} type="button" class="select {cls}" class:open role="combobox" aria-haspopup="listbox" aria-expanded={open}
        aria-controls={open ? id : undefined} aria-activedescendant={open && active >= 0 ? `${id}-${active}` : undefined}
        aria-label={label} {title} {disabled} onclick={() => (open ? close() : show())} onkeydown={key}>
  <span class="sel-label" class:ph={cur < 0}>{cur >= 0 ? options[cur].label : placeholder}</span><Icon name="chevdown" size={12} />
</button>
{#if open}
  <div bind:this={list} use:popup {id} class="sel-list" popover="manual" role="listbox" aria-label={label}
       style="left:{at.left}px;min-width:{at.w}px;max-height:{at.h}px;{at.top != null ? `top:${at.top}px` : `bottom:${at.bottom}px`}">
    {#each options as o, i}
      {#if o.group && o.group !== options[i - 1]?.group}<div class="sel-group" role="presentation">{o.group}</div>{/if}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div id="{id}-{i}" data-i={i} class="sel-opt" class:active={i === active} role="option" tabindex="-1" aria-selected={i === cur}
           aria-disabled={o.disabled || undefined} onpointerdown={(e) => e.preventDefault()}
           onpointermove={() => { if (!o.disabled && active !== i) active = i; }} onclick={() => choose(i)}>
        <span class="tick">{#if i === cur}<Icon name="check" size={12} />{/if}</span>{o.label}
      </div>
    {/each}
  </div>
{/if}

<style>
  .sel-list { position: fixed; inset: auto; z-index: 60; box-sizing: border-box; margin: 0; padding: 5px; overflow-y: auto; overscroll-behavior: contain;
    background: var(--surface); color: var(--text); border: 1px solid var(--line); border-radius: min(var(--radius), 10px);
    box-shadow: 0 8px 28px rgba(0, 0, 0, .25); font: inherit; font-size: 12px; font-variant-numeric: tabular-nums; }
  .sel-opt { display: flex; align-items: center; gap: 6px; padding: 5px 12px 5px 6px; line-height: 18px; /* rows of 28 px, as a menu's */ border-radius: min(var(--radius), 6px); white-space: nowrap;
    cursor: default; user-select: none; -webkit-user-select: none; }
  .sel-opt.active { background: var(--faint); }
  .sel-opt[aria-selected='true'] { color: var(--accent); }
  .sel-opt[aria-disabled='true'] { color: var(--muted); opacity: .6; }
  .tick { flex: none; display: inline-grid; place-items: center; width: 14px; height: 14px; }
  .sel-group { padding: 8px 10px 3px 26px; font-size: 10.5px; letter-spacing: .04em; text-transform: uppercase; color: var(--muted); }
</style>
