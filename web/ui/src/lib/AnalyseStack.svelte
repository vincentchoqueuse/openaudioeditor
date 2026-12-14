<!-- AnalyseStack.svelte — in the middle of the page, under the waveform: the representations, as tabs (one shown at
     a time; a tab dragged sideways moves it, the others making room). The gear opens the views' settings in the
     panel on the right (where + adds one; the palette adds one too); what the view cost is in its tooltip, and said
     beside it only when the view was declined. The spectral lasso is S (or the palette). A time-frequency one, or the empirical modes, shares the waveform's time axis,
     zoom and selection (drag on it selects); the spectrum is the selection's, else the whole file's. All views are as tall. A tab picked
     unfolds its settings in the panel on the right when that shows the views. -->
<script>
  // every representation as tall: what the page leaves under the waveform, 300 px at least
  const VIEW_H = 'max(300px, calc(100vh - 372px))';
  import { session as s } from './session.svelte.js';
  import Waveform from './Waveform.svelte';
  import Spectrum from './Spectrum.svelte';
  import Cepstrum from './Cepstrum.svelte';
  import Icon from './Icon.svelte';
  import { repName, repIcon, spectrumScopes } from './reps.js';
  import { secs, isChords, isRoll, a4Of } from './methods.js';
  import { fmtTime } from './timefmt.js';

  const f = $derived(s.file);
  const r = $derived(s.activeRep);

  // dragging a tab: past 4 px it follows the pointer and the slot it would land in opens; a click stays a click
  let drag = $state(null); // { id, x0, dx, to, moved }
  let tabsEl = $state();
  // more tabs than room: the wheel scrolls them sideways, the edges fade where some are hidden, the one shown is
  // kept in sight
  let fade = $state({ l: false, r: false });
  function edges() {
    if (!tabsEl) return;
    fade = { l: tabsEl.scrollLeft > 2, r: tabsEl.scrollLeft + tabsEl.clientWidth < tabsEl.scrollWidth - 2 };
  }
  function wheel(e) {
    if (!tabsEl || tabsEl.scrollWidth <= tabsEl.clientWidth) return;
    e.preventDefault();
    tabsEl.scrollLeft += Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
  }
  $effect(() => {
    const el = tabsEl;
    if (!el) return;
    el.addEventListener('wheel', wheel, { passive: false }); // passive listeners cannot keep the page from scrolling
    return () => el.removeEventListener('wheel', wheel);
  });
  const inSight = () => {
    const t = tabsEl?.querySelector(`[data-id="${r?.id}"]`);
    if (t) tabsEl.scrollLeft = Math.min(t.offsetLeft - 8, Math.max(tabsEl.scrollLeft, t.offsetLeft + t.offsetWidth + 8 - tabsEl.clientWidth));
    edges();
  };
  $effect(() => {
    const id = r?.id, n = s.reps.length;
    void id; void n;
    requestAnimationFrame(inSight); // after the tabs are drawn (a new one is not in the DOM yet in this tick)
  });
  // the bar narrows when the cost beside it grows: keep the tab shown in sight
  $effect(() => {
    const el = tabsEl;
    if (!el) return;
    const ro = new ResizeObserver(inSight);
    ro.observe(el);
    return () => ro.disconnect();
  });
  function down(e, id) {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = { id, x0: e.clientX, dx: 0, to: s.reps.findIndex((x) => x.id === id), moved: false };
  }
  function move(e) {
    if (!drag) return;
    const dx = e.clientX - drag.x0;
    if (!drag.moved && Math.abs(dx) < 4) return;
    // the slot: how many other tabs have their middle left of the pointer
    const tabs = [...tabsEl.querySelectorAll('[role=tab]')];
    const to = tabs.filter((t) => t.dataset.id !== drag.id).filter((t) => { const b = t.getBoundingClientRect(); return b.left + b.width / 2 < e.clientX; }).length;
    drag = { ...drag, dx, to, moved: true };
  }
  function up() {
    if (!drag) return;
    const { id, to, moved } = drag;
    drag = null;
    if (moved) s.moveRepTo(id, to);
    else s.showRep(id);
  }
  // where a tab stands while one is dragged: the dragged one under the pointer, the others shifted by one slot
  function shift(i, id) {
    if (!drag?.moved) return 0;
    const from = s.reps.findIndex((x) => x.id === drag.id);
    if (id === drag.id) return drag.dx;
    const w = tabsEl?.querySelector(`[data-id="${drag.id}"]`)?.getBoundingClientRect().width ?? 0;
    if (from < i && i <= drag.to) return -w;
    if (drag.to <= i && i < from) return w;
    return 0;
  }
  // what a spectrum or a cepstrum analyses, as its settings say: "whole file", "selection, 0:01.2", "2 intervals"
  function scope(r) {
    const sc = spectrumScopes(f, r);
    if (sc.length > 1) return `${sc.length} intervals`;
    return !sc[0] || sc[0].key === 'whole' ? 'whole file' : `${sc[0].key === 'sel' ? 'selection' : sc[0].name}, ${fmtTime(sc[0].b - sc[0].a, f.rate, s.unit)}`;
  }
  function cost(x) {
    const st = s.repStatus[x.id] ?? {};
    if (st.tooHeavy) return `declined (≈ ${secs(st.fullMs)})`;
    const by = isChords(x.method) ? 'notes' : 'pYIN', tuned = st.tuning === undefined ? '' : `, A4 ${a4Of(st.tuning)}`;
    const pitch = st.pitchHeavy ? `${by} declined (≈ ${secs(st.pitchEst)}): zoom in` : st.pitchMs !== undefined ? `${by} ${secs(st.pitchMs)}, ${st.notes} note${st.notes === 1 ? '' : 's'}${tuned}` : '';
    // a piano roll computes no spectrogram: the notes' cost alone
    return [isRoll(x) ? '' : `${secs(st.ms)}${st.reduced ? ' · reduced' : ''}`, pitch].filter(Boolean).join(' · ');
  }
  // said beside the gear: only what keeps the view from being drawn in full
  function notice(x) {
    const st = s.repStatus[x.id] ?? {};
    if (st.tooHeavy) return `Too long to compute (≈ ${secs(st.fullMs)}): zoom in`;
    if (st.pitchHeavy) return isChords(x.method) ? 'Notes: zoom in' : 'Pitch: zoom in';
    if (x.kind === 'tf' && f && x.win > f.length) return `Window ${x.win} samples, longer than the sound: shorten it`;
    return '';
  }
  function settings() {
    s.stage = 'view';
    s.repOpen = r.id;
  }
</script>

{#if f}
  <section class="card reps">
    <div class="tabsbar">
      <div class="rtabs" class:fl={fade.l} class:fr={fade.r} role="tablist" aria-label="Representations" bind:this={tabsEl} onscroll={edges}>
        {#each s.reps as x, i (x.id)}
          <button role="tab" data-id={x.id} aria-selected={r?.id === x.id} class:on={r?.id === x.id} class:dragged={drag?.moved && drag.id === x.id}
                  style="transform: translateX({shift(i, x.id)}px)" onpointerdown={(e) => down(e, x.id)} onpointermove={move} onpointerup={up}
                  onpointercancel={() => (drag = null)} onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && s.showRep(x.id)}
                  title="{repName(x)}: drag to move it">
            <Icon name={repIcon(x)} size={12} />{repName(x)}
          </button>
        {/each}
      </div>
      {#if r}
        {#if notice(r)}<span class="meta small warn">{notice(r)}</span>{/if}
        <button class="ibtn" onclick={(e) => (e.altKey ? s.copyImage('view') : s.exportImage('view'))} title="Save this view as an image (PNG), with its axes{r.kind === 'tf' ? ' and colour bar' : ''} · Alt-click: copy it instead" aria-label="Save {repName(r)} as an image"><Icon name="image" size={14} /></button>
        <button class="ibtn" onclick={settings} title="Settings and other views{r.kind === 'tf' || r.kind === 'modes' || r.kind === 'inst' ? ` · ${cost(r)}` : ` · ${scope(r)}`}" aria-label="Settings of {repName(r)}"><Icon name="settings" size={14} /></button>
      {/if}
    </div>
    {#if s.shape}
      <div class="shapebar" role="toolbar" aria-label="The shape drawn">
        <span class="muted small">Shape</span>
        <button class="btn small" onclick={() => s.applyShape(0)} title="Turn down what is inside the shape (−30 dB; its card in Processing sets how much)">Attenuate</button>
        <button class="btn small" onclick={() => s.applyShape(1)} title="Keep only the shape during its time span (the rest −60 dB)">Isolate</button>
        <button class="ibtn" onclick={() => (s.shape = null)} title="Forget the shape (Escape)" aria-label="Forget the shape"><Icon name="close" size={12} /></button>
      </div>
    {:else if s.lasso && r?.kind === 'tf'}
      <div class="shapebar hintbar"><span class="small" title="A whistle, a click, a partial… S or Escape: back to selecting">Lasso: draw around what to edit</span></div>
    {/if}
    {#if !r}
      <p class="empty muted">No view under the waveform. <button class="link" onclick={() => (s.stage = 'view')}>Add one</button>: a spectrogram, a scalogram, the empirical modes, the spectrum…</p>
    {:else}
      {#key r.id}
        {#if r.kind === 'tf'}
          <Waveform mode="spectro" opts={r} height={VIEW_H} ruler={false} hint={false} onstatus={(st) => (s.repStatus[r.id] = st)} />
        {:else if r.kind === 'modes'}
          <Waveform mode="modes" opts={r} height={VIEW_H} ruler={false} hint={false} onstatus={(st) => (s.repStatus[r.id] = st)} />
        {:else if r.kind === 'inst'}
          <Waveform mode="inst" opts={r} height={VIEW_H} ruler={false} hint={false} onstatus={(st) => (s.repStatus[r.id] = st)} />
        {:else if r.kind === 'cepstrum'}
          <Cepstrum opts={r} height={VIEW_H} />
        {:else}
          <Spectrum opts={r} height={VIEW_H} />
        {/if}
      {/key}
    {/if}
  </section>
{/if}

<style>
  .reps { margin-top: 12px; padding: 0; overflow: hidden; position: relative; }
  .warn { color: var(--warn); }
  .link { color: var(--accent); padding: 0 2px; font-size: inherit; }
  .link:hover { text-decoration: underline; }
  .shapebar { position: absolute; z-index: 3; top: 46px; right: 12px; display: flex; align-items: center; gap: 6px; padding: 5px 6px 5px 10px;
    border-radius: 9px; background: var(--surface); box-shadow: 0 4px 16px rgba(0, 0, 0, .3); border: 1px solid var(--line); }
  .shapebar.hintbar { pointer-events: none; color: var(--muted); padding: 5px 10px; }
  .tabsbar { display: flex; align-items: center; gap: 8px; padding: 0 8px 0 4px; border-bottom: 1px solid var(--line); }
  .rtabs { position: relative; flex: 1; min-width: 0; display: flex; align-items: center; gap: 2px; overflow-x: auto; scrollbar-width: none; }
  .rtabs button[role=tab] { flex: none; display: inline-flex; align-items: center; gap: 6px; height: 36px; padding: 0 10px; font-size: 12px; color: var(--muted);
    border-bottom: 2px solid transparent; margin-bottom: -1px; white-space: nowrap; }
  .rtabs button[role=tab]:hover { color: var(--text); }
  .rtabs button[role=tab].on { color: var(--text); font-weight: 600; border-bottom-color: var(--accent); }
  .rtabs button[role=tab] { touch-action: none; transition: transform .15s ease; }
  .rtabs.fl { mask-image: linear-gradient(90deg, transparent, #000 28px); }
  .rtabs.fr { mask-image: linear-gradient(90deg, #000 calc(100% - 28px), transparent); }
  .rtabs.fl.fr { mask-image: linear-gradient(90deg, transparent, #000 28px, #000 calc(100% - 28px), transparent); }
  .rtabs button[role=tab].dragged { transition: none; z-index: 1; background: var(--surface); box-shadow: 0 2px 10px rgba(0, 0, 0, .25); border-radius: 6px 6px 0 0; cursor: grabbing; }
  @media (prefers-reduced-motion: reduce) { .rtabs button[role=tab] { transition: none; } }
  .meta { flex: none; color: var(--muted); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .empty { margin: 14px; }
</style>
