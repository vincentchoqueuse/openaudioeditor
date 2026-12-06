<!-- Spectrum.svelte — the Fourier spectrum as processed, of what its settings say (opts.scope): the whole sound
     (at first); the selection; or interval markers (ranges: one curve each, in its colour,
     named in a legend, to compare them on the same axes). A Welch average (analysis.wasm, frame and window from the
     settings) on a log frequency axis, read by hovering (every curve's level), with the strongest peaks of the
     first curve named in Hz and notes underneath (how its frames are laid is drawn in its settings). With lines on (opts.lines: root-MUSIC or ESPRIT), the
     subspace model of the analysed part's centre is drawn over it: the MUSIC pseudospectrum (dashed, its peak at the
     strongest line's level) and each line as a marker: a line down the plot at its frequency, a dot at its level.
     Hovered, a line is read in the corner (frequency, note, level, the decay time from ESPRIT's damping); under the
     plot, one line says what the model found, in place of the peaks, and List opens them all as a table
     (LinesDialog). -->
<script>
  import { session as s } from './session.svelte.js';
  import { noteName, fmtFreq } from './timefmt.js';
  import { fmtFreqTick, freqTicks } from './freqscale.js';
  import { densityOffset, dbRef, dbRefLong } from './units.js';
  import { spectrumScopes } from './reps.js';
  import { DPR, prepare, markLine, markSpan, markTag, tagSize } from './draw.js';
  import { hitMarker, startDrag, dragTo } from './markertools.js';

  let { opts, height = '320px' } = $props(); // height: the whole view's, the plot taking what the list leaves
  const f = $derived(s.file);
  let spec = $state(null), canvas = $state(), w = $state(0), hover = $state(null), sub = $state(null);
  const linesOn = $derived((opts.lines ?? 'off') !== 'off');
  const dpr = DPR;
  let H = $state(0); // the plot's height (CSS px), from its box
  // what is analysed: one stretch (the whole sound or the selection), or each interval marker chosen (its own curve)
  const scopes = $derived(spectrumScopes(f, opts));
  const range = $derived(scopes[0] ? [scopes[0].a, scopes[0].b] : null);
  const n = $derived(opts.n);
  let curves = $state([]); // { x, name, color } per scope; spec: the first (peaks, lines, readings)

  $effect(() => {
    const file = f, sc = scopes, size = opts.n, wv = opts.window, which = opts.chan ?? -1, ov = opts.overlap ?? 0.5, _ = s.version;
    if (!file || !sc.length) return;
    let live = true;
    Promise.all(sc.map((x) => s.engine.call('spectrum', [file.pid, x.a, x.b, size, wv, which, ov]))).then((rs) => {
      if (!live) return;
      curves = rs.map((x, i) => ({ x: x.db, name: sc[i].name, color: sc[i].color, frames: x.frames }));
      spec = { x: rs[0].db, n: size, rate: file.rate };
    }).catch((e) => s.say(e.message, 'error'));
    return () => { live = false; };
  });

  $effect(() => {
    const file = f, r = range, on = linesOn, o = { lines: opts.lines, subM: opts.subM ?? 64, order: opts.order ?? 'mdl', sines: opts.sines ?? 8 }, which = opts.chan ?? -1, _ = s.version;
    if (!file || !r || !on) { sub = null; return; }
    let live = true;
    s.engine.call('subspace', [file.pid, r[0], r[1], o, which]).then((x) => { if (live) sub = x && { ...x, rate: file.rate }; }).catch((e) => s.say(e.message, 'error'));
    return () => { live = false; };
  });
  const top = $derived(sub?.lines?.length ? Math.max(...sub.lines.map((l) => l.db)) : 0);
  // the lines worth reading: within 60 dB of the strongest (a model of noise finds lines in it too), 12 at most
  const shown = $derived(sub ? sub.lines.filter((l) => l.db > top - 60) : []);
  const lineName = $derived(opts.lines === 'esprit' ? 'ESPRIT' : 'root-MUSIC');
  // the model's lines as a table (LinesDialog): every one, by frequency, as the plot reads them
  function list() {
    const order = (opts.order ?? 'mdl') === 'set' ? '' : ` (${(opts.order ?? 'mdl').toUpperCase()})`;
    s.linesList = {
      method: lineName, unit, decay: opts.lines === 'esprit',
      what: `${f.name} · ${sub.r / 2} sinusoid${sub.r === 2 ? '' : 's'}${order} · the central ${sub.n} samples of ${scopes[0]?.name ?? 'the sound'}`,
      lines: [...sub.lines].sort((x, y) => x.hz - y.hz).map((l) => ({ hz: l.hz, level: l.db <= -239 ? null : D(l.db), tau: l.tau, faint: !shown.includes(l) })),
    };
  }
  const fmtTau = (t) => (!Number.isFinite(t) ? '∞' : t >= 1 ? `${t.toFixed(2)} s` : `${(t * 1000).toFixed(t < 0.01 ? 1 : 0)} ms`);


  // the levels shown: the power, normalized so a sinusoid of amplitude A reads 20·log10(A) (dBFS for a sound), or
  // with opts.density the power spectral density (dB/Hz: the power less 10·log10(2 · ENBW in Hz))
  const off = $derived(opts.density && spec && f ? densityOffset(opts.window ?? 0, spec.n, f.rate) : 0);
  const D = (raw) => raw - off;
  $effect(() => { void opts.density; dv = null; }); // another unit: the level zoom starts again
  const unit = $derived(`${dbRef(f)}${opts.density ? '/Hz' : ''}`);
  const FMIN = $derived(Math.min(20, (f?.rate ?? 44100) / 2000)), TOP = $derived(Math.ceil(-off / 10) * 10), FLOOR = $derived(TOP - 120);
  // the zoom: the frequencies shown (Ctrl/⌘ + wheel, around the pointer; the wheel then moves along) and the levels
  // (Alt + wheel); a double-click shows all again. Not remembered: a look, not a setting.
  let fv = $state(null), dv = $state(null); // [lo, hi] Hz, [top, floor] dB; null: all
  const fr = (fmax) => fv ?? [FMIN, fmax];
  const xOf = (fq, fmax) => { const [lo, hi] = fr(fmax); return Math.log(fq / lo) / Math.log(hi / lo); };
  const fqAt = (t, fmax) => { const [lo, hi] = fr(fmax); return lo * (hi / lo) ** t; };
  function wheel(e) {
    if (!f) return;
    const fmax = f.rate / 2, r = canvas.getBoundingClientRect(), tx = (e.clientX - r.left) / r.width;
    const dy = Math.max(-60, Math.min(60, e.deltaY * (e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? 600 : 1))), k = Math.exp(dy * 0.01);
    if (e.altKey) {
      e.preventDefault();
      const [t0, f0] = dv ?? [TOP, FLOOR], ty = (e.clientY - r.top) / (r.height - 20), at = t0 - ty * (t0 - f0);
      const span = Math.min(TOP - FLOOR, Math.max(6, (t0 - f0) * k));
      dv = span >= TOP - FLOOR ? null : [at + (t0 - at) * (span / (t0 - f0)), at - (at - f0) * (span / (t0 - f0))];
    } else if (e.ctrlKey || e.metaKey || fv) {
      e.preventDefault();
      const [lo, hi] = fr(fmax), L = Math.log(FMIN), R = Math.log(fmax);
      let a = Math.log(lo), b = Math.log(hi);
      if (e.ctrlKey || e.metaKey) {
        const c = a + tx * (b - a), span = Math.min(R - L, Math.max(Math.log(1.05), (b - a) * k));
        a = c - tx * span; b = a + span;
      } else { // moved along, in proportion to what is shown
        const dx = (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) / r.width * (b - a);
        a += dx; b += dx;
      }
      if (a < L) { b += L - a; a = L; }
      if (b > R) { a -= b - R; b = R; }
      fv = b - a >= R - L - 1e-9 ? null : [Math.exp(Math.max(L, a)), Math.exp(b)];
    }
  }
  $effect(() => { const el = canvas; if (!el) return; el.addEventListener('wheel', wheel, { passive: false }); return () => el.removeEventListener('wheel', wheel); });

  const peaks = $derived.by(() => {
    if (!spec || !f) return [];
    const sp = spec.x, out = [];
    for (let k = 2; k < sp.length - 2; k++)
      if (sp[k] > sp[k - 1] && sp[k] >= sp[k + 1] && sp[k] > sp[k - 2] && sp[k] >= sp[k + 2] && sp[k] > -90) out.push(k);
    out.sort((a, b) => sp[b] - sp[a]);
    // parabolic interpolation of the peak between bins
    return out.slice(0, 5).map((k) => {
      const [a, b, c] = [sp[k - 1], sp[k], sp[k + 1]], d = (a - c) / (2 * (a - 2 * b + c) || 1);
      return { hz: ((k + d) * f.rate) / spec.n, db: b - 0.25 * (a - c) * d };
    });
  });

  $effect(() => {
    const sp = spec, file = f, width = w, hv = hover, _h = H, _z = [fv, dv], _o = off, _c = curves, _mk = f?.markers?.map((m) => `${m.kind}${m.at}${m.to}${m.name}${m.color}`).join() + s.markerFocus;
    if (!canvas || !sp || !file || !width || !H) return;
    const { g, W, H: Hh, col } = prepare(canvas, width, H), B = 20 * dpr;
    g.fillStyle = col('--surface'); g.fillRect(0, 0, W, Hh);
    const fmax = file.rate / 2, [dTop, dFloor] = dv ?? [TOP, FLOOR], y = (db) => ((dTop - db) / (dTop - dFloor)) * (Hh - B);
    const [flo, fhi] = fr(fmax);
    g.font = `${10.5 * dpr}px ${col('--mono')}`;
    for (const fq of freqTicks(1, flo, fhi)) {
      const x = xOf(fq, fmax) * W;
      g.fillStyle = col('--faint'); g.fillRect(x, 0, 1, Hh - B);
      const lab = fmtFreqTick(fq);
      if (x + 3 * dpr + g.measureText(lab).width > W - 2 * dpr) continue; // no label cut by the edge
      g.fillStyle = col('--muted'); g.fillText(lab, x + 3 * dpr, Hh - 6 * dpr);
    }
    const step = [1, 2, 5, 10, 20].find((d) => (dTop - dFloor) / d <= 8) ?? 20;
    for (let db = Math.floor(dTop / step) * step; db > dFloor; db -= step) {
      if (db >= dTop) continue;
      g.fillStyle = col('--faint'); g.fillRect(0, y(db), W, 1);
      g.fillStyle = col('--muted'); g.fillText(`${db}`, 4 * dpr, y(db) - 3 * dpr);
    }
    g.fillStyle = col('--muted'); g.fillText(unit, 4 * dpr, 13 * dpr); // the unit of the levels, on top of their axis
    // the legend: each interval's curve, its colour and name (drawn, so an image saved keeps it)
    if (curves.length > 1 || curves[0]?.color) {
      let lx = 4 * dpr + g.measureText(unit).width + 16 * dpr;
      for (const cv of curves) {
        g.fillStyle = cv.color ?? col('--accent'); g.fillRect(lx, 8 * dpr, 12 * dpr, 3 * dpr);
        g.fillStyle = col('--text'); g.fillText(cv.name, lx + 16 * dpr, 13 * dpr);
        lx += g.measureText(cv.name).width + 30 * dpr;
      }
    }
    g.textAlign = 'right'; g.fillText('Hz', W - 6 * dpr, 13 * dpr); g.textAlign = 'left'; // the frequencies' unit, top right
    g.save(); g.beginPath(); g.rect(0, 0, W, Hh - B); g.clip();
    for (const cv of curves.length && curves[0].x.length === sp.x.length ? curves : [{ x: sp.x }]) {
      g.strokeStyle = cv.color ?? col('--accent'); g.lineWidth = 1.4 * dpr; g.beginPath();
      let started = false;
      for (let k = 1; k < cv.x.length; k++) {
        const fq = (k * file.rate) / sp.n;
        if (fq < flo * 0.98 || fq > fhi * 1.02) { if (started && fq > fhi) break; continue; }
        const px = xOf(fq, fmax) * W, py = Math.min(Hh - B, y(D(cv.x[k])));
        started ? g.lineTo(px, py) : (g.moveTo(px, py), (started = true));
      }
      g.stroke();
    }
    const su = sub;
    if (su && su.rate === file.rate) {
      // the pseudospectrum on its log grid from w0 to π, its peak at the strongest line's level
      const K = su.pseudo.length, f0 = (su.w0 * file.rate) / (2 * Math.PI);
      g.save(); g.setLineDash([4 * dpr, 3 * dpr]); g.strokeStyle = col('--muted'); g.lineWidth = 1 * dpr; g.beginPath();
      let on = false;
      for (let i = 0; i < K; i++) {
        const fq = f0 * (fmax / f0) ** (i / (K - 1));
        if (fq < FMIN) continue;
        const px = xOf(fq, fmax) * W, py = Math.max(0, Math.min(Hh - B, y(D(su.pseudo[i] + top))));
        on ? g.lineTo(px, py) : (g.moveTo(px, py), (on = true));
      }
      g.stroke(); g.restore();
      // each line as a marker: a line down the plot at its frequency, a dot at its level; the one hovered stands out
      g.fillStyle = g.strokeStyle = col('--warn');
      for (const l of shown) {
        if (l.hz < FMIN || l.hz > fmax) continue;
        const px = Math.round(xOf(l.hz, fmax) * W), py = Math.max(0, Math.min(Hh - B, y(D(l.db)))), on = l === hv?.line;
        g.globalAlpha = on ? 1 : 0.45; g.lineWidth = (on ? 2 : 1) * dpr;
        g.beginPath(); g.moveTo(px, 0); g.lineTo(px, Hh - B); g.stroke();
        g.globalAlpha = 1;
        g.beginPath(); g.arc(px, py, (on ? 4.5 : 3) * dpr, 0, 2 * Math.PI); g.fill();
        if (on) { g.strokeStyle = col('--surface'); g.lineWidth = 1.5 * dpr; g.stroke(); g.strokeStyle = col('--warn'); }
      }
    }
    // the frequency markers (a line) and bands (a tinted span), across the plot, named at the top
    g.font = `600 ${10 * dpr}px ${col('--mono')}`;
    for (const m of file.markers ?? []) {
      if (m.kind === 'band' && m.to > flo && m.at < fhi) {
        const x0 = xOf(Math.max(m.at, flo), fmax) * W;
        markSpan(g, m.color, true, x0, xOf(Math.min(m.to, fhi), fmax) * W, 0, Hh - B, dpr, 0.14);
        markTag(g, m.name, m.color, x0, 20 * dpr, dpr, m.id === s.markerFocus);
      } else if (m.kind === 'freq' && m.at >= flo && m.at <= fhi) {
        const x = xOf(m.at, fmax) * W;
        markLine(g, m.color, true, x, 0, Hh - B, dpr);
        markTag(g, m.name, m.color, Math.round(x), 20 * dpr, dpr, m.id === s.markerFocus);
      }
    }
    g.restore();
    if (hv) { g.fillStyle = col('--text'); g.fillRect(hv.x * dpr, 0, 1, Hh - B); }
  });

  // ---- frequency markers on the spectrum (markertools.js): an end dragged, or one made with the tool in hand ----
  let mdrag = null;
  const markerMap = () => {
    const fx = (hz) => xOf(Math.max(1e-9, hz), f.rate / 2) * w, lo = fv ? fv[0] : 0;
    // the name tags, at the top (a band's at its start in view)
    return { fx, tag: (m) => ({ x: m.kind === 'band' ? fx(Math.max(m.at, lo)) : Math.round(fx(m.at)), y: 20, ...tagSize(m.name) }) };
  };
  const at = (e) => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  const hzAt = (e) => { const r = canvas.getBoundingClientRect(); return fqAt(Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), f.rate / 2); };
  function down(e) {
    if (!f || e.button !== 0) return;
    const hit = hitMarker(f.markers, ...at(e), markerMap());
    const tool = s.markerTool;
    if (hit) { mdrag = startDrag(hit.m, hit.part, 'x', hit.part === 'body' ? hzAt(e) : null, 1, f.rate / 2); s.markerFocus = hit.m.id; }
    else if (!tool) s.markerFocus = null;
    else if (tool === 'freq') mdrag = { ...startDrag(s.addMarker('freq', hzAt(e)), 'at', 'x'), made: true };
    else if (tool === 'band') { const hz = hzAt(e); mdrag = { ...startDrag(s.addMarker('band', hz, null, hz * 1.0001, true), 'to', 'x'), made: true }; }
    else if (tool) { s.say('Time markers: on the waveform or a time-frequency view'); return; }
    if (mdrag) canvas.setPointerCapture(e.pointerId);
  }
  function up(e) {
    if (!mdrag) return;
    const d = mdrag;
    mdrag = null;
    s.endMarkerDrag(d, !!d.made);
    if (!d.moved && !d.made) s.markerEdit = { id: d.m.id, x: e.clientX, y: e.clientY }; // a click on it: its bubble
  }
  // a double-click on a marker: its name to type; elsewhere, all of the spectrum again
  function dbl(e) {
    const hit = f ? hitMarker(f.markers, ...at(e), markerMap()) : null;
    if (hit) s.markerEdit = { id: hit.m.id, x: e.clientX, y: e.clientY, name: true };
    else { fv = null; dv = null; }
  }

  function move(e) {
    if (mdrag) { dragTo(mdrag, hzAt(e)); }
    else if (f) {
      const hit = hitMarker(f.markers, ...at(e), markerMap());
      canvas.style.cursor = hit ? (hit.part === 'body' ? 'move' : 'ew-resize') : s.markerTool === 'freq' || s.markerTool === 'band' ? 'crosshair' : '';
    }
    const r = canvas.getBoundingClientRect(), t = (e.clientX - r.left) / r.width;
    const fq = fqAt(t, f.rate / 2), k = Math.round((fq * n) / f.rate);
    // the model's line under the pointer (within 6 px of its frequency; the nearest), read in place of the curve
    const px = e.clientX - r.left;
    let line = null, best = 6;
    if (sub) for (const l of shown) { const d = Math.abs(xOf(l.hz, f.rate / 2) * r.width - px); if (d <= best) { best = d; line = l; } }
    hover = { x: px, fq, line, db: spec?.x?.[k], all: curves.length > 1 ? curves.map((c) => ({ name: c.name, color: c.color, db: c.x[k] })) : null };
    s.hoverFreq = fq; // a frequency marker (⇧M) goes there
  }
  const hz = (fq) => fmtFreq(fq, 3);
</script>

<div class="spec" style="height:{height}">
<div class="plot" bind:clientWidth={w} bind:clientHeight={H}>
  <canvas bind:this={canvas} style="width:100%;height:{H}px" onpointermove={move} onpointerdown={down} onpointerup={up} onpointercancel={up} onpointerleave={() => { hover = null; s.hoverFreq = null; }}
          ondblclick={dbl} title="Ctrl/⌘ + wheel: zoom in frequency (then the wheel moves along) · Alt + wheel: zoom in level · double-click: all"></canvas>
  {#if fv || dv}<button class="zy mono" onclick={() => { fv = null; dv = null; }} title="Zoomed: click (or double-click the plot) to see all again">↔ {fv ? `${fmtFreqTick(fv[0])}–${fmtFreqTick(fv[1])} Hz` : 'all'} · ↕ {dv ? `${Math.round(dv[1])}…${Math.round(dv[0])} ${unit}` : 'all'}</button>{/if}
  {#if hover?.line}<span class="readchip mono line" title="A line of the model: its level at the start of the analysed part{opts.lines === 'esprit' ? ', its decay time τ (to 1/e) from the damping' : ''}">{lineName} · <b>{hz(hover.line.hz)}</b> · {noteName(hover.line.hz)} · {D(hover.line.db).toFixed(1)} {unit}{opts.lines === 'esprit' ? ` · τ ${fmtTau(hover.line.tau)}` : ''}</span>
  {:else if hover}<span class="readchip mono" title={dbRefLong(f)}>{hz(hover.fq)} · {noteName(hover.fq)}{#if hover.all}{#each hover.all as c} · <b style="color:{c.color}">{c.name}</b> {c.db != null ? D(c.db).toFixed(1) : '…'}{/each} {unit}{:else} · {hover.db != null ? D(hover.db).toFixed(1) : '…'} {unit}{/if}</span>{/if}

</div>
{#if linesOn && sub}
  <div class="peaks" title="The model's lines within 60 dB of the strongest, as markers on the plot: point at one to read it">
    <span class="muted">{lineName} · {sub.r / 2} sinusoid{sub.r === 2 ? '' : 's'}{(opts.order ?? 'mdl') === 'set' ? '' : ` (${(opts.order ?? 'mdl').toUpperCase()})`}{shown.length < sub.lines.length ? `, ${shown.length} within 60 dB` : ''} · {sub.n} samples · {Math.round(sub.ms)} ms</span>
    <button class="btn ghost small list" onclick={list} disabled={!sub.lines.length} title="Every line of the model as a table: frequency, note, level{opts.lines === 'esprit' ? ', decay' : ''}">List</button>
  </div>
{:else if peaks.length}
  <div class="peaks" title="The strongest peaks, interpolated between bins">
    <span class="muted">Peaks{curves.length > 1 ? ` of ${curves[0].name}` : ''}</span>
    {#each peaks as p}<span class="pk mono"><b>{hz(p.hz)}</b> {noteName(p.hz)} · {D(p.db).toFixed(1)} {unit}</span>{/each}
  </div>
{/if}

</div>

<style>
  .spec { display: flex; flex-direction: column; }
  .plot { position: relative; flex: 1; min-height: 120px; overflow: hidden; }
  canvas { position: absolute; inset: 0 auto auto 0; }
  canvas { display: block; }
  .peaks { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; padding: 8px 14px 10px; border-top: 1px solid var(--line); font-size: 11.5px; }
  .pk { color: var(--muted); }
  .zy { position: absolute; top: 6px; right: 8px; height: 22px; padding: 0 8px; border-radius: 7px; background: var(--accent-soft); color: var(--accent); font-size: 11px; }
  .pk b { color: var(--text); font-weight: 600; }
  .readchip.line { color: var(--warn); }
  .readchip.line b { font-weight: 600; }
  .list { margin-left: auto; height: 22px; padding: 0 9px; font-size: 11.5px; border-radius: 6px; }
</style>
