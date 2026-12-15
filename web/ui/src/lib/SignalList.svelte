<!-- SignalList.svelte — the sidebar on the left, the whole height of the page: where the sound comes from. The
     brand on top; Open a sound, a menu: an audio file (WAV, FLAC, MP3, OGG, M4A, a video's soundtrack), a data file
     (CSV, TSV, TXT, NumPy: DataImport says how to read it; each its own file filter), a formula
     (its code in the Source tab), the microphone; the open files (opened from the disk,
     recorded, or made from code), the one in the view marked, each with its length and format, a dot when edited, ×
     to close it; then the synthetic data (generator.js: sounds made by code in the page, no audio file), folded under
     their heading (the choice is remembered), each opened by a click. On a narrow screen it becomes a row under the top bar. At the bottom, as
     OASynth's: the theme, the source code on GitHub, the author's site. -->
<script>
  import { session as s } from './session.svelte.js';
  import Icon from './Icon.svelte';
  import { fmtSeconds, fmtFormat } from './timefmt.js';
  import { MOD } from './keys.js';
  import { REPO_URL, SITE_URL } from './links.js';
  import { theme, THEMES } from './theme.svelte.js';
  import Menu from './Menu.svelte';
  import Settings from './Settings.svelte';
  import { remembered, remember } from './prefs.js';
  import { FORMULAS } from './generator.js';
  const themes = $derived([
    { heading: 'Theme' },
    ...THEMES.slice(0, 3).map((t) => ({ label: t.label, swatch: t.swatch, kbd: t.id === theme.mode ? '✓' : '', checked: t.id === theme.mode, run: () => theme.set(t.id) })),
    { heading: 'Instrument panels' },
    ...THEMES.slice(3).map((t) => ({ label: t.label, swatch: t.swatch, kbd: t.id === theme.mode ? '✓' : '', checked: t.id === theme.mode, run: () => theme.set(t.id) })),
  ]);
  const icon = $derived(theme.current.hud ? 'hud' : theme.mode);

  let { onopen } = $props();
  // where a sound can come from
  const sources = $derived([
    { label: 'Audio or video file…', ico: 'volume', title: 'WAV, FLAC, MP3, OGG, M4A; a video (MP4, MOV, WebM…): its sound alone', kbd: `${MOD}O`, run: () => onopen('audio') },
    { label: 'Data file…', ico: 'stack', title: 'CSV, TSV, TXT, NumPy .npy: any rate, any unit', run: () => onopen('data') },
    { label: 'Project file…', ico: 'recipe', title: 'A project saved here (.json): its code, effects, markers and views; for a sound from a file, open the sound first', run: () => onopen('project') },
    { label: 'Code…', ico: 'code', title: 'A sound written as signal(t) in JavaScript', run: () => s.openFormula(null, true) },
    { label: s.recording ? 'Stop recording' : s.recordLabel, ico: 'record', title: s.recordSource === 'system' ? 'What the computer plays (a screen or tab shared with its audio)' : 'From the microphone', kbd: 'R', run: s.toggleRecord },
  ]);
  // every open file (an example opened is one of them), with its index in the session's list
  const open = $derived(s.files.map((f, i) => ({ f, i })));
  const isOpen = (e) => s.files.some((f) => f.example === e.name);
  // the synthetic data: folded at first, unfolded while no file is open
  let showEx = $state(remembered('oaeditor.examples', false));
  $effect(() => remember('oaeditor.examples', showEx));
  const unfolded = $derived(showEx || (!open.length && !s.booting)); // not while the page opens: the first sound is coming
</script>

<nav class="signals" aria-label="Sounds">
  <div class="sg-brand"><span class="logo"></span>OAEditor <span class="by">by Choc</span></div>

  <div class="openwrap">
    <Menu label="Open a sound" icon="plus" items={sources} fit title="An audio file, data, code, or the microphone" />
  </div>
  <div class="sg-scroll">

    {#if open.length}<div class="sg-head"><span>Open</span></div>{/if}
    {#each open as { f, i } (f.pid)}
      <div class="sig" class:active={i === s.cur}>
        <button class="pick" onclick={() => s.select(i)} title={f.name} aria-current={i === s.cur}>
          <span class="txt">
            <span class="nm">{#if f.gen != null}<span class="fx" title="Made from code"><Icon name="code" size={11} /></span>{/if}{f.name}{#if f.edits !== f.saved}<span class="dot" title="Edited since opened or exported"></span>{/if}</span>
            <span class="meta mono">{fmtSeconds(f.length, f.rate)} · {fmtFormat(f.rate, f.channels, true)}</span>
          </span>
        </button>
        <button class="x" onclick={() => s.close(i)} aria-label="Close {f.name}" title="Close"><Icon name="close" size={11} /></button>
      </div>
    {/each}

    <button class="sg-head fold" onclick={() => (showEx = !showEx)} aria-expanded={unfolded} title="Sounds made by code in the page: open one, read its code in Source, change it">
      <span>Synthetic data</span><span class="chev" class:down={unfolded}><Icon name="chevright" size={11} /></span>
    </button>
    {#if unfolded}
      {#each FORMULAS.filter((e) => !isOpen(e)) as e (e.name)}
        <div class="sig">
          <button class="pick" onclick={() => s.openExample(e)} title={e.desc}>
            <span class="txt">
              <span class="nm">{e.name}</span>
              <span class="meta mono">{+e.seconds.toFixed(1)} s · {fmtFormat(e.rate, e.channels, true)}</span>
            </span>
          </button>
        </div>
      {/each}
    {/if}
  </div>

  <nav class="links" aria-label="Project">
    <Settings />
    <Menu label="Theme" {icon} items={themes} compact title="Theme: {theme.current.label}" />
    <a href={REPO_URL} target="_blank" rel="noopener noreferrer" title="Source code on GitHub" aria-label="Source code on GitHub"><Icon name="github" size={16} /></a>
    <a href={SITE_URL} target="_blank" rel="noopener noreferrer" title="vchoqueuse.fr" aria-label="Author's website, vchoqueuse.fr"><Icon name="site" size={16} weight={1.3} /></a>
  </nav>
</nav>

<style>
  .signals { grid-area: side; display: flex; flex-direction: column; min-height: 0; min-width: 0; background: var(--side, var(--bg)); border-right: 1px solid var(--line); }
  .sg-brand { flex: none; height: var(--topbar-h, 49px); display: flex; align-items: center; gap: 8px; padding: 0 18px; border-bottom: 1px solid var(--line);
    font-weight: 600; font-size: 14px; letter-spacing: -.02em; color: var(--text); white-space: nowrap; }
  .sg-brand .logo { flex: none; }
  .sg-brand .by { font-size: 11px; font-weight: 500; color: var(--muted); letter-spacing: 0; }
  .links { flex: none; display: flex; gap: 4px; padding: 10px 14px; border-top: 1px solid var(--line); }
  .links > a, .links :global(.opener) { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 7px; color: var(--muted); padding: 0; border: 0; background: none; }
  .links > a:hover, .links :global(.opener:hover) { color: var(--text); background: var(--faint); }
  .sg-scroll { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 2px; padding: 0 8px 14px; }
  .sg-head { padding: 16px 8px 6px; font-size: 11px; font-weight: 600; letter-spacing: .08em; text-transform: uppercase; color: var(--muted); }
  .sg-head.fold { display: flex; align-items: center; justify-content: space-between; width: 100%; text-align: left; border-radius: 6px; }
  .sg-head.fold:hover { color: var(--text); }
  .chev { flex: none; display: inline-grid; place-items: center; width: 14px; height: 14px; transition: transform .15s ease; }
  .chev.down { transform: rotate(90deg); }
  .sig { display: flex; align-items: center; border-radius: 8px; }
  .sig:hover { background: var(--faint); }
  .sig.active { background: var(--accent-soft); }
  .pick { flex: 1; min-width: 0; display: flex; align-items: center; gap: 9px; padding: 6px 4px 6px 10px; text-align: left; color: var(--text); }
  .txt { min-width: 0; display: flex; flex-direction: column; }
  .nm { font-size: 12.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .active .nm { font-weight: 600; }
  .dot { display: inline-block; width: 6px; height: 6px; margin-left: 6px; border-radius: 50%; background: var(--accent); vertical-align: middle; }
  .meta { font-size: 10.5px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .x { flex: none; width: 22px; height: 22px; margin-right: 4px; display: grid; place-items: center; border-radius: 6px; color: var(--muted); opacity: 0; }
  .sig:hover .x, .sig.active .x, .x:focus-visible { opacity: 1; }
  .x:hover { color: var(--hot); background: var(--surface); }
  .openwrap { position: relative; z-index: 5; flex: none; margin: 14px 8px 2px; } /* outside the list's scroll, so its menu is not clipped */
  .openwrap :global(.opener) { width: 100%; justify-content: center; padding: 8px 10px; border: 1px solid var(--line); border-radius: 8px;
    color: var(--text); background: var(--surface); font-size: 12.5px; font-weight: 500; }
  .openwrap :global(.opener:hover) { border-color: var(--muted); }
  .openwrap :global(.menu) { z-index: 40; }
  .fx { display: inline-grid; vertical-align: -1px; margin-right: 5px; color: var(--accent); }
  @media (max-width: 900px) {
    .signals { border-right: 0; border-bottom: 1px solid var(--line); max-height: 40vh; }
    .sg-brand, .links { display: none; }
  }
</style>
