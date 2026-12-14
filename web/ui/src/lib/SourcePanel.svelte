<!-- SourcePanel.svelte — the Source tab of the panel on the right: where the sound comes from, all of it editable.
     The sound: its name (typed), what it is (an audio file, the sound of a video, a recording, a formula), its rate, channels
     and length; Resample. (The crop is an effect: the first card of the Effects tab, CropCard.) A sound from a
     formula: its code (FormulaPanel), made again on Apply. -->
<script>
  import { blurOnEnter as enter } from './fields.js';
  import { session as s, RATES } from './session.svelte.js';
  import Icon from './Icon.svelte';
  import Select from './Select.svelte';
  import FormulaPanel from './FormulaPanel.svelte';
  import { dbRef, dbRefLong, fmtQty } from './units.js';
  import { fmtTime, fmtFormat, fmtRate } from './timefmt.js';

  const f = $derived(s.file);
  const t = (fr) => fmtTime(fr, f.rate, s.unit);
  const full = $derived(f?.full ?? f?.length ?? 0); // the file as opened, whatever its crop
  // resample: the rate chosen, at first the usual one below (or above) this sound's
  let to = $state(16000);
  $effect(() => { if (f) to = f.rate === 48000 ? 44100 : 48000; });

  // where the sound comes from, in words
  const kind = $derived(!f ? '' : f.gen != null ? 'Code' : f.data ? 'Data' : f.from ? `Resampled from ${f.from}` : /^Recording \d+$/.test(f.name) ? 'Recording' : f.video ? 'Sound of a video' : 'Audio file');
  function rename(e) {
    const v = e.target.value.trim();
    if (v) f.name = v;
    else e.target.value = f.name;
  }
</script>

{#if f}
  <section class="is snd">
    <header class="is-head"><span class="grow">Sound</span></header>
    <div class="body">
      <input class="name" value={f.name} onchange={rename} onkeydown={enter} aria-label="Name of the sound" title="Its name: type to rename it" spellcheck="false" />
      <p class="what mono"><span class="kind">{kind}</span> · {fmtFormat(f.rate, f.channels)} · {t(full)}</p>
      <div class="irow rate">
        <span class="lab" title="Makes a new sound at another sample rate: this one as processed, its effects in it (windowed sinc, filtered against aliasing when going down). This sound stays as it is.">Resample</span>
        <span class="rs">
          <Select class="mono" value={to} onchange={(v) => (to = v)} label="New sample rate"
                  options={RATES.map((r) => ({ value: r, label: `${fmtRate(r)}${r === f.rate ? ' (this one)' : ''}`, disabled: r === f.rate }))} />
          <button class="btn ghost small" disabled={to === f.rate} onclick={() => s.resample(to)} title="A new sound at {fmtRate(to)}">New sound</button>
        </span>
      </div>
      {#if f.unit}<p class="what mono" title={dbRefLong(f)}>{f.unit}{f.scale && f.scale !== 1 ? ` ÷ ${fmtQty(f.scale, f.unit)}` : ''} · {dbRef(f)}</p>{/if}
      {#if Math.abs(s.speed - 1) > 0.001}<p class="what mono" title="Played at another rate than its own (8 to 192 kHz only)">heard ×{s.speed >= 10 ? Math.round(s.speed) : +s.speed.toFixed(2)}</p>{/if}
    </div>
  </section>

  {#if f.gen != null}
    <section class="is fml">
      <header class="is-head"><span class="grow hd"><Icon name="code" size={14} />Code<span class="lang mono" title="JavaScript: signal(t, n) is called once per sample (t in seconds, n its index) and returns a number, or an array for several channels">JavaScript</span></span></header>
      <FormulaPanel />
    </section>
  {/if}
{:else}
  <p class="is-empty">No sound open</p>
{/if}

<style>
  .body { padding: 0 12px 4px 16px; }
  .name { width: 100%; box-sizing: border-box; height: 30px; padding: 0 8px; margin-left: -8px; width: calc(100% + 8px); border: 1px solid transparent; border-radius: 6px;
    background: none; color: var(--text); font: inherit; font-size: 13.5px; font-weight: 600; }
  .name:hover { border-color: var(--line); }
  .name:focus { outline: none; border-color: var(--accent); background: var(--bg); }
  .what { margin: 2px 0 4px; color: var(--muted); font-size: 11px; }
  .kind { color: var(--text); }
  .rs { display: flex; gap: 6px; align-items: center; }
  .rs :global(.select) { flex: 1; min-width: 0; }
  /* the formula fills the rest of the tab */
  .hd { display: inline-flex; align-items: center; gap: 6px; }
  .lang { margin-left: 4px; padding: 1px 6px; border: 1px solid var(--line); border-radius: 5px; font-size: 10.5px; font-weight: 400; color: var(--muted); cursor: help; }
  .fml { flex: 1; min-height: 0; display: flex; flex-direction: column; border-bottom: 0; padding-bottom: 0; }
</style>
