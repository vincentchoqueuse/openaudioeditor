<!-- ShortcutsDialog.svelte — the sheet of keyboard shortcuts (?), closed by Escape, a click outside or Close. -->
<script>
  import { session as s } from './session.svelte.js';
  import { SHORTCUTS } from './keys.js';
</script>

<div class="scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) s.shortcutsOpen = false; }}>
  <div class="dialog" role="dialog" aria-label="Keyboard shortcuts">
    <h2>Keyboard shortcuts</h2>
    <table class="dt kv">
      <tbody>{#each SHORTCUTS as [k, what]}<tr><td class="strong mono">{k}</td><td>{what}</td></tr>{/each}</tbody>
    </table>
    <div class="row"><button class="primary" onclick={() => (s.shortcutsOpen = false)}>Close</button></div>
  </div>
</div>
