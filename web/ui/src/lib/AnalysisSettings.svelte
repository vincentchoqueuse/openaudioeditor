<!-- AnalysisSettings.svelte — the settings of a computed representation (sp): a time-frequency one (its method, its
     own parameter: μ, ω0, smoothing; its window; the display) or the empirical modes (the decomposition, as the
     Hilbert-Huang spectrum's: EmdSettings), then the channel of a stereo sound and the computation budget with the
     pre-diagnosis (status: what it cost last). Every change redraws; onreset brings back the defaults. -->
<script>
  import { session as s } from './session.svelte.js';
  import Seg from './Seg.svelte';
  import Select from './Select.svelte';
  import { SCALES } from './freqscale.js';
  import { COLORMAPS, gradient, shownMap } from './colormap.js';
  import { theme } from './theme.svelte.js';
  import { CHANNELS } from './reps.js';
  import EmdSettings from './EmdSettings.svelte';
  import { PITCH_LOW, PITCH_HIGH, PITCH_FRAMES, NOTE_FLOORS, A4S, a4Of, nearestNote, isPitch, isChords, isRoll } from './methods.js';
  import { FAMILIES, METHODS, isCwt, isWv, isHht, reassigns, windowsFor, LENGTHS, SMOOTHINGS, BUDGETS, EMD_BUDGETS, WAVELETS, waveletOf, waveletValue, waveletName, isSpreadKernel, ms, secs } from './methods.js';
  import { EMD_BUDGET } from './reps.js';
  import { dbRef, dbRefLong, resolution, fmtDur, windowName } from './units.js';
  import { bounds } from './freqscale.js';
  import { fmtFreq } from './timefmt.js';

  import { remembered, remember } from './prefs.js';
  let { sp, status = null, onreset } = $props();
  // what is drawn, the budget and the reset: folded under Details (remembered)
  let more = $state(remembered('oaeditor.viewDetails', false));
  $effect(() => remember('oaeditor.viewDetails', more));
  const f = $derived(s.file);
  const rate = $derived(f?.rate ?? 44100);
  const tf = $derived(sp.kind === 'tf');
  const m = $derived(sp.method ?? 0);
  const emd = $derived(!tf || isHht(m)); // a decomposition: the modes' lanes, or the Hilbert-Huang spectrum
  const budgets = $derived(emd ? EMD_BUDGETS : BUDGETS);
  const st = $derived(status);
  const roll = $derived(isRoll(sp)); // the notes on a piano roll: no spectrogram, so none of its settings
  const shapes = $derived(windowsFor(m));
  // the wavelet's one setting: Morlet's ω0, the others' in wparams (a new object, the defaults being shared)
  const wv = $derived(waveletOf(sp));
  const wval = $derived(waveletValue(sp));
  const setW = (v) => { if ((sp.wavelet ?? 0) === 0) sp.omega0 = v; else sp.wparams = { ...sp.wparams, [sp.wavelet]: v }; };
  const winLabel = $derived(isCwt(m) ? 'Frame' : isWv(m) ? 'Lag window' : 'Window');

  // what the view shows at this zoom: one column every `hop` samples (its last tile's span over its columns)
  const hop = $derived(st?.span && st?.cols ? st.span / st.cols : null);
  const axis = $derived(f && tf ? bounds(sp, f.rate, f.band) : null);
  const SCALE_NAMES = { 0: 'linear', 1: 'logarithmic', 2: 'mel' };

  function pick(id) {
    if (isHht(id) !== isHht(sp.method)) sp.budget = isHht(id) ? EMD_BUDGET : 350; // the budgets differ in kind
    sp.method = id;
    if (reassigns(id) && sp.window === 1) sp.window = 0; // Hamming is biased for reassignment
    if (id === 7 && sp.smooth > sp.win) sp.smooth = sp.win;
    if (isSpreadKernel(id) && sp.win > 512) sp.win = 512; // its cost grows as L²
  }
</script>

{#if tf}
<div class="ptable">
  <div class="param">
    <span class="label">Method</span>
    <Select value={m} onchange={pick} label="Method" title={METHODS[m]?.help}
            options={FAMILIES.flatMap(([group, methods]) => methods.map((x) => ({ value: x.id, label: x.label, group })))} />
  </div>
</div>
{/if}

{#if emd}
  <EmdSettings {sp} />
{/if}

{#if tf && (isCwt(m) || m === 7 || m === 13)}
  <h3 class="sub">Parameter</h3>
  <div class="ptable">
    {#if isCwt(m)}
      <div class="param" title={wv.help}>
        <span class="label">Wavelet</span>
        <Select value={sp.wavelet ?? 0} onchange={(v) => (sp.wavelet = v)} label="Wavelet" options={WAVELETS.map((w) => ({ value: w.id, label: w.label }))} />
      </div>
      {#if wv.key}
        <div class="param" class:changed={wval !== wv.def} title={wv.help}>
          <span class="label" role="button" tabindex="-1" ondblclick={() => setW(wv.def)}>{wv.key}</span>
          <span class="rng"><input type="range" min={wv.min} max={wv.max} step={wv.step} value={wval} style="--p:{((wval - wv.min) / (wv.max - wv.min)) * 100}%" aria-label="{wv.label} {wv.key}"
            oninput={(e) => setW(+e.target.value)} ondblclick={() => setW(wv.def)} /></span>
          <span class="val mono">{+wval}</span>
        </div>
      {/if}
    {/if}
    {#if m === 13}
      {@const sg = sp.sigma ?? 1}
      {@const pos = Math.log10(sg)}
      <div class="param" class:changed={sg !== 1} title="σ of the Choi-Williams kernel: large = towards Wigner-Ville (sharp, interference kept); small = less interference, more smoothing">
        <span class="label" role="button" tabindex="-1" ondblclick={() => (sp.sigma = 1)}>σ</span>
        <span class="rng"><input type="range" min="-2" max="1.5" step="0.01" value={pos} style="--p:{((pos + 2) / 3.5) * 100}%" aria-label="Choi-Williams σ"
          oninput={(e) => (sp.sigma = +(10 ** +e.target.value).toPrecision(2))} ondblclick={() => (sp.sigma = 1)} /></span>
        <span class="val mono">{sg}</span>
      </div>
    {/if}
    {#if m === 7}
      <div class="param" title="Time smoothing (Hann): longer = fewer interference terms, coarser in time">
        <span class="label">Smoothing</span>
        <Select value={Math.min(sp.smooth, sp.win)} onchange={(v) => (sp.smooth = v)} label="Time smoothing"
                options={SMOOTHINGS.filter((n) => n <= sp.win).map((n) => ({ value: n, label: `${n} · ${ms(n, rate)}` }))} />
      </div>
    {/if}
  </div>
{/if}


{#if tf && isChords(m)}
  <h3 class="sub">Notes</h3>
  <div class="ptable">
    <div class="param" title="Piano roll: a row per key, the notes as bars, a keyboard in the margin. Spectrogram: the notes drawn over it, to check them against the sound">
      <span class="label">Drawn on</span>
      <div class="cell"><Seg wide items={[{ id: true, label: 'Piano roll' }, { id: false, label: 'Spectrogram' }]} value={roll} onpick={(id) => (sp.roll = id)} label="The notes drawn on" /></div>
    </div>
    <div class="param" title="A note starts this far under the loudest note around it at most: lower finds softer notes, and more that were not played">
      <span class="label">Floor</span>
      <Select value={sp.notesFloor ?? -20} onchange={(v) => (sp.notesFloor = v)} label="Floor of the notes"
              options={NOTE_FLOORS.map((v) => ({ value: v, label: `${v} dB` }))} />
    </div>
    <div class="param" title="The A above middle C the notes are named from. Auto: the tuning found in the sound, within a quarter tone of 440 Hz. Set it for an instrument tuned further away (415 Hz: a semitone under)">
      <span class="label">A4</span>
      <Select value={sp.a4 || 0} onchange={(v) => (sp.a4 = v)} label="A4, the tuning"
              options={A4S.map((v) => ({ value: v, label: v ? `${v} Hz` : st?.tuning === undefined || sp.a4 ? 'Auto' : `Auto · ${a4Of(st.tuning)}` }))} />
    </div>
    <div class="param" title="Stiff: each note's partials a little sharp of harmonic, fitted string by string (a piano, a guitar). Harmonic: exact multiples (an organ, winds)">
      <span class="label">Partials</span>
      <div class="cell"><Seg wide items={[{ id: true, label: 'Stiff' }, { id: false, label: 'Harmonic' }]} value={sp.notesStiff !== false} onpick={(id) => (sp.notesStiff = id)} label="Partials" /></div>
    </div>
  </div>
{/if}

{#if tf && isPitch(m)}
  <h3 class="sub">Pitch</h3>
  <div class="ptable">
    <div class="param" title="Piano roll: a row per key, the notes as bars, a keyboard in the margin. Spectrogram: the notes drawn over it, to check them against the sound">
      <span class="label">Drawn on</span>
      <div class="cell"><Seg wide items={[{ id: true, label: 'Piano roll' }, { id: false, label: 'Spectrogram' }]} value={roll} onpick={(id) => (sp.roll = id)} label="The notes drawn on" /></div>
    </div>
    <div class="param" title="The lowest note sought: its period must fit in the frame">
      <span class="label">Lowest</span>
      <Select value={nearestNote(PITCH_LOW, sp.pitchMin).hz} label="Lowest note" options={PITCH_LOW.map((n) => ({ value: n.hz, label: `${n.name} · ${n.hz.toFixed(1)} Hz` }))}
              onchange={(v) => { sp.pitchMin = v; if (rate / sp.pitchMin >= sp.pitchFrame) sp.pitchFrame = PITCH_FRAMES.find((k) => k > rate / sp.pitchMin) ?? 8192; }} />
    </div>
    <div class="param" title="The highest note sought">
      <span class="label">Highest</span>
      <Select value={nearestNote(PITCH_HIGH, sp.pitchMax).hz} onchange={(v) => (sp.pitchMax = v)} label="Highest note"
              options={PITCH_HIGH.filter((n) => n.hz < rate / 2).map((n) => ({ value: n.hz, label: `${n.name} · ${n.hz.toFixed(0)} Hz` }))} />
    </div>
    <div class="param" title="YIN's frame: longer = steadier on low notes, coarser in time (the hop is a quarter of it)">
      <span class="label">Frame</span>
      <Select value={sp.pitchFrame} onchange={(v) => (sp.pitchFrame = v)} label="pYIN frame"
              options={PITCH_FRAMES.filter((k) => k > rate / sp.pitchMin).map((k) => ({ value: k, label: `${k} · ${ms(k, rate)}` }))} />
    </div>
    <div class="param" title="The A above middle C the notes are named from. Auto: the tuning found in the sound, within a quarter tone of 440 Hz. Set it for an instrument tuned further away (415 Hz: a semitone under)">
      <span class="label">A4</span>
      <Select value={sp.a4 || 0} onchange={(v) => (sp.a4 = v)} label="A4, the tuning"
              options={A4S.map((v) => ({ value: v, label: v ? `${v} Hz` : st?.tuning === undefined || sp.a4 ? 'Auto' : `Auto · ${a4Of(st.tuning)}` }))} />
    </div>
    <div class="param">
      <span class="label">Notes</span>
      <div class="cell"><Seg wide items={[{ id: true, label: 'Shown' }, { id: false, label: 'F0 only' }]} value={sp.notes !== false} onpick={(id) => (sp.notes = id)} label="Notes" /></div>
    </div>
  </div>
{/if}

{#if (f?.channels ?? 1) > 1}
  <h3 class="sub">Channel</h3>
  <Seg wide items={CHANNELS} value={sp.chan ?? -1} onpick={(id) => (sp.chan = id)} label="Channel" />
{/if}

{#if tf && !emd && !roll}
<h3 class="sub">{winLabel}</h3>
<div class="ptable">
  <div class="param" title={isCwt(m) ? 'The frame the wavelets are computed in: its length sets the lowest frequency' : isWv(m) ? 'The lag window: the frequency smoothing of the Wigner-Ville' : 'The analysis window: longer = finer in frequency, coarser in time'}>
    <span class="label">Length</span>
    <Select value={sp.win} onchange={(v) => (sp.win = v)} label="{winLabel} length" options={LENGTHS.map((n) => ({ value: n, label: `${n} · ${ms(n, rate)}` }))} />
  </div>
  {#if isCwt(m)}
    <div class="param" title="Below this frequency the wavelet no longer fits in the frame: lengthen the frame, or take a shorter wavelet">
      <span class="label">Lowest freq.</span>
      <span class="cell mono">{st?.lowHz ? `${Math.round(st.lowHz)} Hz` : '…'}</span>
    </div>
  {:else}
    <div class="param" title="Hamming does not vanish at its ends: offered only where nothing is reassigned">
      <span class="label">Shape</span>
      <div class="cell"><Seg wide items={shapes} value={sp.window} onpick={(id) => (sp.window = id)} label="Window shape" /></div>
    </div>
  {/if}
</div>
{/if}

{#if tf && !roll}
<h3 class="sub">Display</h3>
<div class="ptable">
  <div class="param">
    <span class="label">Axis</span>
    <div class="cell"><Seg wide items={SCALES} value={sp.scale} onpick={(id) => (sp.scale = id)} label="Frequency axis" /></div>
  </div>
  <div class="param" class:changed={sp.floorDb !== -100} title="The level shown black">
    <span class="label" role="button" tabindex="-1" ondblclick={() => (sp.floorDb = -100)}>Floor</span>
    <span class="rng"><input type="range" min="-160" max="-40" step="1" value={sp.floorDb} style="--p:{((sp.floorDb + 160) / 120) * 100}%" aria-label="Floor (dB)"
      oninput={(e) => (sp.floorDb = Math.min(+e.target.value, sp.topDb - 10))} ondblclick={() => (sp.floorDb = -100)} /></span>
    <span class="val mono" title={dbRef(f)}>{sp.floorDb}</span>
  </div>
  <div class="param" class:changed={sp.topDb !== -10} title="The level shown brightest">
    <span class="label" role="button" tabindex="-1" ondblclick={() => (sp.topDb = -10)}>Top</span>
    <span class="rng"><input type="range" min="-60" max="0" step="1" value={sp.topDb} style="--p:{((sp.topDb + 60) / 60) * 100}%" aria-label="Top (dB)"
      oninput={(e) => (sp.topDb = Math.max(+e.target.value, sp.floorDb + 10))} ondblclick={() => (sp.topDb = -10)} /></span>
    <span class="val mono" title={dbRef(f)}>{sp.topDb}</span>
  </div>
  <div class="param">
    <span class="label">Colormap</span>
    <div class="cell maps" role="radiogroup" aria-label="Colormap">
      {#each COLORMAPS as c (c.id)}
        <button class="map" class:on={sp.cmap === c.id} role="radio" aria-checked={sp.cmap === c.id} title={c.label} aria-label={c.label} style="background:{(theme.rev, gradient(shownMap(c.id)))}" onclick={() => (sp.cmap = c.id)}></button>
      {/each}
    </div>
  </div>
</div>
{/if}

<details class="more" bind:open={more}>
<summary>Details</summary>
{#if tf && f && !roll}
<div class="drawn mono">
  <p title="{dbRefLong(f)}{isHht(m) ? ' (of each mode\'s instantaneous amplitude)' : isWv(m) ? '. Wigner-Ville is not positive: negative values at the floor' : ''}"><span class="k">Levels</span>{dbRef(f)}, {sp.floorDb} to {sp.topDb}</p>
  {#if isCwt(m)}
    <p title="Finer in time high up, finer in frequency low down"><span class="k">Resolution</span>by frequency ({waveletName(sp)})</p>
  {:else if !isHht(m)}
    <p><span class="k">{isWv(m) ? 'Lag window' : 'Window'}</span>{windowName(sp.window)} · {resolution(sp.win, f.rate)}</p>
  {/if}
  {#if hop}<p title="The view computes one column per pixel of its width: the time between columns follows the zoom"><span class="k">Columns</span>{st.cols}, every {fmtDur(hop / f.rate)}{st.reduced ? ` (budget: ${st.wanted} wanted)` : ''}</p>{/if}
  {#if axis}<p><span class="k">Frequencies</span>{SCALE_NAMES[sp.scale] ?? ''}, {fmtFreq(axis.fmin)} – {fmtFreq(axis.fmax)}{f.band ? ' (zoomed)' : ''}</p>{/if}
</div>
{/if}

<div class="ptable">
  <div class="param" title={emd ? 'The decomposition\'s work is estimated before computing, in ms on this machine; over the budget it is declined. It is kept while the view, the settings and the sound stay.' : 'The work is estimated before computing, in ms on this machine. Over the budget the view gets fewer columns; far over it, it is declined.'}>
    <span class="label">Budget</span>
    <div class="cell"><Seg wide items={budgets} value={sp.budget ?? (emd ? EMD_BUDGET : 350)} onpick={(id) => (sp.budget = id)} label="Budget" /></div>
  </div>
  <div class="param">
    <span class="label">Last view</span>
    <span class="cell cost mono" class:warn={st?.reduced} class:error={st?.tooHeavy}>
      {#if !st}…{:else if st.tooHeavy}declined (≈ {secs(st.fullMs)}){:else if st.reduced}{secs(st.ms)} · reduced (full ≈ {secs(st.fullMs)}){:else}{secs(roll ? st.pitchMs ?? 0 : st.ms)}{/if}
    </span>
  </div>
</div>


<div class="reset"><button class="tool" onclick={onreset} title="Back to the defaults">Reset these settings</button></div>
</details>


<style>
  .more { margin-top: 10px; }
  .more summary { cursor: pointer; padding: 6px 0; font-size: 11.5px; color: var(--muted); list-style: none; }
  .more summary::before { content: '›'; display: inline-block; width: 12px; transition: transform .1s; }
  .more[open] summary::before { transform: rotate(90deg); }
  .more summary:hover { color: var(--text); }
  .maps { display: flex; gap: 5px; }
  .map { flex: 1; height: 18px; min-width: 0; border-radius: 4px; border: 1px solid var(--line); cursor: pointer; }
  .map.on { outline: 2px solid var(--accent); outline-offset: 1px; }
  .hint { margin: 6px 0 0; }
  .reset { margin-top: 14px; }
  .reset .tool { height: 26px; font-size: 11.5px; }
  .param .cell.mono { font-size: 12px; }
  .cost { font-variant-numeric: tabular-nums; }
  .drawn { padding: 0 0 2px; font-size: 11px; color: var(--text); }
  .drawn p { margin: 3px 0; line-height: 1.45; }
  .drawn .k { display: inline-block; min-width: 88px; color: var(--muted); }
  .cost.warn { color: var(--warn); }
  .cost.error { color: var(--hot); }
</style>
