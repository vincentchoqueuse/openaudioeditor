<!-- Overview.svelte — the whole file in a thin strip above the waveform, always there (the layout never moves) and
     aligned with its plot (the `GUTTER` of draw.js), as the overview of Ableton Live's clip view: the file as opened,
     the part kept by the crop lit, the rest greyed; the part in view as a box once zoomed in, and the playhead. A
     click centres the view there, a drag moves it, a double-click shows the whole file. Navigation only: the crop's
     ends are the flags on the waveform. The sound's times map onto the file through the crop (in proportion when
     edits changed its length). -->
<script>
  import { session as s } from './session.svelte.js';
  import { DPR, prepare, envelope, GUTTER } from './draw.js';
  import { fmtTime } from './timefmt.js';

  const f = $derived(s.file);
  let canvas = $state(), w = $state(0), peaks = $state(null);
  const H = 24;
  const pw = $derived(Math.max(1, w - GUTTER)); // the plot's width, as the waveform's under it
  const full = $derived(f?.full ?? f?.length ?? 0);
  const crop = $derived(f?.crop ?? [0, full]);
  const cropped = $derived(crop[0] > 0 || crop[1] < full);
  const t = (fr) => fmtTime(fr, f.rate, s.unit);
  // a time of the sound (frames) on the file, and back: through the crop, in proportion to the edits' length
  const k = $derived(f?.length ? (crop[1] - crop[0]) / f.length : 1);
  const toFile = (fr) => crop[0] + fr * k;

  // the whole file's peaks (they never change: the file as opened)
  $effect(() => {
    const file = f, width = pw, _c = file?.full;
    if (!file || !width) return;
    let live = true;
    s.engine.call('basePeaks', [file.pid, 0, file.full ?? file.length, Math.round(width)]).then((p) => { if (live) peaks = { p, bins: Math.round(width), nch: file.channels }; }).catch(() => {});
    return () => { live = false; };
  });

  $effect(() => {
    const pk = peaks, [a, b] = crop, n = full, width = pw, v = f?.view, ph = s.playhead, playing = s.playing, _k = k;
    if (!canvas || !pk || !width || !n || !v) return;
    const { g, W, H: Hh, col } = prepare(canvas, width, H), dpr = DPR;
    const lit = col('--accent'), dim = col('--track'), ia = (a / n) * pk.bins, ib = (b / n) * pk.bins;
    envelope(g, pk.p, pk.bins, pk.nch, W, Hh, (i) => (i >= ia && i <= ib ? lit : dim));
    const x = (ff) => (ff / n) * W, xa = x(a), xb = x(b);
    g.fillStyle = 'rgba(128,128,128,0.22)';
    g.fillRect(0, 0, xa, Hh); g.fillRect(xb, 0, W - xb, Hh);
    // the part in view, once zoomed in
    const x0 = x(toFile(v.start)), x1 = x(toFile(v.start + v.span));
    if (x1 - x0 < W * 0.995) {
      g.strokeStyle = col('--text'); g.lineWidth = 1.5 * dpr;
      g.strokeRect(x0 + dpr, dpr, Math.max(3 * dpr, x1 - x0 - 2 * dpr), Hh - 2 * dpr);
    }
    if (playing) { g.fillStyle = col('--text'); g.fillRect(x(toFile(ph)), 0, dpr, Hh); }
  });

  // a click centres the view there, a drag moves it (a click inside the box keeps where it was taken)
  let drag = null;
  const fileAt = (e) => {
    const r = canvas.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * full;
  };
  const soundAt = (e) => (fileAt(e) - crop[0]) / k; // past the sound too: the view can show the parts left out
  function down(e) {
    if (!f || e.button !== 0) return;
    e.preventDefault();
    canvas.setPointerCapture(e.pointerId);
    const fr = soundAt(e), v = f.view;
    drag = { off: fr >= v.start && fr <= v.start + v.span ? fr - v.start : v.span / 2 };
    s.setView(fr - drag.off, v.span);
  }
  function move(e) { if (drag && f) s.setView(soundAt(e) - drag.off, f.view.span); }
  function up() { drag = null; }
</script>

<div class="overview" bind:clientWidth={w} style="--g:{GUTTER}px">
  <canvas bind:this={canvas} style="width:{pw}px;height:{H}px" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}
          ondblclick={s.fit} role="slider" tabindex="-1" aria-label="The whole file: the part in view"
          aria-valuetext="kept {t(crop[0])} to {t(crop[1])}"
          title="The whole file, the part kept lit. Click or drag: the part in view · double-click: all of it"></canvas>
  {#if cropped}<span class="kept mono" title="Kept of the file">{t(crop[1] - crop[0])}</span>{/if}
</div>

<style>
  .overview { position: relative; display: flex; align-items: center; height: 24px; border-bottom: 1px solid var(--line); background: var(--faint); }
  canvas { display: block; touch-action: none; cursor: grab; }
  .kept { width: var(--g); text-align: center; font-size: 9.5px; color: var(--muted); }
</style>
