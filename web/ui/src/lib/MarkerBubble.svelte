<!-- MarkerBubble.svelte — a marker edited where it is: a click on one on a view (its line, its ends or its name)
     opens this bubble beside the pointer (`session.markerEdit`); a double-click opens it with the name to type.
     Its colour, its name, its place (times as the editor writes them, Hz for frequencies), go to it (a time: the
     cursor there; an interval: selected), remove it. A field commits on Enter or when left; Escape, a click
     elsewhere or Delete (outside a field: the marker removed) closes it. The Markers tab shows the same markers. -->
<script>
  import { session as s } from './session.svelte.js';
  import { COLORS, isTime, isPair, valueText } from './markers.js';
  import { blurOnEnter as enter } from './fields.js';
  import Icon from './Icon.svelte';

  const ed = $derived(s.markerEdit);
  const f = $derived(s.file);
  const m = $derived(ed && f?.markers?.find((x) => x.id === ed.id));
  let el = $state(), nameEl = $state(), pos = $state({ x: 0, y: 0 });
  const show = (v) => valueText(m.kind, v, f.rate, s.unit);
  const close = () => (s.markerEdit = null);

  // placed beside the pointer, inside the window; the name focused when asked (a double-click)
  $effect(() => {
    if (!el || !ed) return;
    const r = el.getBoundingClientRect();
    pos = { x: Math.max(6, Math.min(ed.x + 12, innerWidth - r.width - 6)), y: Math.max(6, Math.min(ed.y + 12, innerHeight - r.height - 6)) };
    if (ed.name && nameEl) { nameEl.focus(); nameEl.select(); }
  });
  // closed by a click elsewhere, Escape, or another sound
  $effect(() => {
    if (!ed) return;
    const away = (e) => { if (el && !el.contains(e.target)) close(); };
    const key = (e) => {
      if (e.key === 'Escape') { e.stopPropagation(); close(); }
      else if ((e.key === 'Delete' || e.key === 'Backspace') && !/^(INPUT|TEXTAREA)$/.test(e.target?.tagName)) { e.preventDefault(); e.stopPropagation(); remove(); }
    };
    const t = setTimeout(() => addEventListener('pointerdown', away, true)); // not the click that opened it
    addEventListener('keydown', key, true);
    return () => { clearTimeout(t); removeEventListener('pointerdown', away, true); removeEventListener('keydown', key, true); };
  });
  $effect(() => { if (ed && !m) close(); });

  function place(which, e) {
    s.placeMarker(m, which, e.target.value);
    e.target.value = show(which === 'to' ? m.to : m.at);
  }
  function remove() { const id = m.id; close(); s.markerFocus = id; s.removeFocusedMarker(); }
</script>

{#if m}
  <div class="bubble" bind:this={el} role="dialog" aria-label="Marker {m.name}" style="left:{pos.x || ed.x + 12}px;top:{pos.y || ed.y + 12}px;--c:{m.color}">
    <div class="row">
      <input class="nm" bind:this={nameEl} value={m.name} onchange={(e) => (m.name = e.target.value.trim() || m.name)} onkeydown={enter} aria-label="Name" spellcheck="false" />
      <button class="ib" onclick={close} aria-label="Close" title="Close (Escape)"><Icon name="close" size={11} /></button>
    </div>
    <div class="row">
      {#key `${m.at}`}<input class="v mono" value={show(m.at)} onchange={(e) => place('at', e)} onkeydown={enter} aria-label={isPair(m.kind) ? 'Start' : isTime(m.kind) ? 'Time' : 'Frequency in Hz'} />{/key}
      {#if isPair(m.kind)}<span class="to">→</span>{#key `${m.to}`}<input class="v mono" value={show(m.to)} onchange={(e) => place('to', e)} onkeydown={enter} aria-label="End" />{/key}{/if}
      {#if !isTime(m.kind)}<span class="u mono">Hz</span>{/if}
    </div>
    <div class="row foot">
      <span class="pal" role="radiogroup" aria-label="Colour">
        {#each COLORS as c}<button class="sw" class:on={m.color === c} style="background:{c}" role="radio" aria-checked={m.color === c} aria-label={c} onclick={() => (m.color = c)}></button>{/each}
      </span>
      {#if isTime(m.kind)}<button class="ib" onclick={() => { s.goToMarker(m); close(); }} title={m.kind === 'range' ? 'Select it' : 'The cursor there'} aria-label="Go to {m.name}"><Icon name="chevright" size={12} /></button>{/if}
      <button class="ib del" onclick={remove} title="Remove it (Delete)" aria-label="Remove {m.name}"><Icon name="delete" size={13} /></button>
    </div>
  </div>
{/if}

<style>
  .bubble { position: fixed; z-index: 55; width: 236px; display: grid; gap: 6px; padding: 8px; border-radius: 10px; background: var(--surface);
    border: 1px solid var(--line); border-left: 3px solid var(--c); box-shadow: 0 8px 28px rgba(0, 0, 0, .22); }
  .row { display: flex; align-items: center; gap: 4px; }
  input { width: 0; min-width: 0; height: 26px; padding: 0 7px; border: 1px solid var(--line); border-radius: 6px; background: var(--bg); color: var(--text); font-size: 12px; }
  .nm { flex: 1 1 0; font-weight: 600; }
  .v { flex: 1 1 0; }
  .to, .u { font-size: 11px; color: var(--muted); }
  .foot { justify-content: space-between; }
  .pal { display: inline-flex; gap: 3px; margin-right: auto; }
  .sw { width: 14px; height: 14px; padding: 0; border: 0; border-radius: 4px; }
  .sw.on { box-shadow: 0 0 0 2px var(--surface), 0 0 0 3.5px var(--text); }
  .ib { display: grid; place-items: center; width: 24px; height: 24px; padding: 0; border: 0; border-radius: 6px; background: none; color: var(--muted); }
  .ib:hover { color: var(--text); background: var(--faint); }
  .del:hover { color: var(--hot); }
</style>
