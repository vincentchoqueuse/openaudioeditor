<!-- LinesDialog.svelte — the lines a subspace model (root-MUSIC, ESPRIT) found on the Spectrum, as a table: opened by
     List under the plot (session.linesList, set by Spectrum.svelte with the values as the plot reads them), closed by
     Escape, a click outside or Close. Every line of the model, by frequency; those the plot leaves out (more than
     60 dB under the strongest) are dimmed; one the fit gave no amplitude has no level (—). Copy puts the table on the clipboard, tab-separated, for a spreadsheet. -->
<script>
  import { session as s } from './session.svelte.js';
  import { noteName } from './timefmt.js';
  import { writeText } from './clipboard.js';
  import Icon from './Icon.svelte';

  const d = $derived(s.linesList);
  const tau = (t) => (!Number.isFinite(t) ? '∞' : t >= 1 ? `${t.toFixed(2)} s` : `${(t * 1000).toFixed(t < 0.01 ? 1 : 0)} ms`);
  const close = () => (s.linesList = null);
  async function copy() {
    const head = ['Frequency (Hz)', 'Note', `Level (${d.unit})`, ...(d.decay ? ['Decay (s)'] : [])];
    const rows = d.lines.map((l) => [l.hz.toFixed(3), noteName(l.hz), l.level == null ? '' : l.level.toFixed(2), ...(d.decay ? [Number.isFinite(l.tau) ? l.tau.toPrecision(4) : 'inf'] : [])]);
    s.say((await writeText([head, ...rows].map((r) => r.join('\t')).join('\n'))) ? `${rows.length} line${rows.length === 1 ? '' : 's'} copied` : 'Could not copy: the browser refused the clipboard');
  }
</script>

{#if d}
  <div class="scrim" role="presentation" onclick={(e) => { if (e.target === e.currentTarget) close(); }}>
    <div class="dialog lines" role="dialog" aria-label="Lines of the model">
      <h2>{d.method} lines</h2>
      <p class="muted">{d.what}</p>
      <div class="scroll">
        <table class="dt">
          <thead><tr><th class="n">#</th><th>Frequency</th><th>Note</th><th class="r">Level</th>{#if d.decay}<th class="r" title="The time the line takes to fall to 1/e, from its damping">Decay</th>{/if}</tr></thead>
          <tbody>
            {#each d.lines as l, i}
              <tr class:off={l.faint} title={l.faint ? 'More than 60 dB under the strongest: not drawn on the plot' : null}>
                <td class="n muted">{i + 1}</td><td class="mono strong">{l.hz.toFixed(l.hz < 1000 ? 2 : 1)} Hz</td><td class="mono">{noteName(l.hz)}</td>
                <td class="mono r">{l.level == null ? '—' : `${l.level.toFixed(1)} ${d.unit}`}</td>{#if d.decay}<td class="mono r">{tau(l.tau)}</td>{/if}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="row">
        <button class="btn ghost" onclick={copy} title="The table on the clipboard, tab-separated: paste it in a spreadsheet"><Icon name="copy" size={14} />Copy</button>
        <button class="primary" onclick={close}>Close</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .lines { width: min(520px, 94vw); max-height: 86vh; }
  .scroll { overflow: auto; min-height: 0; }
  .dt { margin: 0; }
  .dt td { height: 30px; }
  .dt th { position: sticky; top: 0; background: var(--surface); padding-top: 2px; }
  .n { width: 3.6em; }
  .r { text-align: right; }
  tr.off td { color: var(--muted); opacity: .6; }
  .row .btn { display: inline-flex; align-items: center; gap: 6px; }
</style>
