<!-- Cepstrum.svelte — the real cepstrum of what its settings say (opts.scope: the selection, else the whole sound; the
     whole sound; interval markers, one curve each in its colour): the inverse transform of the log of the Welch
     spectrum's magnitude (analysis.wasm, frames as the spectrum's), on a quefrency axis in ms up to opts.qmax. A
     periodic sound peaks at its period: the strongest peak between 1 ms and 20 ms (1000 to 50 Hz) is named, with
     its F0 = 1 / q and note. Below 1 ms, the spectral envelope: drawn, left out of the vertical scale. Read by
     hovering (q, 1/q, every curve's value). -->
<script>
  import { session as s } from './session.svelte.js';
  import { noteName, fmtFreq } from './timefmt.js';
  import { spectrumScopes } from './reps.js';
  import { DPR, prepare } from './draw.js';

  let { opts, height = '320px' } = $props();
  const f = $derived(s.file);
  let canvas = $state(), w = $state(0), H = $state(0), hover = $state(null), curves = $state([]); // { c, name, color }
  const dpr = DPR;
  const scopes = $derived(spectrumScopes(f, opts));
  const qmax = $derived(opts.qmax ?? 25); // ms

  $effect(() => {
    const file = f, sc = scopes, size = opts.n, wv = opts.window, which = opts.chan ?? -1, ov = opts.overlap ?? 0.5, _ = s.version;
    if (!file || !sc.length) return;
    let live = true;
    Promise.all(sc.map((x) => s.engine.call('cepstrum', [file.pid, x.a, x.b, size, wv, which, ov]))).then((rs) => {
      if (live) curves = rs.map((x, i) => ({ c: x.c, name: sc[i].name, color: sc[i].color, rate: file.rate }));
    }).catch((e) => s.say(e.message, 'error'));
    return () => { live = false; };
  });

  // q in samples ↔ ms; the pitch peak looked for between 1 and 20 ms (and below qmax), parabolic between samples
  const Q1 = $derived(f ? Math.ceil(f.rate / 1000) : 1);
  const peak = $derived.by(() => {
    const c = curves[0]?.c, rate = curves[0]?.rate;
    if (!c || !rate) return null;
    const hi = Math.min(c.length - 2, Math.floor((rate * Math.min(20, qmax)) / 1000));
    let k = -1;
    for (let q = Q1; q <= hi; q++) if (k < 0 || c[q] > c[k]) k = q;
    if (k < 1) return null;
    const [a, b, d] = [c[k - 1], c[k], c[k + 1]], off = (a - d) / (2 * (a - 2 * b + d) || 1);
    const q = k + off;
    return { q, ms: (q * 1000) / rate, hz: rate / q, v: b - 0.25 * (a - d) * off };
  });

  $effect(() => {
    const cs = curves, width = w, _h = H, hv = hover, qm = qmax, pk = peak;
    if (!canvas || !cs.length || !width || !H || !f) return;
    const rate = cs[0].rate, { g, W, H: Hh, col } = prepare(canvas, width, H), B = 20 * dpr;
    g.fillStyle = col('--surface'); g.fillRect(0, 0, W, Hh);
    const kmax = Math.min(cs[0].c.length - 1, Math.round((rate * qm) / 1000));
    // the vertical scale: the values past 1 ms (the envelope below would flatten everything else)
    let lo = Infinity, hi = -Infinity;
    for (const cv of cs) for (let k = Q1; k <= kmax; k++) { lo = Math.min(lo, cv.c[k]); hi = Math.max(hi, cv.c[k]); }
    const pad = 0.08 * (hi - lo || 1); lo -= pad; hi += pad;
    const x = (k) => (k / kmax) * W, y = (v) => ((hi - v) / (hi - lo)) * (Hh - B);
    g.font = `${10.5 * dpr}px ${col('--mono')}`;
    const step = [0.5, 1, 2, 5, 10, 20].find((d) => qm / d <= 10) ?? 20;
    for (let t = step; t < qm; t += step) {
      const px = x((t * rate) / 1000);
      g.fillStyle = col('--faint'); g.fillRect(px, 0, 1, Hh - B);
      g.fillStyle = col('--muted'); g.fillText(`${+t.toFixed(1)}`, px + 3 * dpr, Hh - 6 * dpr);
    }
    g.fillStyle = col('--faint'); g.fillRect(0, y(0), W, 1); // zero
    g.fillStyle = col('--muted'); g.textAlign = 'right'; g.fillText('ms', W - 6 * dpr, Hh - 6 * dpr); g.textAlign = 'left';
    g.fillText('quefrency', 4 * dpr, 13 * dpr);
    // below 1 ms: the envelope, greyed
    g.fillStyle = 'rgba(128,128,128,0.10)'; g.fillRect(0, 0, x(Q1), Hh - B);
    g.save(); g.beginPath(); g.rect(0, 0, W, Hh - B); g.clip();
    for (const cv of cs) {
      g.strokeStyle = cv.color ?? col('--accent'); g.lineWidth = 1.3 * dpr; g.beginPath();
      for (let k = 0; k <= kmax; k++) (k ? g.lineTo : g.moveTo).call(g, x(k), y(cv.c[k]));
      g.stroke();
    }
    if (pk && pk.q <= kmax) {
      g.fillStyle = col('--warn'); g.beginPath(); g.arc(x(pk.q), y(pk.v), 3.2 * dpr, 0, 2 * Math.PI); g.fill();
    }
    g.restore();
    if (cs.length > 1 || cs[0].color) {
      let lx = 4 * dpr + g.measureText('quefrency').width + 16 * dpr;
      for (const cv of cs) {
        g.fillStyle = cv.color ?? col('--accent'); g.fillRect(lx, 8 * dpr, 12 * dpr, 3 * dpr);
        g.fillStyle = col('--text'); g.fillText(cv.name, lx + 16 * dpr, 13 * dpr);
        lx += g.measureText(cv.name).width + 30 * dpr;
      }
    }
    if (hv) { g.fillStyle = col('--text'); g.fillRect(hv.x * dpr, 0, 1, Hh - B); }
  });

  function move(e) {
    const r = canvas.getBoundingClientRect(), t = (e.clientX - r.left) / r.width, rate = curves[0]?.rate;
    if (!rate) return;
    const k = Math.round(t * Math.round((rate * qmax) / 1000));
    hover = { x: e.clientX - r.left, ms: (k * 1000) / rate, hz: k > 0 ? rate / k : null, all: curves.map((c) => ({ name: c.name, color: c.color, v: c.c[k] })) };
  }
</script>

<div class="spec ceps" style="height:{height}">
  <div class="plot" bind:clientWidth={w} bind:clientHeight={H}>
    <canvas bind:this={canvas} style="width:100%;height:{H}px" onpointermove={move} onpointerleave={() => (hover = null)}></canvas>
    {#if hover}<span class="readchip mono">{hover.ms.toFixed(2)} ms{#if hover.hz} · 1/q {fmtFreq(hover.hz, 1)}{/if}{#each hover.all as c} · {#if hover.all.length > 1}<b style="color:{c.color}">{c.name}</b> {/if}{c.v != null ? c.v.toFixed(3) : '…'}{/each}</span>{/if}
  </div>
  {#if peak}
    <div class="peaks" title="The strongest peak between 1 and 20 ms of quefrency: a periodic sound's period, its fundamental F0 = 1 / q (interpolated between samples)">
      <span class="muted">Peak{curves.length > 1 ? ` of ${curves[0].name}` : ''}</span>
      <span class="pk mono"><b>{peak.ms.toFixed(2)} ms</b> · F0 ≈ {fmtFreq(peak.hz, 1)} · {noteName(peak.hz)}</span>
    </div>
  {/if}
</div>

<style>
  .spec { display: flex; flex-direction: column; }
  .plot { position: relative; flex: 1; min-height: 120px; overflow: hidden; }
  canvas { position: absolute; inset: 0 auto auto 0; display: block; }
  .peaks { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; padding: 8px 14px 10px; border-top: 1px solid var(--line); font-size: 11.5px; }
  .pk { color: var(--muted); }
  .pk b { color: var(--text); font-weight: 600; }
</style>
