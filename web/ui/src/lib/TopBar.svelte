<!-- TopBar.svelte — the bar above the view, in three parts. Left: the open file between Previous and Next, with a
     dot when it was edited since it was opened or exported (a click reverts; Redo brings the edits back); the brand
     on a narrow screen (else it is at the top of the sidebar). Middle, always centred: loop, play / stop (Space),
     record (R; while recording, its time and input level). Right: the output level while playing, the listening
     volume, Export (one click: WAV 24-bit, of the selection when there is one; the arrow: the other formats and the
     recipe, images of the views), then the Menu: open, undo / redo, the project as JSON, the palette, shortcuts, theme, links. -->
<script>
  import { session as s } from './session.svelte.js';
  import { REPO_URL } from './links.js';
  import { commands } from './commands.js';
  import { fmtTime } from './timefmt.js';
  import Menu from './Menu.svelte';
  import Meter from './Meter.svelte';
  import Icon from './Icon.svelte';
  let { onopen } = $props();
  const f = $derived(s.file);
  const c = $derived(commands(s, onopen));
  const m = (x) => ({ ...x, label: x.menu ?? x.label }); // the Menu's shorter label, under its heading
  // the menu: what has no button of its own (opening, recording, undo, closing and the theme do)
  const items = $derived([
    c.code, c.showRecipe, c.revert,
    '-',
    m(c.palette), m(c.shortcuts),
    { label: 'Source code', kbd: '↗', href: REPO_URL },
    { label: 'Report a bug', kbd: '↗', href: `${REPO_URL}/issues/new?template=web_bug.md&title=%5Bweb%5D%20&labels=bug,web` },
  ]);
  const exports = $derived([
    { heading: f?.sel ? 'The selection, as processed' : 'The sound, as processed' },
    ...[c.wav24, c.wav16, c.wav32, c.opus128, c.opus64].map(m),
    '-',
    { heading: 'Images' },
    m(c.imageWave), m(c.imageView), m(c.copyWave), m(c.copyView),
    '-',
    m(c.exportMarkers), m(c.midi), m(c.midiChords),
    m(c.project), m(c.recipe),
  ]);
  const hold = $derived(s.meter.hold);
  const dbfs = (p) => 20 * Math.log10(p + 1e-9);
</script>

<header class="topbar tb3">
  <div class="tb-left">
    <span class="brand-mini"><span class="logo"></span>OAEditor</span>
    <div class="namebox">
      {#if s.files.length > 1}<button class="step" onclick={() => s.step(-1)} aria-label="Previous file" title="Previous open file">‹</button>{/if}
      <span class="name" title={f?.name}>{f?.name ?? (s.booting ? '' : 'No sound open')}</span>
      {#if f && f.edits !== f.saved}<button class="moved" onclick={s.revert} title="{f.edits - f.saved} edit{f.edits - f.saved > 1 ? 's' : ''} since it was opened or exported: click to revert (Redo brings them back)" aria-label="Edited: revert"></button>{/if}
      {#if s.files.length > 1}<button class="step" onclick={() => s.step(1)} aria-label="Next file" title="Next open file">›</button>{/if}
    </div>
  </div>
  <div class="tb-mid transport">
    <button class="loopbtn" class:on={s.loop} onclick={s.toggleLoop} aria-pressed={s.loop} aria-label="Loop"
            title="Loop: the selection (else the whole sound) plays again and again, while you adjust (C)"><Icon name="loop" size={15} /></button>
    <button class="play big" class:on={s.playing} onclick={s.togglePlay} disabled={!f} aria-label={s.playing ? 'Stop' : 'Play'}
            title="Play / stop: the selection, else from the cursor (Space)"><Icon name={s.playing ? 'stop' : 'play'} size={14} /></button>
    <button class="rec" class:on={s.recording} onclick={s.toggleRecord} aria-label={s.recording ? 'Stop recording' : s.recordLabel}
            title="{s.recording ? 'Stop recording' : `${s.recordLabel}: a new sound (the source: Settings, bottom left)`} (R)"><Icon name={s.recording ? 'stop' : 'record'} size={12} /></button>
    {#if Math.abs(s.speed - 1) > 0.001 && f}
      <span class="speed mono" title="The sound card plays {Math.round(s.ctxRate)} samples a second: this {f.rate} Hz signal is heard {s.speed > 1 ? `${+s.speed.toFixed(2)} times faster` : `${+(1 / s.speed).toFixed(2)} times slower`} than it was taken (its pitch {s.speed > 1 ? 'higher' : 'lower'} by the same ratio)">×{s.speed >= 10 ? Math.round(s.speed) : +s.speed.toFixed(2)}</span>
    {/if}
    {#if s.recording}
      <span class="recinfo mono" title="Recording from {s.recording.label || 'the microphone'}">{fmtTime(s.recording.frames, s.recording.rate)}
        <span class="inmeter"><span style="width:{Math.max(0, Math.min(1, (dbfs(s.recording.peak) + 60) / 60)) * 100}%"></span></span></span>
    {/if}
  </div>
  <div class="tb-right">
    {#if s.playing}
      <Meter label="" value={s.meter.level} text={isFinite(hold) && hold > -90 ? `${hold.toFixed(0)} dB` : '−∞'} hot={hold > -1}
             title="Output peak (dBFS), before the volume" />
    {/if}
    <label class="volume" title="Listening volume: {s.volume <= -60 ? 'off' : `${s.volume.toFixed(1)} dB`} (double-click: 0 dB). It never changes the export.">
      <Icon name="volume" size={15} />
      <input type="range" min="-60" max="0" step="0.5" value={s.volume} oninput={(e) => (s.volume = +e.target.value)}
             ondblclick={() => (s.volume = 0)} style="--p:{((s.volume + 60) / 60) * 100}%" aria-label="Volume" />
    </label>
    {#if f}
      <span class="export">
        <button class="btn" onclick={c.wav24.run} title="{f.sel ? 'The selection' : 'The sound'}, as processed, as WAV 24-bit ({c.wav24.kbd})"><Icon name="download" size={13} />Export</button>
        <Menu label="Other formats" compact icon="chevdown" items={exports} align="right" title="Other formats: WAV 16-bit or 32-bit float, Opus; the recipe" />
      </span>
    {/if}
    <Menu label="Menu" icon="menu" {items} align="right" compact />
  </div>
</header>

<style>
  /* the transport stays in the middle whatever the sides hold */
  .tb3 { display: grid !important; grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr); }
  .tb3 .tb-left { min-width: 0; }
  .tb3 .tb-right { justify-self: end; }
  .namebox { justify-content: flex-start; }
  .namebox .name { text-align: left; padding-left: 2px; }
  .transport { display: flex; align-items: center; gap: 10px; }
  .play.big { width: 36px; height: 36px; }
  .speed { padding: 2px 7px; border-radius: 8px; background: var(--accent-soft); color: var(--accent); font-size: 11px; }
  .recinfo { display: inline-flex; align-items: center; gap: 8px; font-size: 11.5px; color: var(--hot); }
  .recinfo .inmeter { width: 70px; }
  /* the brand is at the top of the sidebar; on a narrow screen the sidebar is a row and the brand comes back here */
  .brand-mini { display: none; align-items: center; gap: 8px; font-weight: 600; font-size: 14.5px; color: var(--text); letter-spacing: -.02em; white-space: nowrap; }
  @media (max-width: 900px) { .brand-mini { display: inline-flex; } }
  .loopbtn { flex: none; width: 30px; height: 30px; display: grid; place-items: center; border-radius: 50%; color: var(--muted); }
  .loopbtn:hover { color: var(--text); background: var(--faint); }
  .loopbtn.on { color: var(--accent); background: var(--accent-soft); }
  .export { display: inline-flex; align-items: center; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); }
  .export > .btn { display: inline-flex; align-items: center; gap: 6px; border: 0; border-radius: 8px 0 0 8px; background: none; color: var(--text); font-weight: 500; }
  .export > .btn:hover { background: var(--faint); }
  .export :global(.opener.compact) { width: 26px; height: 28px; padding: 0; justify-content: center; border: 0; border-left: 1px solid var(--line); border-radius: 0 8px 8px 0; }
</style>
