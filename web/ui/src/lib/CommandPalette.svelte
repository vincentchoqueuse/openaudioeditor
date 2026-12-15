<!-- CommandPalette.svelte — everything the page can do, found by typing (⌘K, as in Linear, Raycast, VS Code or
     Figma's quick actions): add an effect (on the selection or the whole sound), show or add a representation, open
     one of the synthetic data or an open file, and the commands of commands.js (edit, play, export, theme…). Each word typed is
     found anywhere, better at a word's start; a value typed after a name sets it (`gain -3`, `low cut 80`, `go 1:23`,
     `select 10 20`: palette.js reads them); ↑ ↓ move, Enter runs, Escape closes. With nothing typed, the effects used
     last come first. `scope` keeps one kind: 'effect' (the Effects tab's Add effect, the selection bar's "Effect…"),
     or 'view' (the View tab's Add a view: the kinds of view to add, under their families while nothing is typed, each
     with a line on what it is). -->
<script>
  import { session as s } from './session.svelte.js';
  import { commands } from './commands.js';
  import { FORMULAS } from './generator.js';
  import Icon from './Icon.svelte';
  import { repName, repIcon, VIEW_KINDS } from './reps.js';
  import { rank, effectArgs, timeArg } from './palette.js';
  import { fmtTime } from './timefmt.js';

  let { onopen } = $props();
  let q = $state(s.palette?.query ?? ''), sel = $state(0), input = $state(), list = $state();
  const scope = s.palette?.scope ?? null;
  const f = $derived(s.file);
  const close = () => (s.palette = null);

  const all = $derived.by(() => {
    const on = f?.sel ? 'on the selection' : 'on the whole sound';
    const items = [];
    // the effects, those used last first; values typed after the name are its first settings
    const used = (e) => { const i = s.recentFx.indexOf(e.id); return i < 0 ? 99 : i; };
    for (const e of [...s.effects].sort((a, b) => used(a) - used(b)))
      items.push({ group: 'effect', icon: e.icon, label: e.name, hint: `Add effect, ${on}`, kbd: e.key || '', run: () => s.addEffect(e), disabled: !f,
        take: (args) => { const got = effectArgs(e, args); return got && { label: `${e.name} · ${got.text}`, run: () => s.addEffect(e, got.set) }; } });
    // the effects of another open sound, as settings copied from it (first while this one has none)
    const others = s.files.map((x, i) => ({ x, i, fx: (x.ops ?? []).filter((op) => op.op === 'effect') })).filter((o) => o.x !== f && o.fx.length)
      .map(({ x, i, fx }) => ({ group: 'effect', icon: 'stack', label: `Effects of ${x.name}`, disabled: !f,
        hint: `Add its ${fx.length}: ${fx.map((op) => s.effects.find((e) => e.id === op.effect)?.name ?? op.effect).join(', ')}`, run: () => s.copyEffects(i) }));
    if (f?.ops?.some((op) => op.op === 'effect')) items.push(...others); else items.unshift(...others);
    // the crop: done first, before every effect (its card at the top of the stack)
    items.push({ group: 'effect', icon: 'selrange', label: 'Crop', hint: f?.sel ? 'To the selection' : 'Keep a part of the file', run: s.addCrop, disabled: !f || f.gen != null });
    for (const r of s.reps) items.push({ group: 'view', icon: repIcon(r), label: `Show ${repName(r)}`, hint: 'Representation', run: () => s.showRep(r.id), disabled: !f });
    // every kind of view, to add: alone (Add a view), named as it is, with a line on it; among the rest, "Add …"
    for (const v of VIEW_KINDS) items.push({ group: 'view', add: true, icon: v.icon, family: v.family, more: v.family, run: () => s.addRep(v.type),
      ...(scope === 'view' ? { label: v.label, hint: v.help } : { label: `Add ${v.label}`, hint: 'Add a view' }) });
    if (scope) return items.filter((x) => x.group === scope && (scope !== 'view' || x.add));
    const c = commands(s, onopen), group = (g, list) => list.map((x) => ({ ...x, group: g }));
    // a time typed after `go`, two after `select`; picked with none, the word is written for the times to follow
    const at = (a) => (f ? timeArg(a, f.rate, s.unit) : null), t = (fr) => fmtTime(fr, f.rate, s.unit);
    items.push(
      { group: 'action', icon: 'cursor', label: 'Go to a time…', hint: 'go 1:23', fill: 'go ', disabled: !f,
        take: ([a, ...more]) => { const x = more.length ? null : at(a); return x === null ? null : { label: `Go to ${t(Math.min(x, f.length))}`, hint: 'The cursor there', fill: null, run: () => s.moveTo(x) }; } },
      { group: 'action', icon: 'selrange', label: 'Select from a time to another…', hint: 'select 10 20', fill: 'select ', disabled: !f,
        take: ([a, b, ...more]) => { const x = more.length || b === undefined ? null : at(a), y = x === null ? null : at(b);
          return y === null ? null : { label: `Select ${t(Math.min(x, y))} – ${t(Math.min(Math.max(x, y), f.length))}`, hint: 'Selection', fill: null, run: () => s.selectRange(x, y) }; } },
    );
    items.push(
      ...group('action', [c.play, c.loop, c.before, c.cut, c.copy, c.paste, c.delete, c.trim, c.crop, c.uncrop, c.selectAll, c.zoomSel, c.fit, c.undo, c.redo, c.again, c.learn, c.lasso, c.beats, c.markerT, c.source, c.process, c.view, c.markers]),
      ...group('file', [c.open, c.newFormula, c.editFormula, c.record, c.wav24, c.wav16, c.wav32, c.opus128, c.opus64, c.imageWave, c.imageView, c.copyWave, c.copyView, c.exportMarkers, c.project, c.midi, c.midiChords, c.recipe, c.showRecipe, c.close]),
      ...group('action', [c.code, c.settings, c.unit, c.theme, c.shortcuts]),
    );
    s.files.forEach((x, i) => items.push({ group: 'file', icon: 'open', label: `Go to ${x.name}`, hint: 'Open file', run: () => s.select(i) }));
    for (const g of FORMULAS) items.push({ group: 'file', icon: 'code', label: `Synthetic data: ${g.name}`, hint: g.desc, run: () => s.openExample(g) });
    return items;
  });

  const shown = $derived(rank(all, q, s.recentFx.map((id) => s.effects.find((e) => e.id === id)?.name)));
  const heads = $derived(scope === 'view' && !q.trim()); // the views under their families, while nothing is typed
  $effect(() => { q; sel = 0; });
  $effect(() => { input?.focus(); });
  $effect(() => { list?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' }); });

  function run(it) {
    if (!it || it.disabled) return;
    if (it.fill) { q = it.fill; input?.focus(); return; } // it needs a value: its word written, the value to type
    close();
    it.run();
  }
  function key(e) {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); sel = Math.min(shown.length - 1, sel + 1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); sel = Math.max(0, sel - 1); }
    else if (e.key === 'Enter') { e.preventDefault(); run(shown[sel]); }
  }
  const GROUP = { effect: 'Effect', view: 'View', action: 'Action', file: 'File' };
</script>

<div class="scrim palette-scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) close(); }}>
  <div class="palette" role="dialog" aria-label="Command palette">
    <div class="pin">
      <Icon name="search" size={15} />
      <input bind:this={input} bind:value={q} onkeydown={key} placeholder={scope === 'effect' ? `Add an effect ${f?.sel ? 'on the selection' : 'on the whole sound'}…` : scope === 'view' ? 'Add a view under the waveform…' : 'Type a command, an effect, a view, a file…'}
             aria-label="Search" role="combobox" aria-expanded="true" aria-controls="palette-list" autocomplete="off" spellcheck="false" />
      <kbd>esc</kbd>
    </div>
    <div class="plist" id="palette-list" role="listbox" bind:this={list}>
      {#each shown as it, i}
        {#if heads && it.family !== shown[i - 1]?.family}<p class="phead">{it.family}</p>{/if}
        <button role="option" aria-selected={i === sel} class:on={i === sel} class:off={it.disabled} onpointermove={() => (sel = i)} onclick={() => run(it)}>
          <span class="pic"><Icon name={it.icon} size={13} /></span>
          <span class="plabel">{it.label}</span>
          <span class="phint" title={it.hint}>{it.hint ?? GROUP[it.group]}</span>
          {#if it.kbd}<kbd>{it.kbd}</kbd>{/if}
        </button>
      {:else}
        <p class="none">Nothing matches “{q}”.</p>
      {/each}
    </div>
  </div>
</div>

<style>
  .palette-scrim { place-items: start center; padding-top: 12vh; }
  .palette { width: min(620px, 94vw); max-height: 64vh; display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--line);
    border-radius: 14px; background: var(--surface); box-shadow: 0 24px 60px rgba(0, 0, 0, .28); }
  .pin { display: flex; align-items: center; gap: 10px; padding: 0 14px; height: 50px; border-bottom: 1px solid var(--line); color: var(--muted); }
  .pin input { flex: 1; min-width: 0; height: 100%; border: 0; outline: none; background: none; color: var(--text); font: inherit; font-size: 14px; }
  .plist { overflow-y: auto; padding: 6px; }
  .plist button { width: 100%; display: flex; align-items: center; gap: 10px; height: 36px; padding: 0 10px; border-radius: 8px; text-align: left; color: var(--text); }
  .plist button.on { background: var(--accent-soft); }
  .plist button.off { opacity: .4; }
  .pic { flex: none; display: grid; place-items: center; width: 24px; height: 24px; border-radius: 6px; background: var(--faint); }
  .plabel { flex: none; max-width: 55%; font-size: 12.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .phint { flex: 1; min-width: 0; font-size: 11.5px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  kbd { flex: none; padding: 1px 6px; border: 1px solid var(--line); border-radius: 5px; font: inherit; font-size: 10.5px; color: var(--muted); background: var(--bg); }
  .phead { margin: 0; padding: 9px 10px 3px; font-size: 10.5px; letter-spacing: .06em; text-transform: uppercase; color: var(--muted); }
  .phead:first-child { padding-top: 4px; }
  .none { margin: 14px; color: var(--muted); }
</style>
