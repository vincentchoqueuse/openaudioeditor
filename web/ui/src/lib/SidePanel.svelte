<!-- SidePanel.svelte — the panel on the right (as Figma's), in four tabs, the sound going down: Source (the file
     and its crop, or the formula that makes it: SourcePanel), Effects (the stack: ProcessingStack), View (the
     representations: AnalysisPanel) and Markers (MarkersPanel); everything in them editable, every change live.
     Keys O, P, V, K. Its left edge
     dragged makes it wider or narrower (double-click: back to its width at first); the width is remembered. -->
<script>
  import { session as s, PANEL_W } from './session.svelte.js';
  import { STAGES } from './stages.js';
  import SourcePanel from './SourcePanel.svelte';
  import ProcessingStack from './ProcessingStack.svelte';
  import AnalysisPanel from './AnalysisPanel.svelte';
  import MarkersPanel from './MarkersPanel.svelte';

  let drag = null;
  function down(e) {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, w: s.panelW };
  }
  function move(e) {
    if (drag) s.panelW = Math.round(drag.w + (drag.x - e.clientX)); // the edge on the left: leftwards is wider
  }
  const up = () => (drag = null);
</script>

<aside class="sidepanel insp" aria-label="Panel">
  <div class="grip" role="separator" aria-orientation="vertical" aria-label="Width of the panel" title="Drag to make the panel wider or narrower (double-click: back)"
       onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} ondblclick={() => (s.panelW = PANEL_W)}></div>
  <div class="insp-tabs" role="tablist" aria-label="Source, effects or view">
    {#each STAGES as st (st.id)}
      <button role="tab" aria-selected={s.stage === st.id} class:on={s.stage === st.id} onclick={() => (s.stage = st.id)}
              title="{st.sub} ({st.key.toUpperCase()})">{st.label}</button>
    {/each}
  </div>
  <div class="sp-body" class:fill={s.stage === 'source'}>
    {#if s.stage === 'source'}<SourcePanel />{:else if s.stage === 'process'}<ProcessingStack />{:else if s.stage === 'markers'}<MarkersPanel />{:else}<AnalysisPanel />{/if}
  </div>
</aside>

<style>
  .sidepanel { position: relative; }
  .grip { position: absolute; left: -4px; top: 0; bottom: 0; width: 8px; cursor: col-resize; z-index: 5; touch-action: none; }
  .grip:hover, .grip:active { background: linear-gradient(90deg, transparent 3px, var(--accent) 3px, var(--accent) 5px, transparent 5px); }
  .sp-body.fill { display: flex; flex-direction: column; padding-bottom: 0; }
  @media (max-width: 900px) { .grip { display: none; } }
</style>
