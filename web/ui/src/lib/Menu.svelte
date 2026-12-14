<!-- Menu.svelte — a button that opens a menu below it: items {label, run, kbd?, disabled?, swatch? (two colours:
     a theme's), checked?, sub? (a line under the label, muted), ico? (an icon before it), title? (its tooltip)} (run closes the menu
     first), links {label, href, kbd?}, section headings {heading} and separators ('-'). Closed by a click outside,
     Escape, a choice, or when what is under it scrolls or the window changes; the arrows move between items. The
     list is a popover (the page's top layer: never clipped by a panel narrower than it), placed under its button
     (above when there is more room there) and kept inside the window; `fit`: as wide as its button, not wider.
     One look for every menu of the page. -->
<script>
  import Icon from './Icon.svelte';
  let { label, icon = null, items = [], align = 'left', title = '', compact = false, fit = false } = $props(); // compact: the icon alone
  let open = $state(false), box;
  // where the list goes, in the window: under the button or above it, from its left edge or to its right one
  let at = $state({ up: false, edge: 0, left: 0, right: 0, w: 0, h: 400 });
  function place() {
    const r = box.getBoundingClientRect(), below = innerHeight - r.bottom - 12, above = r.top - 12;
    const up = above > below && below < 320;
    at = { up, edge: up ? innerHeight - r.top + 6 : r.bottom + 6, left: r.left, right: innerWidth - r.right, w: r.width, h: Math.max(120, up ? above : below) };
  }
  // shown in the top layer where the browser has popovers (else where it is, fixed), and kept inside the window
  function popup(node) {
    try { node.showPopover?.(); } catch { /* shown where it is */ }
    const r = node.getBoundingClientRect();
    if (r.left < 8 || r.right > innerWidth - 8) {
      node.style.right = 'auto';
      node.style.left = `${Math.max(8, Math.min(r.left, innerWidth - 8 - r.width))}px`;
    }
  }
  const outside = (e) => { if (open && !box?.contains(e.target)) open = false; };

  function choose(it) { open = false; it.run?.(); }
  function toggle() {
    open = !open;
    if (open) place();
    if (open) queueMicrotask(() => box?.querySelector('[role=menuitem]:not(:disabled)')?.focus({ preventScroll: true }));
  }
  function nav(e) {
    if (!open) return;
    if (e.key === 'Escape') { open = false; e.stopPropagation(); return; }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    e.stopPropagation();
    const all = [...box.querySelectorAll('[role=menuitem]:not(:disabled)')], i = all.indexOf(document.activeElement);
    all[(i + (e.key === 'ArrowDown' ? 1 : all.length - 1)) % all.length]?.focus();
  }
</script>

<svelte:window onpointerdown={outside} onscrollcapture={outside} onresize={() => (open = false)} />

<div class="menuwrap" bind:this={box} onkeydown={nav} role="presentation">
  <button class="btn ghost opener" class:compact onclick={toggle} aria-haspopup="menu" aria-expanded={open} title={title || (compact ? label : '')}
          aria-label={compact ? label : null}>
    {#if icon}<Icon name={icon} size={compact ? 16 : 14} />{/if}{#if !compact}{label}<span class="caret" aria-hidden="true">▾</span>{/if}
  </button>
  {#if open}
    <div use:popup class="menu" class:fit popover="manual" role="menu" aria-label={label}
         style="max-height:{at.h}px;{at.up ? 'bottom' : 'top'}:{at.edge}px;{align === 'right' && !fit ? `right:${at.right}px` : `left:${at.left}px`};{fit ? `width:${at.w}px` : ''}">
      {#each items as it}
        {#if it === '-'}<hr />
        {:else if it.heading}<div class="heading">{it.heading}</div>
        {:else if it.href}<a role="menuitem" href={it.href} target="_blank" rel="noopener noreferrer" onclick={() => (open = false)}>{it.label}{#if it.kbd}<kbd>{it.kbd}</kbd>{/if}</a>
        {:else}<button role="menuitem" title={it.title} disabled={it.disabled} aria-checked={it.checked} onclick={() => choose(it)}>{#if it.swatch}<span class="sw" style="--a:{it.swatch[0]};--b:{it.swatch[1]}"></span>{/if}{#if it.ico}<span class="ico"><Icon name={it.ico} size={14} /></span>{/if}{#if it.sub}<span class="two"><span>{it.label}</span><small>{it.sub}</small></span>{:else}{it.label}{/if}{#if it.kbd}<kbd>{it.kbd}</kbd>{/if}</button>
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style>
  .menuwrap { position: relative; }
  .opener { display: inline-flex; align-items: center; gap: 7px; }
  .opener.compact { padding: 6px 8px; }
  .caret { font-size: 9px; color: var(--muted); margin-left: -2px; }
  /* its height is its items', each as tall as its own content: a popover's default height (fit-content) and a grid's
     rows (stretched to fill it) must not let a browser give the list the room under the button and share it out */
  .menu { position: fixed; inset: auto; z-index: 60; box-sizing: border-box; margin: 0; height: auto; min-width: 220px; max-width: calc(100vw - 16px);
    overflow-y: auto; overscroll-behavior: contain; display: grid; grid-auto-rows: max-content; align-content: start; padding: 5px; background: var(--surface); color: var(--text);
    border: 1px solid var(--line); border-radius: 10px; box-shadow: 0 8px 28px rgba(0, 0, 0, .25); font: inherit; }
  .menu.fit { min-width: 0; }
  .menu button, .menu a { display: flex; align-items: center; gap: 12px; text-align: left; padding: 3px 10px; border: 0; line-height: 18px; /* rows of 24 px */
    border-radius: 6px; background: none; font-size: 12.5px; color: var(--text); text-decoration: none; white-space: nowrap; }
  .menu button:hover:not(:disabled), .menu a:hover, .menu button:focus-visible, .menu a:focus-visible { background: var(--faint); outline: none; }
  .menu button:disabled { color: var(--muted); opacity: .6; }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 3px 2px; }
  .menu .heading { padding: 6px 10px 2px; font: 10.5px var(--mono); letter-spacing: .04em; text-transform: uppercase; color: var(--muted); }
  .menu .sw { flex: none; width: 14px; height: 14px; margin-right: -4px; border-radius: 4px; border: 1px solid var(--line);
    background: linear-gradient(135deg, var(--a) 50%, var(--b) 50%); }
  .ico { display: inline-grid; place-items: center; width: 18px; margin-right: 8px; color: var(--muted); flex: none; }
  .two { display: grid; gap: 1px; }
  .two small { font-size: 11px; color: var(--muted); white-space: normal; }
  .menu kbd { margin-left: auto; padding-left: 16px; font: 11px var(--mono); color: var(--muted); }
</style>
