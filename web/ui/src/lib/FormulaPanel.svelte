<!-- FormulaPanel.svelte — in the Source tab, for a sound made from a formula (generator.js): the JavaScript
     of signal(t), in a code editor (CodeEditor, lazy-loaded). As in an editor, typing changes nothing until
     **Apply** (Cmd/Ctrl+Enter or +S): a dot says the code is modified, Revert brings back the code the sound was made
     from. Above: Copy link (the page opens on this sound: its code, effects, markers and views). (The code to start from is the sidebar's: each of the
     synthetic data opens as a sound with its code here.) Under: what the run made (length, rate, channels, the time it took; a
     warning when it peaks above 1), or what is wrong, the line marked in the editor. -->
<script>
  import { session as s } from './session.svelte.js';
  import Icon from './Icon.svelte';

  const editor = import('./CodeEditor.svelte'); // out of the main bundle, as the Code view's
  const g = $derived(s.formula);
  let text = $state(s.formula?.code ?? '');
  // a formula picked, or another sound's: the editor's text follows
  $effect(() => { if (g && g.code !== text) text = g.code; });
  const mod = navigator.platform.includes('Mac') ? '⌘' : 'Ctrl+';
  const err = $derived(g?.error ? { line: g.line, message: g.error } : null);
</script>

{#if g}
  <section class="fp">
    <div class="bar">
      <span class="grow"></span>
      <button class="ibtn" onclick={s.copyFormulaLink} title="Copy a link that opens this sound: its code, effects, markers and views"><Icon name="link" size={14} /></button>
      {#if s.formulaDirty}
        <span class="dirty" title="Modified: not applied to the sound yet" aria-label="Modified"></span>
        <button class="ibtn" onclick={s.revertFormula} title="Back to the code the sound was made from" aria-label="Revert"><Icon name="undo" size={14} /></button>
      {/if}
      <button class="btn small" class:primary={s.formulaDirty || g.error} disabled={(!s.formulaDirty && !g.error) || g.busy} onclick={s.runFormula} title="Make the sound from this code ({mod}Enter, {mod}S)">Apply</button>
    </div>
    <div class="ed">
      {#await editor then m}
        <m.default bind:value={text} lang="js" error={err} onchange={(v) => s.editFormula(v)} onrun={s.runFormula} />
      {/await}
    </div>
    <p class="status" class:bad={g.error} class:busy={g.busy} role="status">
      {#if g.error}{g.line ? `Line ${g.line}: ` : ''}{g.error}{:else if g.busy}Computing…{:else}{g.note}{/if}
    </p>
  </section>
{/if}

<style>
  .fp { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 8px; padding: 0 12px 12px 16px; box-sizing: border-box; }
  .bar { display: flex; align-items: center; gap: 6px; }
  .grow { flex: 1; }
  .dirty { width: 8px; height: 8px; border-radius: 50%; background: var(--text); margin: 0 4px; } /* as an editor's tab */
  .btn.small { display: inline-flex; align-items: center; gap: 5px; height: 28px; padding: 0 12px; font-size: 12px; border-radius: 7px; }
  .ed { flex: 1; min-height: 320px; display: flex; flex-direction: column; }
  .ed :global(.code) { flex: 1; }
  .status { margin: 0; min-height: 2.9em; font-size: 11.5px; line-height: 1.45; color: var(--muted); overflow-wrap: anywhere; }
  .status.bad { color: var(--hot); }
  .status.busy { opacity: .7; }
</style>
