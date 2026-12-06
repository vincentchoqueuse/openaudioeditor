<!-- RecipeView.svelte — the Recipe view: every edit applied to the file since it was opened, in order, as the
     engine logs it (frames at the file's rate): first as a table, then as the JSON file it exports. Undo removes
     the last entry; the recipe is what a later version will replay on other files. -->
<script>
  import { fmtParam } from './slider.js';
  import { session as s } from './session.svelte.js';
  import ViewTitle from './ViewTitle.svelte';
  import Icon from './Icon.svelte';
  import { fmtTime } from './timefmt.js';

  const f = $derived(s.file);
  let recipe = $state(null);
  $effect(() => {
    const file = f, _ = s.version;
    if (!file) { recipe = null; return; }
    s.engine.call('recipe', [file.pid]).then((r) => (recipe = { ...r, file: file.name }));
  });
  const t = (fr) => fmtTime(fr, f.rate, s.unit);
  const names = $derived(Object.fromEntries((s.effects ?? []).map((e) => [e.id, e])));
  function what(op) {
    if (op.op === 'effect') {
      const e = names[op.effect];
      const ps = Object.entries(op.params).map(([k, v]) => {
        const p = e?.params.find((q) => q.id === k);
        if (p?.mask) return `${p.name} ${fmtParam(p, v)}`;
        return p?.labels.length ? p.labels[v - p.min] : `${p?.name ?? k} ${+v.toFixed(2)}${p?.unit ? ' ' + p.unit : ''}`;
      });
      return `${e?.name ?? op.effect}${ps.length ? ` · ${ps.join(', ')}` : ''}`;
    }
    if (op.op === 'insert') return `insert ${op.source}, ${t(op.length)}`;
    if (op.op === 'paste') return `paste ${t(op.length)}`;
    return op.op;
  }
</script>

<ViewTitle icon="recipe" label="Recipe" crumbs={f ? [{ label: f.name }, { label: `${recipe?.ops.length ?? 0} operations` }] : null} />

{#if !f}
  <p class="muted">No sound open</p>
{:else if recipe}
  <div class="toolbar">
    <span>Format <b class="mono">{recipe.format} v{recipe.version}</b> · {recipe.rate} Hz · {recipe.channels} ch</span>
    <span class="spacer"></span>
    <button class="tool" onclick={s.exportRecipe}><Icon name="down" size={14} />Export JSON</button>
  </div>
  <table class="dt">
    <thead><tr><th style="width:3em">#</th><th style="width:7em">Operation</th><th>Range</th><th>Details</th></tr></thead>
    <tbody>
      {#each recipe.ops as op, i}
        <tr><td class="muted">{i + 1}</td><td class="strong">{op.op}</td>
          <td class="mono">{op.start != null ? `${t(op.start)} – ${t(op.end)}` : `at ${t(op.at)}`}</td><td class="sum">{what(op)}</td></tr>
      {/each}
    </tbody>
  </table>
  <h3 class="sub">JSON</h3>
  <pre class="card json mono">{JSON.stringify(recipe, null, 2)}</pre>
{/if}

<style>
  .json { margin: 0; padding: 14px; font-size: 12px; overflow: auto; max-height: 50vh; white-space: pre; }
</style>
