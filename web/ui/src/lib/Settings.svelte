<!-- Settings.svelte — the cog at the bottom left and the few settings it opens above it (remembered):
     Record — the microphone (which one: the browser names them once it has been allowed to record) or the system's
     sound (a screen or a tab shared with its audio; Chrome and Edge only, else said and not offered); Times — in
     minutes:seconds or in samples; Sounds — the open sounds kept for the next visit, or forgotten. Closed by a click outside or Escape. -->
<script>
  import { session as s, CAN_RECORD_SYSTEM } from './session.svelte.js';
  import Icon from './Icon.svelte';
  import Seg from './Seg.svelte';

  let box = $state(), mics = $state([]);
  const system = CAN_RECORD_SYSTEM;
  // the microphones, each time the settings open (one may have been plugged in)
  $effect(() => {
    if (!s.settingsOpen) return;
    s.engine.microphones().then((m) => (mics = m)).catch(() => (mics = []));
  });
  const close = () => (s.settingsOpen = false);
</script>

<svelte:window onpointerdown={(e) => { if (s.settingsOpen && !box?.contains(e.target)) close(); }}
               onkeydown={(e) => { if (s.settingsOpen && e.key === 'Escape') { close(); e.stopPropagation(); } }} />

<div class="setwrap" bind:this={box}>
  <button class="cog" class:on={s.settingsOpen} onclick={() => (s.settingsOpen = !s.settingsOpen)} aria-expanded={s.settingsOpen}
          aria-label="Settings" title="Settings: what Record records, how times read, what is kept"><Icon name="settings" size={16} /></button>
  {#if s.settingsOpen}
    <div class="pop" role="dialog" aria-label="Settings">
      <div class="row">
        <span class="lab">Record</span>
        <Seg wide items={[{ id: 'mic', label: 'Microphone' }, { id: 'system', label: 'System sound', disabled: !system }]}
             value={system ? s.recordSource : 'mic'} onpick={(id) => (s.recordSource = id)} label="Record from" />
      </div>
      {#if s.recordSource === 'system' && system}
        <p class="note" title="The browser asks what to share: pick the screen (or a tab) and tick Share audio. The image is not kept; stopping the share stops the recording.">A screen or tab, shared with its audio</p>
      {:else}
        <div class="row">
          <span class="lab"></span>
          <select class="select" value={s.recordDevice} onchange={(e) => (s.recordDevice = e.target.value)} aria-label="Microphone">
            <option value="">The default microphone</option>
            {#each mics as m (m.id)}<option value={m.id}>{m.label}</option>{/each}
          </select>
        </div>
        {#if !system}<p class="note">System sound: Chrome or Edge only</p>{/if}
      {/if}
      <div class="row" title="The open sounds, with their effects and markers, written in this browser's own storage for this site and back at the next visit. Nothing leaves this computer. Off: what was kept is removed.">
        <span class="lab">Sounds</span>
        <Seg wide items={[{ id: 'on', label: 'Kept' }, { id: 'off', label: 'Forgotten' }]} value={s.keeping ? 'on' : 'off'} onpick={(id) => s.setKeeping(id === 'on')} label="The open sounds, when the page is closed" />
      </div>
      {#if s.keeping && s.started && !s.kept}<p class="note">Not kept here: another tab has the storage</p>{/if}
      <div class="row">
        <span class="lab">Times</span>
        <Seg wide items={[{ id: 'time', label: 'm:ss.ms' }, { id: 'samples', label: 'Samples' }]} value={s.unit} onpick={(id) => (s.unit = id)} label="Times in" />
      </div>
    </div>
  {/if}
</div>

<style>
  .setwrap { position: relative; }
  .cog { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 7px; color: var(--muted); padding: 0; border: 0; background: none; }
  .cog:hover, .cog.on { color: var(--text); background: var(--faint); }
  .pop { position: absolute; left: 0; bottom: calc(100% + 8px); z-index: 40; width: 300px; padding: 10px 12px; display: grid; gap: 8px;
    background: var(--surface); border: 1px solid var(--line); border-radius: 10px; box-shadow: 0 8px 28px rgba(0, 0, 0, .16); font-size: 12px; }
  .row { display: grid; grid-template-columns: 52px minmax(0, 1fr); align-items: center; gap: 8px; }
  .lab { color: var(--muted); }
  .select { width: 100%; min-width: 0; }
  .note { margin: -2px 0 0 60px; font-size: 11px; color: var(--muted); }
</style>
