<!-- App.svelte — the page put together: the sidebar on the left (SignalList: Open a sound, the open sounds, the
     synthetic data), the top bar (the file, the transport, volume, export, menu), in the middle the Editor (EditView) or
     the Code (CodeView: the project as JSON, from the menu or the palette), the panel on the right (SidePanel, in
     three tabs: Source — the file and its crop, or a formula's code —, Effects, View; its width dragged), the
     command palette (⌘K). It opens on the test signal of the synthetic data, so there is something to see and hear at
     once, or on the formula of the link (#f=…). Files dropped anywhere are opened. Every keyboard shortcut is
     handled here (keys.js lists them). -->
<script>
  import { session as s } from './lib/session.svelte.js';
  import { keyIsForControl } from './lib/keys.js';
  import { formulaFromLink, FIRST_SOUND } from './lib/generator.js';
  import { projectFromLink } from './lib/projectdoc.js';
  import DataImport from './lib/DataImport.svelte';
  import Busy from './lib/Busy.svelte';
  import TopBar from './lib/TopBar.svelte';
  import EditView from './lib/EditView.svelte';
  import CodeView from './lib/CodeView.svelte';
  import RecipeView from './lib/RecipeView.svelte';
  import { STAGES } from './lib/stages.js';
  import SidePanel from './lib/SidePanel.svelte';
  import SignalList from './lib/SignalList.svelte';
  import ShortcutsDialog from './lib/ShortcutsDialog.svelte';
  import LinesDialog from './lib/LinesDialog.svelte';
  import CommandPalette from './lib/CommandPalette.svelte';
  import MarkerBubble from './lib/MarkerBubble.svelte';

  let picker, dataPicker, projectPicker;
  // the file pickers: a sound (audio, a video's soundtrack) or data (a table, a NumPy array), each with its filter
  const open = (kind = 'audio') => (kind === 'data' ? dataPicker : kind === 'project' ? projectPicker : picker)?.click();
  const f = $derived(s.file);

  // the engine starts with the page, on the test signal of the synthetic data, or on the formula of the link that opened it
  // (#f=…; audio itself starts on the first Play or Record click)
  // The sounds of the last visit come back first (session.restore); the test signal only when there is none.
  performance.mark('oae:page');
  Promise.all([s.start().then(() => { s.bootStep = 1; return s.restore(); }), formulaFromLink(), projectFromLink()]).then(([kept, code, project]) => {
    s.bootStep = 2;
    performance.mark('oae:restored');
    if (project) return s.openProject(project, true); // a sound made from code with its effects, markers and views
    if (code) return s.openFormula({ name: 'Shared code', code }, true);
    if (!kept && !s.files.length) return s.openExample(FIRST_SOUND);
  }).finally(() => { s.booting = false; performance.mark('oae:sound'); });


  function onKey(e) {
    if (e.key === 'Escape') {
      if (s.main === 'code' && !e.target?.closest?.('.cm-editor')) { s.main = 'editor'; return; }
      if (s.shape) { s.shape = null; return; }
      if (s.lasso) { s.lasso = false; return; }
      if (s.markerTool) { s.markerTool = null; return; }
      if (s.linesList) s.linesList = null;
      else if (s.shortcutsOpen) s.shortcutsOpen = false;
      else if (s.recipeOpen) s.recipeOpen = false;
      else if (s.monitor !== -1) s.setMonitor(-1);
      else if (f?.sel) f.sel = null;
      return;
    }
    // Space is the transport's everywhere but where it types or ticks: a focused button does not keep it
    if (keyIsForControl(e) && !(e.code === 'Space' && e.target?.tagName === 'BUTTON')) return;
    const mod = e.metaKey || e.ctrlKey, k = e.key.toLowerCase();
    if (mod && k === 'o') { e.preventDefault(); open(); return; }
    if (mod && k === 'k') { e.preventDefault(); s.palette ? (s.palette = null) : s.openPalette(); return; }
    if (e.key === '?') { s.shortcutsOpen = !s.shortcutsOpen; return; }
    if (!s.started) return;
    if (e.code === 'Space') { e.preventDefault(); s.togglePlay(); return; }
    // the Code view shows the recipe, not the sound: the editing keys stay off there (Space plays, ⌘K, ⌘O and ? work)
    if (s.main === 'code') return;
    if (k === 'r' && !mod) { s.toggleRecord(); return; }
    if (!f) return;
    // the cursor as a text editor's caret: ← → a step, with Alt or Ctrl to the next marker, with Shift selecting
    if ((e.code === 'ArrowLeft' || e.code === 'ArrowRight') && !e.metaKey) {
      e.preventDefault();
      s.nudge(e.code === 'ArrowLeft' ? -1 : 1, e.shiftKey, e.altKey || e.ctrlKey);
      return;
    }
    if (mod) {
      const act = { x: () => s.edit('cut'), c: () => s.edit('copy'), v: () => s.edit('paste'), a: s.selectAll, e: () => s.exportWav(24),
        z: e.shiftKey ? s.redo : s.undo, y: s.redo }[k];
      if (act) { e.preventDefault(); act(); }
      return;
    }
    if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); if (!s.removeFocusedMarker()) s.edit('delete'); return; } // the marker picked, else the selection
    if (k === 'b') { if (!e.repeat) s.setMonitor(-2); return; } // held: before the effects
    if (k === 'c') { s.toggleLoop(); return; }
    if (k === 's') { s.lasso = !s.lasso; if (!s.lasso) s.shape = null; return; } // the spectral lasso
    if (e.key === '.') { s.repeatEffect(); return; } // the last effect again, as it was left
    if (k === 'm' && !e.shiftKey) { s.addMarker('time'); return; } // a marker: at the cursor (the selection: an interval)
    // A or /: the palette with the effects alone, to add one by typing a few letters of its name
    if (k === 'a' || e.key === '/') { e.preventDefault(); s.openPalette('effect'); return; }
    const st = STAGES.find((x) => x.key === k);
    if (st) { s.stage = st.id; return; }
    const fx = s.effects.find((x) => x.key && x.key.toLowerCase() === k);
    if (fx) { s.addEffect(fx); return; }
    const act = { t: () => s.edit('trim'), '+': () => s.zoom(1 / 2), '=': () => s.zoom(1 / 2), '-': () => s.zoom(2), '0': s.fit,
      home: () => s.moveTo(0, e.shiftKey), end: () => s.moveTo(f.length, e.shiftKey), pageup: () => s.page(-1), pagedown: () => s.page(1) }[k];
    if (act) { e.preventDefault(); act(); }
  }

  // B released: back to the processed sound
  function onKeyUp(e) {
    if (e.key.toLowerCase() === 'b' && s.monitor === -2) s.setMonitor(-1);
  }

  function drop(e) {
    e.preventDefault();
    s.dragging = false;
    if (e.dataTransfer?.files?.length) s.openFiles(e.dataTransfer.files);
  }
</script>

<svelte:window onkeydown={onKey} onkeyup={onKeyUp} onblur={() => s.monitor === -2 && s.setMonitor(-1)} ondragover={(e) => { e.preventDefault(); s.dragging = true; }} ondragleave={(e) => { if (!e.relatedTarget) s.dragging = false; }} ondrop={drop} />
<input type="file" accept="audio/*,video/*,.wav,.mp3,.ogg,.opus,.flac,.m4a,.aif,.aiff,.mp4,.m4v,.mov,.mkv,.webm,.avi" multiple hidden bind:this={picker}
       onchange={(e) => { s.openFiles(e.target.files); e.target.value = ''; }} />
<input type="file" accept=".csv,.tsv,.txt,.dat,.npy,text/csv,text/plain" hidden bind:this={dataPicker}
       onchange={(e) => { s.openFiles(e.target.files); e.target.value = ''; }} />
<input type="file" accept=".json,application/json" hidden bind:this={projectPicker}
       onchange={(e) => { s.openFiles(e.target.files); e.target.value = ''; }} />

<div class="app" class:dragging={s.dragging} style="--panel-w: clamp(280px, {s.panelW}px, 60vw)">
    <TopBar onopen={open} />
    <SignalList onopen={open} />
    <main>{#if s.main === 'code'}<CodeView />{:else}<EditView onopen={open} />{/if}</main>
    <SidePanel />
    <Busy />
    {#if s.toast}<div class="toast {s.toast.kind}" role="status">{s.toast.text}</div>{/if}
    {#if s.update}<div class="toast update" role="status">A new version is ready <button onclick={s.update} title="Load the page again on the new version; the open sounds are kept">Reload</button></div>{/if}
    {#if s.shortcutsOpen}<ShortcutsDialog />{/if}
    {#if s.linesList}<LinesDialog />{/if}
    {#if s.dataImport}<DataImport />{/if}
    {#if s.palette}<CommandPalette onopen={open} />{/if}
    <MarkerBubble />
    {#if s.recipeOpen}
      <div class="scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) s.recipeOpen = false; }}>
        <div class="dialog recipe" role="dialog" aria-label="Recipe"><RecipeView />
          <div class="row"><button class="primary" onclick={() => (s.recipeOpen = false)}>Close</button></div></div>
      </div>
    {/if}
    {#if s.dragging}<div class="dropveil"><span>Drop to open</span></div>{/if}
</div>
