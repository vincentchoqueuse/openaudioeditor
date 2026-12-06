<!-- DataImport.svelte — the dialog that opens a signal from data (dataimport.js: a table of numbers, a NumPy array):
     what was found (rows, columns, delimiter, header), the first rows, the columns to keep as channels (up to 8), the
     time column if one (its steps give the sampling rate; else it is typed), the unit of the values, and whether to
     divide them by their peak (so they fill the waveform and the levels; the factor is kept and said: the levels
     are then in dB re that peak, the axes in the unit). Open makes it a sound like any other. -->
<script>
  import { session as s } from './session.svelte.js';
  import { peakOf } from './dataimport.js';
  import { fmtQty } from './units.js';
  import { parseRate } from './timefmt.js';

  const d = $derived(s.dataImport);
  const p = $derived(d?.parsed);
  let keep = $state([]), timeCol = $state(-1), rate = $state(''), unit = $state(''), scale = $state(true);
  // the dialog's first state from what was found: every column but the time, its rate, a unit read in a header
  $effect(() => {
    if (!p) return;
    timeCol = p.timeCol;
    keep = p.columns.map((_, i) => i).filter((i) => i !== p.timeCol).slice(0, 8);
    rate = p.rate ? `${+p.rate.toPrecision(8)}` : '';
    unit = p.columns.find((c, i) => i !== p.timeCol && c.unit)?.unit ?? '';
    scale = true;
  });
  const hz = $derived(parseRate(rate));
  const ok = $derived(keep.length > 0 && Number.isFinite(hz) && hz >= 1 && hz <= 10e6);
  const peak = $derived(p && keep.length ? peakOf(p, keep) : 0);
  function toggle(i) {
    if (i === timeCol) return;
    keep = keep.includes(i) ? keep.filter((x) => x !== i) : [...keep, i].sort((a, b) => a - b).slice(0, 8);
  }
  function asTime(i) {
    timeCol = timeCol === i ? -1 : i;
    if (timeCol === i) {
      keep = keep.filter((x) => x !== i);
      const v = p.columns[i].values;
      if (v.length > 1 && v[v.length - 1] > v[0]) rate = `${+((v.length - 1) / (v[v.length - 1] - v[0])).toPrecision(8)}`;
    }
  }
  // a value of the preview, at most 6 significant digits
  const short = (x) => { const v = Number(String(x ?? '').replace(',', '.')); return x == null || x === '' ? '' : Number.isFinite(v) ? `${+v.toPrecision(6)}` : x; };
  const close = () => (s.dataImport = null);
  const open = () => s.openDataAs({ keep, rate: hz, unit: unit.trim(), scale: scale && peak > 0 ? peak : 1 });
</script>

{#if p}
  <div class="scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) close(); }} onkeydown={(e) => e.key === 'Escape' && close()}>
    <div class="dialog di" role="dialog" aria-label="Open data">
      <h2>Open {d.file.name}</h2>
      <p class="muted small">{p.note}</p>
      <div class="tbl">
        <table class="mono">
          <thead>
            <tr>{#each p.columns as c, i}<th class:on={keep.includes(i)} class:time={i === timeCol}>
              <label class="ck"><input type="checkbox" checked={keep.includes(i)} disabled={i === timeCol} onchange={() => toggle(i)} /> {c.name}</label>
              <button class="tm" class:on={i === timeCol} onclick={() => asTime(i)} title="This column is the time: its steps give the sampling rate">time</button>
            </th>{/each}</tr>
          </thead>
          <tbody>{#each p.preview.slice(1) as row}<tr>{#each p.columns as _, i}<td class:time={i === timeCol} class:off={!keep.includes(i) && i !== timeCol}>{short(row[i])}</td>{/each}</tr>{/each}</tbody>
        </table>
      </div>
      <div class="grid">
        <label>Sampling rate (Hz)
          <input class="mono" value={rate} oninput={(e) => (rate = e.target.value)} placeholder="e.g. 250" aria-label="Sampling rate in Hz" />
          <span class="sub">{#if timeCol >= 0}from the time column{:else}no time column: type it{/if}{#if ok} · {p.rows} samples last {+(p.rows / hz).toPrecision(4)} s{/if}</span>
        </label>
        <label>Unit of the values
          <input class="mono" value={unit} oninput={(e) => (unit = e.target.value)} placeholder="V, g, Pa… (empty: as a sound, 1 = full scale)" aria-label="Unit" />
          <span class="sub">{unit.trim() ? `axes in ${unit.trim()}, levels in dB re ${scale && peak ? fmtQty(peak, unit.trim()) : `1 ${unit.trim()}`}` : 'none: the values are a sound\'s, 1 = full scale, levels in dBFS'}</span>
        </label>
      </div>
      <label class="row1"><input type="checkbox" checked={scale} onchange={(e) => (scale = e.target.checked)} />
        <span title="The signal then fills the views and its levels start at 0 dB; the factor is kept, the axes still say the values">Divide by the peak ({peak ? fmtQty(peak, unit.trim()) : '…'})</span></label>
      {#if ok && (hz < 8000 || hz > 192000)}<p class="muted small" title="Played at {hz < 8000 ? 8000 : 192000} Hz; the rate is kept to the hertz">Heard {hz < 8000 ? `${+(8000 / hz).toFixed(1)}× faster` : `${+(hz / 192000).toFixed(1)}× slower`}</p>{/if}
      <div class="row">
        <button class="tool" onclick={close}>Cancel</button>
        <button class="primary" disabled={!ok} onclick={open}>Open {keep.length} channel{keep.length === 1 ? '' : 's'}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .di { width: min(720px, 96vw); max-height: 90vh; overflow: auto; }
  .tbl { overflow: auto; max-height: 220px; border: 1px solid var(--line); border-radius: 8px; }
  table { border-collapse: collapse; font-size: 11px; width: 100%; }
  th, td { padding: 4px 8px; border-bottom: 1px solid var(--line); text-align: right; white-space: nowrap; }
  th { position: sticky; top: 0; background: var(--faint); font-weight: 500; text-align: left; }
  th .ck { display: inline-flex; flex-direction: row; align-items: center; gap: 5px; color: var(--text); font-size: 11px; }
  .tm { margin-left: 6px; padding: 1px 6px; border-radius: 5px; font-size: 10px; color: var(--muted); border: 1px solid var(--line); }
  .tm.on, th.time .tm { color: var(--on-accent, #fff); background: var(--accent); border-color: var(--accent); }
  td.time { color: var(--accent); }
  td.off { color: var(--muted); opacity: .6; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .sub { font-size: 11px; color: var(--muted); }
  .row1 { flex-direction: row !important; align-items: flex-start; gap: 8px !important; font-size: 12px; color: var(--text) !important; line-height: 1.4; }
  .row1 input { margin-top: 2px; }
  .small { font-size: 11.5px; }
</style>
