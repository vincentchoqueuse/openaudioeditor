<!-- EditView.svelte — the middle of the page: the editor card and, under it, the representations as tabs
     (AnalyseStack). The card's head says where the cursor or the selection is, and holds the few tools always there
     (before / after, undo / redo, the zoom: −, the zoom factor, +; the search of every command; the gear: the Source
     tab, as a representation's gear opens View), as Descript's; then
     the overview strip (only when zoomed in: it moves the view) and the waveform, where the selection is dragged.
     Over a selection floats its bar (as Notion's or Google Docs'): its length, play it, cut, copy, delete, trim,
     add an effect on it (the command palette, effects only), learn the noise from it. With no file open: a drop
     zone and the first synthetic data. -->
<script>
  import MarkerTools from './MarkerTools.svelte';
  import { session as s } from './session.svelte.js';
  import Waveform from './Waveform.svelte';
  import Overview from './Overview.svelte';
  import Icon from './Icon.svelte';
  import { fmtTime, fmtFreq } from './timefmt.js';
  import { fmtFreqTick } from './freqscale.js';
  import AnalyseStack from './AnalyseStack.svelte';
  import { commands } from './commands.js';
  import { FORMULAS } from './generator.js';

  let { onopen } = $props();
  const f = $derived(s.file);
  const c = $derived(commands(s, onopen));
  const t = (fr) => fmtTime(fr, f.rate, s.unit);
  // the selection's place over the waveform, in px of its box (null when it is out of the view)
  let ww = $state(0);
  const selBox = $derived.by(() => {
    if (!f?.sel || !ww) return null;
    const v = f.view, x0 = ((f.sel.a - v.start) / v.span) * ww, x1 = ((f.sel.b - v.start) / v.span) * ww;
    if (x1 < 0 || x0 > ww) return null;
    return { mid: Math.min(ww - 150, Math.max(150, (Math.max(0, x0) + Math.min(ww, x1)) / 2)) };
  });
  const zoomX = $derived.by(() => { if (!f) return 1; const e = s.extent(f); return (e.hi - e.lo) / Math.max(1, f.view.span); });
  // what the page is doing while it opens (session.bootStep), said in the editor's place
  const BOOT = ['Starting the engine', 'Bringing back your sounds', 'Opening the sound'];
</script>

{#if !f && s.booting}
  <!-- the page just opened: the first sound is on its way (Busy says so when it lasts); the editor's place, empty -->
  <section class="card editor boot" role="progressbar" aria-busy="true" aria-label={BOOT[s.bootStep]} aria-valuemin="0" aria-valuemax="3" aria-valuenow={s.bootStep}>
    <div class="card-head"></div>
    <div class="bootmsg"><span class="small muted mono">{BOOT[s.bootStep]}…</span><div class="bootbar"><span style="width:{[12, 45, 80][s.bootStep]}%"></span></div></div>
  </section>
{:else if !f}
  <div class="dropzone">
    <Icon name="open" size={28} weight={1.2} />
    <strong>Drop audio or video files here</strong>
    <span class="muted">WAV, MP3, OGG, FLAC, M4A, a video’s sound… nothing leaves your computer.</span>
    <span class="row">
      <button class="tool primary" onclick={onopen}>Open a sound…</button>
      <button class="tool" onclick={s.toggleRecord}>Record</button>
      <button class="tool" onclick={() => s.openFormula(null, true)}>From code</button>
    </span>
    <span class="muted small">or try synthetic data</span>
    <span class="exs">{#each FORMULAS.slice(0, 6) as e (e.name)}<button class="chip" onclick={() => s.openExample(e)} title={e.desc}>{e.name}</button>{/each}</span>
  </div>
{:else}
  <section class="card editor">
    <div class="card-head">
      <span class="small info mono" title="Length {t(f.length)}" data-length={t(f.length)}>{#if f.sel}{t(f.sel.a)} → {t(f.sel.b)} <span class="muted">· {t(f.sel.b - f.sel.a)}</span>{:else}{t(f.cursor)} <span class="muted">/ {t(f.length)}</span>{/if}</span>
      <span class="tools">
        <MarkerTools />
        <!-- always there (the bar never moves): off until there are effects -->
        <button class="ab" class:on={s.monitor === -2} disabled={c.before.disabled || !f.ops?.length}
                onpointerdown={() => s.setMonitor(-2)} onpointerup={() => s.setMonitor(-1)} onpointerleave={() => s.monitor === -2 && s.setMonitor(-1)}
                title="Hold: before the effects, heard and drawn (hold B). Alt-click an effect's eye: that effect alone">Before</button>
        {#each f.clipboard ? [c.paste, c.undo, c.redo] : [c.undo, c.redo] as x (x.label)}
          <button class="ib" onclick={x.run} disabled={x.disabled} aria-label={x.label} title="{x.label} ({x.kbd})"><Icon name={x.icon} size={14} /></button>
        {/each}
        <span class="zoom" role="group" aria-label="Zoom">
          <button class="ib" onclick={() => s.zoom(2)} aria-label="Zoom out" title="Zoom out (−)"><Icon name="minus" size={13} /></button>
          <button class="zx mono" onclick={s.fit} title="The whole sound (0). Ctrl/⌘ + wheel zooms in time, Alt + wheel in Y (the amplitude on the waveform, the frequencies on a time-frequency view)">{zoomX < 1.05 ? 'Fit' : `×${zoomX < 10 ? zoomX.toFixed(1) : Math.round(zoomX)}`}</button>
          <button class="ib" onclick={() => s.zoom(1 / 2)} aria-label="Zoom in" title="Zoom in (+)"><Icon name="plus" size={13} /></button>
        </span>
        {#if (f.amp ?? 1) > 1.01 || f.band}
          <button class="zy mono" onclick={s.fitY} title="Zoomed in Y (Alt + wheel): {[(f.amp ?? 1) > 1.01 ? `amplitude ×${f.amp.toFixed(1)}` : '', f.band ? `${fmtFreq(f.band[0])} to ${fmtFreq(f.band[1])}` : ''].filter(Boolean).join(', ')}. Click: all of it again">
            ↕ {f.band ? `${fmtFreqTick(f.band[0])}–${fmtFreqTick(f.band[1])} Hz` : `×${f.amp.toFixed(f.amp < 10 ? 1 : 0)}`}</button>
        {/if}
        <button class="ib" onclick={c.palette.run} aria-label="Search commands" title="Every command, effect, view and file, by typing ({c.palette.kbd})"><Icon name="search" size={14} /></button>
        <button class="ib" class:on={s.stage === 'source'} onclick={() => (s.stage = 'source')} aria-label="Settings of the sound"
                title="The sound's settings, in the panel on the right: its name, its rate, or its code (O)"><Icon name="settings" size={14} /></button>
      </span>
    </div>
    <Overview />
    <div class="wavewrap" bind:clientWidth={ww}>
      <Waveform height="160px" hint={false} crop />
      {#if selBox}
        <div class="selbar" style="left:{selBox.mid}px" role="toolbar" aria-label="Selection">
          <span class="len mono">{t(f.sel.b - f.sel.a)}</span>
          <button onclick={c.play.run} aria-label={c.play.label} title="{c.play.label} (Space)"><Icon name={s.playing ? 'stop' : 'play'} size={13} /></button>
          <span class="sep"></span>
          {#each [c.cut, c.copy, c.delete, c.trim] as x (x.label)}
            <button onclick={x.run} aria-label={x.label} title={x.kbd ? `${x.label} (${x.kbd})` : x.label}><Icon name={x.icon} size={14} /></button>
          {/each}
          <span class="sep"></span>
          <button class="fx" onclick={() => s.openPalette('effect')} title="Add an effect on the selection"><Icon name="wand" size={13} />Effect…</button>
          <button class="fx" onclick={s.learnNoise} title="This part is noise alone: the denoiser learns the noise from it (several parts can be learnt)"><Icon name="denoise" size={13} />Learn noise</button>
        </div>
      {/if}
    </div>
  </section>

  <AnalyseStack />
{/if}

<style>
  .editor { padding: 0; overflow: hidden; container-type: inline-size; }
  /* said only once it lasts (0.3 s): a quick start shows the empty card for an instant, then the sound */
  .boot { height: 264px; }
  .bootmsg { display: grid; justify-items: center; gap: 10px; padding-top: 78px; opacity: 0; animation: bootin .2s .3s forwards; }
  .bootbar { width: 180px; height: 2px; overflow: hidden; border-radius: 1px; background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .bootbar span { display: block; height: 100%; background: var(--accent); transition: width .25s; }
  @keyframes bootin { to { opacity: 1; } }
  .card-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; height: 40px; padding: 0 8px 0 14px; border-bottom: 1px solid var(--line); }
  .tools { display: flex; align-items: center; gap: 2px; flex: none; }
  .info { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ib { width: 28px; height: 28px; display: grid; place-items: center; border-radius: 7px; color: var(--muted); }
  .ib:hover:not(:disabled) { background: var(--faint); color: var(--text); }
  .ib:disabled { opacity: .3; }
  .tools :global(.mtools) { margin-right: 8px; }
  .ab { height: 26px; margin-right: 6px; padding: 0 10px; border: 1px solid var(--line); border-radius: 13px; font-size: 11.5px; color: var(--muted); user-select: none; }
  .ab:disabled { opacity: .45; }
  .ab:hover:not(:disabled) { color: var(--text); border-color: var(--muted); }
  .ab.on { color: var(--on-accent, #fff); background: var(--warn); border-color: var(--warn); }
  .zoom { display: inline-flex; align-items: center; margin: 0 4px 0 6px; padding: 0 2px; border-radius: 8px; background: var(--faint); }
  .zoom .ib { width: 24px; height: 24px; }
  .zx { min-width: 42px; height: 24px; font-size: 11px; color: var(--text); }
  .ib.on { color: var(--accent); }
  .zy { height: 24px; padding: 0 8px; margin-right: 4px; border-radius: 8px; background: var(--accent-soft); color: var(--accent); font-size: 11px; }
  .wavewrap { position: relative; }
  .selbar { position: absolute; top: 28px; transform: translateX(-50%); z-index: 3; display: flex; align-items: center; gap: 1px; height: 32px; padding: 0 4px 0 10px;
    border: 1px solid var(--line); border-radius: 10px; background: var(--surface); box-shadow: 0 6px 20px rgba(0, 0, 0, .18); white-space: nowrap;
    animation: pop .12s ease-out; }
  @keyframes pop { from { opacity: 0; transform: translate(-50%, 4px); } }
  .selbar .len { margin-right: 4px; font-size: 11.5px; color: var(--text); }
  .selbar button { height: 26px; min-width: 26px; display: inline-flex; align-items: center; justify-content: center; gap: 5px; padding: 0 5px; border-radius: 6px; color: var(--muted); font-size: 11.5px; }
  .selbar button:hover { background: var(--faint); color: var(--text); }
  .selbar .fx { color: var(--accent); font-weight: 600; padding: 0 8px; }
  .selbar .sep { width: 1px; height: 16px; margin: 0 4px; background: var(--line); }
  .dropzone { width: 100%; display: grid; place-items: center; gap: 10px; padding: 72px 16px; border: 1.5px dashed var(--track); border-radius: var(--radius);
    background: var(--surface); color: var(--text); text-align: center; }
  .dropzone .row { display: flex; gap: 8px; }
  .dropzone strong { font-size: 14px; }
  .exs { display: flex; flex-wrap: wrap; justify-content: center; gap: 6px; max-width: 520px; }
  .chip { padding: 4px 10px; border: 1px solid var(--line); border-radius: 14px; font-size: 12px; color: var(--text); }
  .chip:hover { border-color: var(--muted); background: var(--faint); }
</style>
