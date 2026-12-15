<!-- CodeView.svelte — the Code view (from the Menu or the palette, as OASynth's; Back or Escape: the editor): the open sound's project as JSON in a code
     editor as tall as the page (CodeEditor: line numbers, colors, errors underlined): the file, its crop, and every
     operation in order (frames at its rate; an effect's range, on / off and settings by name). Apply (or
     Cmd/Ctrl+Enter) brings the stack to the text: effects changed, removed or added at the end, the crop moved, edits
     removed (an edit cannot be written here: it holds audio). Copy puts the text in the clipboard; Paste puts the
     clipboard's JSON in its place and applies it; Reload writes it again from the project. The text follows the
     project until it is typed in. -->
<script>
  import { untrack } from 'svelte';
  import { writeText, readText } from './clipboard.js';
  import { session as s } from './session.svelte.js';
  import ViewTitle from './ViewTitle.svelte';
  const editor = import('./CodeEditor.svelte'); // the code editor stays out of the main bundle

  const f = $derived(s.file);
  let text = $state(''), shown = $state(''), error = $state(''), busy = $state(false);
  const edited = $derived(text !== shown);
  const syntax = $derived.by(() => { try { JSON.parse(text); return ''; } catch (e) { return e.message; } });

  // the text from the project replaces the editor's while nothing is typed in
  $effect(() => {
    const file = f, _ = s.version, _views = JSON.stringify(s.reps) + s.repActive; // the views are in the text too
    if (!file) return;
    s.codeText().then((t) => untrack(() => {
      if (text === shown) { text = t; error = ''; }
      shown = t;
    }));
  });

  // what the JSON holds and what may change (codeplan.js), said on Apply
  const RULES = $derived(f ? `Cmd/Ctrl+Enter. Frames at ${f.rate} Hz. crop: the part of the file kept, [start, end). ops: in order; an effect is { "op": "effect", "effect": its id, "start", "end", "params": by name, "on" }. Change, remove or add effects (at the end), move the crop; edits (cut, paste, insert…) can be removed, not written. markers and views: as written here; views are the tabs under the waveform, each a kind and the settings that are not its defaults. One step of Undo per change.` : '');

  async function apply() {
    if (syntax || busy || !edited) return;
    busy = true;
    error = await s.applyCode(text);
    busy = false;
    if (!error) text = shown = await s.codeText();
  }
  async function reload() { error = ''; text = shown = await s.codeText(); }
  async function paste() {
    const t = await readText();
    if (!t) { s.say('Nothing to paste: the clipboard is empty, or the browser refused it'); return; }
    text = t;
    await Promise.resolve();
    if (!syntax) await apply();
  }
  let copied = $state(false), copyTimer;
  async function copy() {
    if (!(await writeText(text))) { s.say('Could not copy: the browser refused the clipboard'); return; }
    copied = true;
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => (copied = false), 1500);
  }
</script>

<button class="btn ghost back" onclick={() => (s.main = 'editor')} title="Back to the editor (Escape)">‹ Back to the editor</button>
<ViewTitle icon="code" label="Code" crumbs={f ? [{ label: f.name }, { label: `${f.ops?.length ?? 0} operation${f.ops?.length === 1 ? '' : 's'}` }] : null} />

{#if !f}
  <p class="muted">No sound open</p>
{:else}
  <div class="codeview">
    <div class="toolbar">
      <span class="status" class:bad={syntax || error}>{syntax ? `JSON: ${syntax}` : error || (edited ? 'Edited, not applied' : 'The project as it is')}</span>
      <span class="spacer"></span>
      <button class="btn ghost" onclick={copy} title="The whole text to the clipboard">{copied ? 'Copied' : 'Copy'}</button>
      <button class="btn ghost" onclick={paste} title="The clipboard's JSON in place of this text, applied at once">Paste</button>
      <button class="btn ghost" onclick={reload} disabled={!edited && !error} title="The text again from the project">Reload</button>
      <button class="btn" onclick={apply} disabled={!!syntax || busy || !edited} title={RULES}>Apply</button>
    </div>
    {#await editor}
      <div class="loading">Loading the editor…</div>
    {:then m}
      <div class="edit"><m.default bind:value={text} onrun={apply} /></div>
    {/await}
  </div>
{/if}

<style>
  .codeview { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; gap: 10px; height: calc(100vh - 200px); min-height: 360px; }
  .back { margin: 0 0 10px -8px; }
  .toolbar { display: flex; align-items: center; gap: 6px; }
  .spacer { flex: 1; }
  .edit { min-height: 0; min-width: 0; overflow: hidden; }
  .hint { margin: 0; }
  .status { font-size: 12px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .status.bad { color: var(--hot); white-space: normal; }
  .loading { height: 100%; display: grid; place-items: center; color: var(--muted); font-size: 12px; }
</style>
