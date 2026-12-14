<!-- Waveform.svelte — the editor's main canvas: a time ruler, then either the waveform (one lane per channel: min/max
     peaks from the engine's pyramid, the samples themselves once zoomed past one per pixel, clipped columns in red)
     or the spectrogram (tiles from analysis.wasm, coloured by the chosen map), or the empirical modes (one lane per
     mode, each scaled to its own peak, named with its mean frequency and share of the energy), or one component
     demodulated ('inst': the signal inside its envelope, then its instantaneous frequency on an axis). Over all: the selection, the cursor
     and the playhead. Drag selects (its edges can be dragged), Shift+click extends, a click sets the cursor; the
     wheel scrolls, Ctrl / ⌘ + wheel (or a pinch) zooms around the pointer. The help line reads the pointer.
     Beyond the sound's ends, the parts of the file the crop leaves out, greyed (the file as opened, on the waveform);
     with `crop`, the crop's ends as two flags in the ruler (Start and End), each dragged to move that end of the crop (set on release: one undo step).
     Props: mode ('wave', or 'spectro' / 'modes' / 'inst' with opts: a representation's settings), height (CSS), ruler,
     onstatus (what a tile cost), hint (the help line; else the reading floats over the corner), crop (the flags). -->
<script>
  import { session as s } from './session.svelte.js';
  import { fmtTime, tickStep, fmtTick, noteName, fmtFreq } from './timefmt.js';
  import { lut, shownMap, ANCHOR_LIST } from './colormap.js';
  import { dbRef, dbRefLong, ampLabel } from './units.js';
  import { bounds, zoomBand, freqAt, tAt, fmtFreqTick, freqTicks } from './freqscale.js';
  import { markLine, markSpan, markTag, tagSize, GUTTER } from './draw.js';
  import { isRoll, rollKeys, rollRange, isBlackKey } from './methods.js';
  import { hitMarker, startDrag, dragTo } from './markertools.js';
  import ContextMenu from './ContextMenu.svelte';

  let { mode = 'wave', opts = null, height = null, ruler = true, onstatus = null, hint = true, crop = false } = $props();
  const RULER = $derived(ruler ? 22 : 0);
  let canvas, w = $state(0), h = $state(0);
  // a margin on the right of every time view, so they stay aligned: the amplitude scale of the waveform, the colour bar
  // of a time-frequency view. pw: the plot's width (CSS px), what the times map to.
  const pw = $derived(Math.max(1, w - GUTTER));
  let data = $state(null); // { kind: 'peaks' | 'samples' | 'tile', ... }
  let hover = $state(null); // { frame, y }
  let req = 0;
  let computing = $state(false); // a view's computation under way (said over it once it lasts: Computing…)
  const dpr = typeof devicePixelRatio === 'number' ? devicePixelRatio : 1;

  const f = $derived(s.file);
  const css = () => getComputedStyle(document.documentElement);
  // a piano roll (the notes on a row per key, no spectrogram): the keys it shows, from the notes last found, and
  // the view's frequency axis — those keys on a log axis, where a semitone is a row; else the settings'
  const roll = $derived(mode === 'spectro' && isRoll(opts));
  let keys = $state.raw({ range: [48, 72], cents: 0 });
  const ax = $derived(roll ? { ...opts, scale: 1, range: rollRange(keys.range, keys.cents) } : opts);

  // fetch what the view needs (latest request wins)
  $effect(() => {
    const file = f, v = file?.view, md = mode, o = opts ? $state.snapshot(opts) : null, _ = s.version, width = w && pw, hgt = h, R = RULER, band = file?.band ?? null;
    if (!file || !width || !hgt) { data = null; computing = false; return; }
    // only the part of the view that is sound (beside it: the parts the crop leaves out)
    const start = Math.max(0, v.start), span = Math.min(file.length, v.start + v.span) - start, frac = span / v.span;
    if (!(span >= 1)) { data = null; computing = false; return; }
    const id = ++req, pid = file.pid, nch = file.channels;
    const devW = Math.max(1, Math.round(width * dpr * frac));
    const t = setTimeout(async () => {
      if (md !== 'wave') computing = true;
      try {
        if (md === 'spectro') {
          const cols = Math.max(1, Math.round(width * frac)), rows = Math.max(1, Math.round(hgt - R));
          const b = bounds(o, file.rate, band);
          const r = await s.engine.call('tile', [pid, Math.floor(start), Math.ceil(start + span), cols, rows, { ...o, fmin: b.fmin, fmax: b.fmax, ver: _, roll: isRoll(o) }, lut(shownMap(o.cmap)), o.budget ?? 350]);
          if (id !== req) return;
          const pt = r.pitch;
          const st = { ...r, px: undefined, lv: undefined, pitch: undefined, wanted: cols, span, rate: file.rate, ...(pt ? { pitchMs: pt.ms, notes: pt.notes?.length, pitchHeavy: pt.tooHeavy, pitchEst: pt.estMs, tuning: pt.tuning } : {}) };
          onstatus?.(st);
          if (r.roll && pt?.notes) { // the keys shown follow what was found (kept while nothing is: a view declined)
            const k = { range: rollKeys(pt), cents: pt.tuning ?? 0 };
            if (k.range[0] !== keys.range[0] || k.range[1] !== keys.range[1] || k.cents !== keys.cents) keys = k;
          }
          data = r.tooHeavy ? { kind: 'heavy', fullMs: r.fullMs, start, span, nch }
            : r.roll ? { kind: 'roll', start, span, nch, pitch: pt?.notes ? pt : null }
              : { kind: 'tile', px: r.px, lv: r.lv, cols: r.cols, rows, start, span, nch, pitch: pt?.notes ? pt : null, floorDb: o.floorDb, topDb: o.topDb };
        } else if (md === 'modes') {
          const r = await s.engine.call('modes', [pid, Math.floor(start), Math.ceil(start + span), devW, { ...o, ver: _ }, o.budget ?? 2500]);
          if (id !== req) return;
          onstatus?.({ ms: r.ms, fullMs: r.fullMs, tooHeavy: r.tooHeavy });
          data = r.tooHeavy ? { kind: 'heavy', fullMs: r.fullMs, start, span, nch } : { kind: 'modes', pk: r.pk, bins: devW, lanes: r.lanes, start, span, nch: r.lanes.length };
        } else if (md === 'inst') {
          const r = await s.engine.call('inst', [pid, Math.floor(start), Math.ceil(start + span), devW, { ...o, ver: _ }]);
          if (id !== req) return;
          onstatus?.({ ms: r.ms, fullMs: r.fullMs, tooHeavy: r.tooHeavy });
          data = r.tooHeavy ? { kind: 'heavy', fullMs: r.fullMs, start, span, nch } : { kind: 'inst', v: r.v, bins: devW, ...instStats(r.v, devW), start, span, nch: 1 };
        } else if (span / devW >= 4) {
          const pk = await s.engine.call('peaks', [pid, Math.floor(start), Math.ceil(start + span), devW]);
          if (id === req) data = { kind: 'peaks', pk, bins: devW, start, span, nch };
        } else {
          const a = Math.max(0, Math.floor(start) - 1), n = Math.min(file.length - a, Math.ceil(span) + 3);
          const x = await s.engine.call('samples', [pid, a, n]);
          if (id === req) data = { kind: 'samples', x, a, n, start, span, nch };
        }
      } catch (e) { if (id === req) s.say(e.message, 'error'); }
      if (id === req) computing = false;
    }, md === 'wave' ? 0 : 30);
    return () => clearTimeout(t);
  });


  // the parts of the file the crop leaves out, where the view shows them (the waveform only): the file as opened
  let margins = $state(null); // [{ a, b (the sound's frames, outside [0, length]), pk, bins }]
  $effect(() => {
    const file = f, v = file?.view, width = w && pw, _ = s.version;
    if (mode !== 'wave' || !file || !width || !v) { margins = null; return; }
    const { k } = s.extent(file), c0 = file.crop?.[0] ?? 0, end = v.start + v.span, parts = [];
    if (v.start < 0) parts.push([v.start, Math.min(0, end)]);
    if (end > file.length) parts.push([Math.max(file.length, v.start), end]);
    if (!parts.length) { margins = null; return; }
    let live = true;
    Promise.all(parts.map(([a, b]) => {
      const bins = Math.max(1, Math.round(((b - a) / v.span) * width * dpr));
      return s.engine.call('basePeaks', [file.pid, Math.max(0, Math.floor(c0 + a * k)), Math.ceil(c0 + b * k), bins]).then((pk) => ({ a, b, pk, bins }));
    })).then((m) => { if (live) margins = m; }).catch(() => {});
    return () => { live = false; };
  });

  // the crop's flags: where the sound kept starts and ends (the sound's frames). Each is dragged by its tab in the
  // ruler: the flag follows the pointer over the file (the part that would go veiled), and the crop is set when it is
  // let go (session.setCrop: the effects done again once, one undo step); the view stays where it is on the file
  const canCrop = $derived(crop && f && f.gen == null);
  let cdrag = $state(null); // { which, fr } while a flag is dragged: where it is, in the sound's frames
  const flagFr = (which) => (cdrag?.which === which ? cdrag.fr : which ? f.length : 0);
  const flagTime = (fr) => { const e = s.extent(f); return fmtTime(Math.round((f.crop?.[0] ?? 0) + fr * e.k), f.rate, s.unit); }; // on the file
  function flagAt(e, which) {
    const { lo, hi } = s.extent(f), least = Math.min(f.length / 2, Math.max(16, f.rate * 0.01)); // 10 ms kept at least
    return which ? Math.max(least, Math.min(hi, rawAt(e))) : Math.max(lo, Math.min(f.length - least, rawAt(e)));
  }
  function flagDown(e, which) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    cdrag = { which, fr: which ? f.length : 0, x0: e.clientX, moved: false };
  }
  function flagMove(e) {
    if (!cdrag) return;
    if (!cdrag.moved && Math.abs(e.clientX - cdrag.x0) < 3) return;
    cdrag.moved = true;
    cdrag.fr = flagAt(e, cdrag.which);
  }
  function flagUp() {
    const d = cdrag;
    cdrag = null;
    if (!d?.moved) return;
    const full = f.full ?? f.length, [a, b] = f.crop ?? [0, full], at = Math.max(0, Math.min(full, Math.round(a + d.fr * s.extent(f).k)));
    if (at !== (d.which ? b : a)) s.setCrop(d.which ? a : at, d.which ? at : b, true);
  }

  // ---- drawing ----
  $effect(() => {
    const d = data, file = f, sel = file?.sel, cursor = file?.cursor, ph = s.playhead, playing = s.playing, ver = s.version;
    const _t = opts?.scale, _m = mode, _r = RULER, _l = lassoPts.length, _sh = s.shape, _ops = f?.ops, _y = [f?.amp, f?.band],
      _mk = f?.markers?.map((m) => `${m.kind}${m.at}${m.to}${m.name}${m.color}`).join() + s.markerFocus, _cb = [opts?.cmap, opts?.floorDb, opts?.topDb, w],
      _cr = [margins, f?.crop, f?.grid];
    void _cr; void ver; void _t; void _m; void _l; void _sh; void _ops; void _y; void _mk; void _cb;
    draw(d, file, sel, cursor, ph, playing);
  });

  // A piano roll: a row per key of the grid (the black keys' rows shaded, a line under each C), the notes as bars in
  // the accent colour — each as opaque as it is loud where several sound at once (from 30 dB under the loudest up),
  // named in the bar when it is tall and long enough — and one voice's F0 path over them. b: the axis' range (Hz).
  function drawRoll(g, p, top, area, W, xOf, o, b, col) {
    const a4 = 440 * 2 ** ((p?.tuning ?? keys.cents) / 1200);
    const yOf = (hz) => top + area * (1 - tAt(hz, 1, b.fmin, b.fmax)), yKey = (m) => yOf(a4 * 2 ** ((m - 69) / 12));
    const mOf = (hz) => 69 + 12 * Math.log2(hz / a4), row = yKey(0) - yKey(1);
    for (let m = Math.floor(mOf(b.fmin)); m <= Math.ceil(mOf(b.fmax)); m++) {
      const y0 = yKey(m + 0.5), y1 = yKey(m - 0.5);
      if (isBlackKey(m) && row >= 2 * dpr) { g.fillStyle = col.faint; g.globalAlpha = 0.35; g.fillRect(0, y0, W, y1 - y0); g.globalAlpha = 1; }
      if (((m % 12) + 12) % 12 === 0) { g.fillStyle = col.line; g.fillRect(0, Math.round(y1), W, 1); }
    }
    if (!p) return;
    const at = (i) => xOf(p.a0 + i * p.hop);
    if (o.notes !== false || !p.f0) {
      const loud = p.f0 ? 0 : p.notes.reduce((m, n) => Math.max(m, n.level), -Infinity);
      const inset = row >= 9 * dpr ? dpr : 0, hgt = Math.max(3 * dpr, row - 2 * inset);
      g.font = `600 ${(hgt >= 11 * dpr ? Math.min(10.5, hgt / dpr - 3) : 9.5) * dpr}px ${col.font}`;
      g.textBaseline = 'middle';
      for (const n of p.notes) {
        const x0 = at(n.start - 0.5), x1 = Math.max(at(n.end - 0.5), x0 + 2 * dpr);
        if (x1 < 0 || x0 > W) continue;
        const y = yKey(n.midi) - hgt / 2, k = p.f0 ? 0.8 : 0.3 + 0.7 * Math.max(0, Math.min(1, 1 + (n.level - loud) / 30));
        g.fillStyle = col.accent;
        g.globalAlpha = k;
        g.beginPath(); g.roundRect(x0, y, x1 - x0, hgt, Math.min(3 * dpr, hgt / 2)); g.fill();
        g.globalAlpha = 1;
        const name = noteName(440 * 2 ** ((n.midi - 69) / 12)).split(' ')[0];
        if (x1 - x0 <= g.measureText(name).width + 8 * dpr) continue;
        if (hgt >= 11 * dpr) { // in the bar
          g.fillStyle = k > 0.55 ? col.onAccent : col.text; // a soft note's bar is nearer the background's colour
          g.fillText(name, Math.max(x0, 0) + 4 * dpr, y + hgt / 2 + 0.5 * dpr);
        } else { // the rows too thin for it: over the bar's start
          g.fillStyle = k > 0.55 ? col.text : col.muted;
          g.fillText(name, Math.max(x0, 0) + dpr, y - 5.5 * dpr);
        }
      }
    }
    if (p.f0) {
      g.save();
      g.beginPath(); g.rect(0, top, W, area); g.clip();
      for (const [w, c] of [[3.5, col.bg], [1.6, col.text]]) {
        g.strokeStyle = c;
        g.lineWidth = w * dpr;
        g.lineJoin = 'round';
        g.beginPath();
        let on = false;
        for (let i = 0; i < p.f0.length; i++) {
          const hz = p.f0[i];
          if (!(hz > 0)) { on = false; continue; }
          on ? g.lineTo(at(i), yOf(hz)) : g.moveTo(at(i), yOf(hz));
          on = true;
        }
        g.stroke();
      }
      g.restore();
    }
  }
  // the roll's keyboard, in the margin: the keys as a piano's seen from the side (the black ones shorter, the white
  // ones meeting between them), each C named
  function drawKeyboard(g, x, top, area, b, col) {
    const a4 = 440 * 2 ** (keys.cents / 1200), mOf = (hz) => 69 + 12 * Math.log2(hz / a4);
    const yKey = (m) => top + area * (1 - tAt(a4 * 2 ** ((m - 69) / 12), 1, b.fmin, b.fmax));
    const kw = 15 * dpr, dark = luminance(col.bg) < 0.5, white = dark ? col.text : col.bg, black = dark ? col.bg : col.text;
    g.save();
    g.beginPath(); g.rect(x, top, GUTTER * dpr, area); g.clip();
    g.fillStyle = white;
    g.fillRect(x, top, kw, area);
    for (let m = Math.floor(mOf(b.fmin)); m <= Math.ceil(mOf(b.fmax)); m++) {
      const y0 = yKey(m + 0.5), y1 = yKey(m - 0.5), pc = ((m % 12) + 12) % 12;
      if (isBlackKey(m)) {
        g.fillStyle = black;
        g.fillRect(x, y0, kw * 0.6, y1 - y0);
        g.fillStyle = col.muted;
        g.fillRect(x + kw * 0.6, Math.round((y0 + y1) / 2), kw * 0.4, 1); // two white keys meet behind it
      } else if (pc === 0 || pc === 5) { // B | C and E | F: two white keys side by side
        g.fillStyle = col.muted;
        g.fillRect(x, Math.round(y1), kw, 1);
      }
      if (pc === 0 && y1 - yKey(m + 11.5) >= 11 * dpr) {
        g.fillStyle = col.muted;
        g.fillText(`C${Math.floor(m / 12) - 1}`, x + kw + 4 * dpr, Math.min(top + area - 6 * dpr, Math.max(top + 6 * dpr, (y0 + y1) / 2)));
      }
    }
    g.fillStyle = col.line;
    g.fillRect(x + kw, top, 1, area);
    g.restore();
  }
  // how light a CSS colour is (0 … 1), read by drawing it
  function luminance(colour) {
    const c = new OffscreenCanvas(1, 1).getContext('2d');
    c.fillStyle = colour; c.fillRect(0, 0, 1, 1);
    const [r, gr, bl] = c.getImageData(0, 0, 1, 1).data;
    return (0.2126 * r + 0.7152 * gr + 0.0722 * bl) / 255;
  }

  // the F0 path over the spectrogram (an outlined line, broken where unvoiced) and, if shown, the notes as bars one
  // semitone high at their equal-tempered pitch, named when there is room; with no path (several notes at once)
  // the notes alone
  function drawPitch(g, p, top, area, W, xOf, o, b) {
    const yOf = (hz) => top + area * (1 - tAt(hz, o.scale, b.fmin, b.fmax));
    const at = (i) => xOf(p.a0 + i * p.hop);
    const font = getComputedStyle(document.documentElement).getPropertyValue('--mono');
    if (o.notes !== false || !p.f0) {
      g.font = `600 ${10.5 * dpr}px ${font}`;
      g.textBaseline = 'middle';
      // several notes at once: each as opaque as it is loud (from 30 dB under the loudest up)
      const loud = p.f0 ? 0 : p.notes.reduce((m, n) => Math.max(m, n.level), -Infinity);
      // the keys are those of the grid the notes were read on: its A4 is 440 Hz moved by the tuning
      const a4 = 440 * 2 ** ((p.tuning ?? 0) / 1200);
      for (const n of p.notes) {
        const hz = a4 * 2 ** ((n.midi - 69) / 12);
        const x0 = at(n.start - 0.5), x1 = at(n.end - 0.5);
        if (x1 < 0 || x0 > W) continue;
        const ya = yOf(hz * 2 ** (0.5 / 12)), yb = yOf(hz * 2 ** (-0.5 / 12));
        const hgt = Math.max(5 * dpr, yb - ya), y = (ya + yb) / 2 - hgt / 2;
        const k = p.f0 ? 1 : 0.35 + 0.65 * Math.max(0, Math.min(1, 1 + (n.level - loud) / 30));
        g.fillStyle = `rgba(255,255,255,${0.26 * k})`;
        g.strokeStyle = `rgba(255,255,255,${0.9 * k})`;
        g.lineWidth = 1 * dpr;
        g.beginPath(); g.roundRect(x0, y, x1 - x0, hgt, 3 * dpr); g.fill(); g.stroke();
        const name = noteName(440 * 2 ** ((n.midi - 69) / 12)).split(' ')[0];
        if (x1 - x0 > g.measureText(name).width + 8 * dpr) {
          g.fillStyle = '#fff';
          g.fillText(name, x0 + 4 * dpr, y - 8 * dpr);
        }
      }
    }
    for (const [w, c] of [[3.5, 'rgba(0,0,0,.55)'], [1.6, '#ffffff']]) {
      g.strokeStyle = c;
      g.lineWidth = w * dpr;
      g.lineJoin = 'round';
      g.beginPath();
      let on = false;
      for (let i = 0; i < (p.f0?.length ?? 0); i++) {
        const hz = p.f0[i];
        if (!(hz > 0)) { on = false; continue; }
        const x = at(i), y = yOf(hz);
        on ? g.lineTo(x, y) : g.moveTo(x, y);
        on = true;
      }
      g.stroke();
    }
  }

  // the spectral edits of the stack (dashed outlines, their gain written), the shape waiting for its action
  // (filled), the lasso being drawn
  function drawShapes(g, top, area, xOf, o, b, rate) {
    const yOf = (hz) => top + area * (1 - tAt(hz, o.scale, b.fmin, b.fmax));
    const path = (pts) => { g.beginPath(); pts.forEach(([t, hz], i) => (i ? g.lineTo : g.moveTo).call(g, xOf(t * rate), yOf(Math.max(hz, b.fmin * 0.5)))); g.closePath(); };
    const font = getComputedStyle(document.documentElement).getPropertyValue('--mono');
    g.save();
    g.lineWidth = 1.5 * dpr;
    for (const sh of s.spectralShapes()) {
      path(sh.pts);
      g.setLineDash([5 * dpr, 4 * dpr]);
      g.strokeStyle = 'rgba(255,255,255,.9)';
      g.stroke();
      g.setLineDash([]);
      const x = Math.min(...sh.pts.map((p) => xOf(p[0] * rate))), y = Math.min(...sh.pts.map((p) => yOf(p[1])));
      g.font = `600 ${10 * dpr}px ${font}`;
      g.fillStyle = '#fff';
      g.textBaseline = 'bottom';
      g.fillText(`${sh.mode ? 'isolated' : ''} ${Math.round(sh.gain)} dB`.trim(), x + 2 * dpr, Math.max(top + 12 * dpr, y - 3 * dpr));
    }
    if (s.shape) {
      path(s.shape.pts);
      g.fillStyle = 'rgba(255,255,255,.18)';
      g.fill();
      g.strokeStyle = '#fff';
      g.setLineDash([6 * dpr, 4 * dpr]);
      g.stroke();
    }
    if (lassoPts.length > 1) {
      g.setLineDash([]);
      g.strokeStyle = '#fff';
      g.beginPath();
      lassoPts.forEach(([x, y], i) => (i ? g.lineTo : g.moveTo).call(g, x * dpr, y * dpr));
      g.stroke();
    }
    g.restore();
  }

  // Ramer-Douglas-Peucker on [x, y] points, its tolerance raised until at most `max` remain (a closed shape)
  function simplify(pts, max) {
    const rdp = (p, eps) => {
      if (p.length < 3) return p;
      const [a, b] = [p[0], p[p.length - 1]];
      const dx = b[0] - a[0], dy = b[1] - a[1], L = Math.hypot(dx, dy) || 1;
      let best = 0, at = 0;
      for (let i = 1; i < p.length - 1; i++) {
        const d = Math.abs(dy * (p[i][0] - a[0]) - dx * (p[i][1] - a[1])) / L;
        if (d > best) { best = d; at = i; }
      }
      return best > eps ? [...rdp(p.slice(0, at + 1), eps).slice(0, -1), ...rdp(p.slice(at), eps)] : [a, b];
    };
    let eps = 1, out = pts;
    while (out.length > max && eps < 1e4) { out = rdp(pts, eps).slice(0, -1); eps *= 1.4; }
    return out.length >= 3 ? out : pts.slice(0, max);
  }

  function draw(d, file, sel, cursor, ph, playing) {
    if (!canvas || !w || !h) return;
    const Wc = Math.round(w * dpr), W = Math.round(pw * dpr), H = Math.round(h * dpr); // the canvas; the plot, left of the margin
    if (canvas.width !== Wc || canvas.height !== H) { canvas.width = Wc; canvas.height = H; }
    canvas.dataset.plot = W; // where the plot ends, for an image saved (figure.js)
    const g = canvas.getContext('2d');
    const c = css(), col = (n) => c.getPropertyValue(n).trim();
    const [bg, line, muted, text, accent, hot, faint] = ['--surface', '--line', '--muted', '--text', '--accent', '--hot', '--faint'].map(col);
    g.fillStyle = bg;
    g.fillRect(0, 0, Wc, H);
    if (!file) return;
    g.save();
    g.beginPath(); g.rect(0, 0, W, H); g.clip(); // the plot: nothing of it spills into the margin
    const scale = []; // the waveform's amplitude marks, written in the margin: { y, txt }
    const v = file.view, R = RULER * dpr;
    const xOf = (fr) => ((fr - v.start) / v.span) * W;

    // ruler (when the view has one)
    const secPerPx = v.span / file.rate / pw, step = tickStep(secPerPx);
    if (R > 0) {
      g.fillStyle = muted;
      g.font = `${10.5 * dpr}px ${c.getPropertyValue('--mono')}`;
      g.textBaseline = 'middle';
      const t0 = Math.ceil(v.start / file.rate / step) * step;
      for (let t = t0; t * file.rate <= v.start + v.span; t += step) {
        const x = Math.round(xOf(t * file.rate)) + 0.5;
        g.fillRect(x, R - 6 * dpr, 1, 6 * dpr);
        if (canCrop && x >= xOf(flagFr(0)) - 2 * dpr && x <= xOf(flagFr(0)) + 15 * dpr) continue; // under the start flag's tab
        g.fillText(fmtTick(t, step), x + 4 * dpr, R / 2 - dpr);
      }
      g.fillStyle = line;
      g.fillRect(0, R - 1, W, 1);
    }

    const top = R, area = H - R;
    if (d?.kind === 'heavy') {
      g.fillStyle = muted;
      g.textAlign = 'center';
      g.font = `${12.5 * dpr}px ${c.getPropertyValue('--mono')}`;
      const sec = d.fullMs / 1000;
      g.fillText(`Too heavy at this zoom: about ${sec >= 10 ? sec.toFixed(0) : sec.toFixed(1)} s on this machine.`, W / 2, top + area / 2 - 10 * dpr);
      const emd = mode === 'modes' || opts?.method === 8;
      g.fillText(mode === 'inst' ? 'Zoom in: the demodulation takes the whole stretch at once.' : emd ? 'Zoom in, take EMD or fewer trials, or raise the budget.' : 'Zoom in, shorten the window or the smoothing, or raise the budget.', W / 2, top + area / 2 + 10 * dpr);
      g.textAlign = 'start';
    } else if (d?.kind === 'tile') {
      const img = new ImageData(new Uint8ClampedArray(d.px.buffer), d.cols, d.rows);
      const off = new OffscreenCanvas(d.cols, d.rows);
      off.getContext('2d').putImageData(img, 0, 0);
      // the tile was made for (d.start, d.span): place it where that range is now (smooth while the next one comes)
      const x0 = xOf(d.start), x1 = xOf(d.start + d.span);
      g.imageSmoothingEnabled = true;
      g.drawImage(off, x0, top, x1 - x0, area);
      // frequency labels
      const o = ax, b = bounds(o, file.rate, file.band);
      g.fillStyle = 'rgba(255,255,255,.75)';
      for (const fq of freqTicks(o.scale, b.fmin, b.fmax)) {
        if (fq < b.fmin || fq > b.fmax || (!file.band && fq < 50)) continue;
        const y = top + area * (1 - tAt(fq, o.scale, b.fmin, b.fmax));
        if (y < top + 8 * dpr || y > H - 4 * dpr) continue;
        g.fillRect(0, y, 5 * dpr, 1);
        g.fillText(fmtFreqTick(fq), 7 * dpr, y);
      }
      g.fillText('Hz', 7 * dpr, top + 12 * dpr); // the unit of the axis, on top of it
      if (d.pitch) drawPitch(g, d.pitch, top, area, W, xOf, o, b);
      drawShapes(g, top, area, xOf, o, b, file.rate);
    } else if (d?.kind === 'roll') {
      const b = bounds(ax, file.rate, file.band);
      drawRoll(g, d.pitch, top, area, W, xOf, ax, b, { accent, onAccent: col('--on-accent') || bg, muted, line, faint, text, bg, font: c.getPropertyValue('--mono') });
      drawShapes(g, top, area, xOf, ax, b, file.rate);
    } else if (d?.kind === 'modes') {
      drawModes(g, d, top, area, W, xOf, { accent, muted, line, faint, text, bg, font: c.getPropertyValue('--mono') });
    } else if (d?.kind === 'inst') {
      drawInst(g, d, top, area, W, xOf, { accent, muted, line, faint, text, bg, font: c.getPropertyValue('--mono') }, scale, file);
    } else if (d) {
      const lane = area / d.nch;
      for (let ch = 0; ch < d.nch; ch++) {
        // the amplitude zoom (Alt + wheel): the lane shows ±1 / gain, what goes past it clipped at its edges
        const gain = file.amp ?? 1, mid = top + lane * (ch + 0.5), amp = lane * 0.46 * gain, ylim = 1.08 / gain;
        g.fillStyle = faint;
        g.fillRect(0, Math.round(mid), W, 1);
        if (ch) { g.fillStyle = line; g.fillRect(0, Math.round(top + lane * ch), W, 1); }
        if (d.kind === 'peaks') {
          const shift = xOf(d.start), scale = (xOf(d.start + d.span) - shift) / d.bins;
          // each column joined to the one before it (its range widened to meet it), so no gap shows between them
          let pl = 0, ph = 0;
          for (let i = 0; i < d.bins; i++) {
            const lo0 = d.pk[(ch * d.bins + i) * 2], hi0 = d.pk[(ch * d.bins + i) * 2 + 1];
            const lo = i ? Math.min(lo0, ph) : lo0, hi = i ? Math.max(hi0, pl) : hi0;
            pl = lo0; ph = hi0;
            const y1 = mid - Math.min(ylim, hi) * amp, y2 = mid - Math.max(-ylim, lo) * amp;
            g.fillStyle = !file.unit && (hi0 >= 1 || lo0 <= -1) ? hot : accent; // clipping: of a sound only (data are scaled to their peak)
            g.fillRect(Math.floor(shift + i * scale), y1, Math.max(1, Math.ceil(scale)), Math.max(1, y2 - y1));
          }
        } else {
          g.strokeStyle = accent;
          g.lineWidth = 1.2 * dpr;
          g.beginPath();
          for (let i = 0; i < d.n; i++) {
            const x = xOf(d.a + i), y = mid - Math.max(-ylim, Math.min(ylim, d.x[ch * d.n + i])) * amp;
            i ? g.lineTo(x, y) : g.moveTo(x, y);
          }
          g.stroke();
          if (d.span / pw < 0.25) { // far enough to see each sample
            g.fillStyle = accent;
            for (let i = 0; i < d.n; i++) g.fillRect(xOf(d.a + i) - 1.5 * dpr, mid - Math.max(-ylim, Math.min(ylim, d.x[ch * d.n + i])) * amp - 1.5 * dpr, 3 * dpr, 3 * dpr);
          }
        }
        // the amplitude axis of the lane, in the file's unit (1 = full scale for a sound): a round value near its edge,
        // and 0; the channel's name when there are several
        if (mode === 'wave' && lane > 40 * dpr) {
          const edge = 1.05 / gain, p10 = 10 ** Math.floor(Math.log10(edge)), v = [5, 2, 1].map((k) => k * p10).find((x) => x <= edge) ?? p10;
          g.font = `${9.5 * dpr}px ${c.getPropertyValue('--mono')}`;
          for (const [val, yy] of [[v, mid - v * amp], [0, mid], [-v, mid + v * amp]]) {
            if (val) { g.fillStyle = faint; for (let x = 0; x < W; x += 6 * dpr) g.fillRect(x, Math.round(yy), 3 * dpr, 1); } // ±v, dashed
            scale.push({ y: Math.round(yy), txt: val === 0 ? '0' : `${val > 0 ? '+' : '−'}${ampLabel(Math.abs(val), file)}` });
          }
          g.fillStyle = muted;
          if (d.nch > 1) g.fillText(d.nch === 2 ? (ch ? 'R' : 'L') : `${ch + 1}`, W - 14 * dpr, top + lane * ch + 12 * dpr);
        }
      }
    }

    // beyond the sound's ends: the parts of the file the crop leaves out, greyed (their waveform, on the waveform)
    const xs0 = xOf(0), xs1 = xOf(file.length);
    if (xs0 > 0 || xs1 < W) {
      g.fillStyle = faint;
      if (xs0 > 0) g.fillRect(0, top, xs0, area);
      if (xs1 < W) g.fillRect(xs1, top, W - xs1, area);
      if (mode === 'wave' && margins) {
        const nch = file.channels, lane = area / nch, gain = file.amp ?? 1, ylim = 1.08 / gain;
        g.fillStyle = muted;
        g.globalAlpha = 0.45;
        for (const m of margins) {
          const shift = xOf(m.a), sc = (xOf(m.b) - shift) / m.bins;
          for (let ch = 0; ch < nch; ch++) {
            const mid = top + lane * (ch + 0.5), amp = lane * 0.46 * gain;
            for (let i = 0; i < m.bins; i++) {
              const lo = m.pk[(ch * m.bins + i) * 2], hi = m.pk[(ch * m.bins + i) * 2 + 1];
              const y1 = mid - Math.min(ylim, hi) * amp, y2 = mid - Math.max(-ylim, lo) * amp;
              g.fillRect(Math.floor(shift + i * sc), y1, Math.max(1, Math.ceil(sc)), Math.max(1, y2 - y1));
            }
          }
        }
        g.globalAlpha = 1;
      }
    }
    // the denoiser's noise sample: hatched bands, named, on the waveform
    if (mode === 'wave') {
      const warn = col('--warn') || '#e0a030';
      for (const op of file.ops ?? []) {
        for (const [ra, rb] of s.noiseRegions(op)) {
          if (s.rangeOf(ra, rb, file)) continue; // an interval marker draws it, named
          const x0 = xOf(ra * file.rate), x1 = xOf(rb * file.rate);
          if (x1 < 0 || x0 > W) continue;
          g.save();
          g.beginPath(); g.rect(x0, top, x1 - x0, area); g.clip();
          g.globalAlpha = 0.16; g.fillStyle = warn; g.fillRect(x0, top, x1 - x0, area);
          g.globalAlpha = 0.45; g.strokeStyle = warn; g.lineWidth = dpr;
          for (let x = x0 - area; x < x1; x += 7 * dpr) { g.beginPath(); g.moveTo(x, top + area); g.lineTo(x + area, top); g.stroke(); }
          g.restore();
          g.fillStyle = warn;
          g.font = `600 ${10 * dpr}px ${c.getPropertyValue('--mono')}`;
          g.textBaseline = 'top';
          if (x1 - x0 > 34 * dpr) g.fillText('noise', x0 + 4 * dpr, top + 4 * dpr);
        }
      }
    }

    // the beats (session.detectBeats): faint lines, while they are far enough apart to be told; those the grid was
    // continued with, before the first found and after the last, fainter still
    const grid = file.grid;
    if (mode !== 'modes' && grid?.beats?.length > 1 && xOf((60 / grid.bpm) * file.rate) - xOf(0) >= 5 * dpr) {
      g.fillStyle = col('--text');
      const lead = grid.lead ?? 0, last = grid.beats.length - (grid.tail ?? 0);
      for (const [i, t] of grid.beats.entries()) {
        const x = Math.round(xOf(t * file.rate));
        g.globalAlpha = i < lead || i >= last ? 0.16 : 0.3;
        if (x >= 0 && x <= W) g.fillRect(x, top, dpr, area);
      }
      g.globalAlpha = 1;
    }

    // the markers: a time across the view (its name in a flag at the top), an interval as a tinted band (named at the
    // bottom), a band of frequencies across a time-frequency view
    if (mode !== 'modes' && file.markers?.length) {
      g.font = `600 ${10 * dpr}px ${c.getPropertyValue('--mono')}`;
      const b = mode === 'spectro' && opts ? bounds(ax, file.rate, file.band) : null;
      const tagW = (m) => g.measureText(m.name).width + 8 * dpr;
      for (const m of file.markers) {
        if (m.kind === 'time') {
          const x = xOf(m.at * file.rate);
          if (x < -40 * dpr || x > W) continue;
          markLine(g, m.color, true, x, top, area, dpr);
          markTag(g, m.name, m.color, Math.round(x), top, dpr, m.id === s.markerFocus);
        } else if (m.kind === 'range') {
          const x0 = xOf(m.at * file.rate), x1 = xOf(m.to * file.rate);
          if (x1 < 0 || x0 > W) continue;
          markSpan(g, m.color, true, x0, x1, top, area, dpr);
          markTag(g, m.name, m.color, Math.max(x0, 0), top + area - 14 * dpr, dpr, m.id === s.markerFocus); // named at the bottom: the top is the times'
        } else if (b && m.kind === 'band' && m.to >= b.fmin && m.at <= b.fmax) {
          // a band of frequencies across a time-frequency view; named at the right
          const y = (fq) => top + area * (1 - tAt(Math.min(b.fmax, Math.max(b.fmin, fq)), ax.scale, b.fmin, b.fmax));
          const y0 = y(m.to);
          markSpan(g, m.color, false, y0, y(m.at), 0, W, dpr, 0.18);
          markTag(g, m.name, m.color, W - tagW(m) - 6 * dpr, y0, dpr, m.id === s.markerFocus);
        }
      }
    }

    // selection, cursor, playhead
    if (sel) {
      const x0 = xOf(sel.a), x1 = xOf(sel.b);
      g.fillStyle = c.getPropertyValue('--accent-soft').trim() || 'rgba(80,80,255,.16)';
      g.fillRect(x0, top, x1 - x0, area);
      g.fillStyle = accent;
      g.fillRect(Math.round(x0), top, dpr, area);
      g.fillRect(Math.round(x1), top, dpr, area);
      g.fillRect(x0, 0, x1 - x0, 3 * dpr);
    } else if (cursor != null) {
      g.fillStyle = text;
      g.fillRect(Math.round(xOf(cursor)), top, dpr, area);
    }
    if (playing) {
      g.fillStyle = text;
      g.fillRect(Math.round(xOf(ph)), 0, 1.5 * dpr, H);
    }
    g.restore();

    // the margin: its edge; the amplitude marks of the waveform, or the colour bar of a time-frequency view
    g.fillStyle = line;
    g.fillRect(W, top, 1, area);
    g.font = `${9.5 * dpr}px ${c.getPropertyValue('--mono')}`;
    g.textBaseline = 'middle';
    g.fillStyle = muted;
    for (const m of scale) {
      if (!m.unit) g.fillRect(W, m.y, 4 * dpr, 1);
      g.fillText(m.txt, W + 7 * dpr, Math.min(top + area - 6 * dpr, Math.max(top + 6 * dpr, m.y)));
    }
    if (roll) drawKeyboard(g, W + 1, top, area, bounds(ax, file.rate, file.band), { muted, line, text, bg });
    else if (mode === 'spectro' && opts && area > 80 * dpr) drawColourBar(g, W + 7 * dpr, top, area, { muted, line, text });
    g.textBaseline = 'alphabetic';
  }

  // the colour bar in the margin: the colours from the floor (bottom) to the top of the levels, labelled, its unit above
  function drawColourBar(g, x, top, area, col) {
    const y0 = top + 20 * dpr, y1 = top + area - 8 * dpr, bw = 7 * dpr, lo = opts.floorDb, hi = opts.topDb;
    const grad = g.createLinearGradient(0, y1, 0, y0);
    const stops = ANCHOR_LIST(shownMap(opts.cmap));
    stops.forEach((c, i) => grad.addColorStop(i / (stops.length - 1), c));
    g.fillStyle = grad;
    g.fillRect(x, y0, bw, y1 - y0);
    g.fillStyle = col.muted;
    g.fillText(dbRef(f), x - 3 * dpr, top + 9 * dpr, (GUTTER - 6) * dpr);
    g.fillStyle = col.text;
    for (const v of cbarTicks(lo, hi)) {
      const y = y1 - ((v - lo) / (hi - lo)) * (y1 - y0);
      g.fillText(`${v}`.replace('-', '−'), x + bw + 4 * dpr, y);
    }
  }

  // one lane per mode, its name, mean frequency and share of the energy in its corner
  const share = (d, r) => {
    const all = d.lanes.reduce((t, l) => t + l.rms * l.rms, 0);
    return all > 0 ? (d.lanes[r].rms ** 2 / all) * 100 : 0;
  };
  const laneName = (d, r) => (r === d.lanes.length - 1 ? 'Trend' : `IMF ${r + 1}`);
  const laneText = (d, r) => {
    const l = d.lanes[r], pct = share(d, r);
    return [laneName(d, r), l.hz > 0 ? `≈ ${fmtFreq(l.hz)}` : '', `${pct < 1 ? pct.toFixed(1) : Math.round(pct)} %`].filter(Boolean).join(' · ');
  };
  function drawModes(g, d, top, area, W, xOf, col) {
    const n = d.lanes.length, lane = area / Math.max(1, n);
    const shift = xOf(d.start), scale = (xOf(d.start + d.span) - shift) / d.bins;
    g.font = `${10.5 * dpr}px ${col.font}`;
    g.textBaseline = 'middle';
    for (let r = 0; r < n; r++) {
      const y0 = top + lane * r, mid = y0 + lane / 2, amp = lane * 0.42;
      if (r) { g.fillStyle = col.line; g.fillRect(0, Math.round(y0), W, 1); }
      g.fillStyle = col.faint;
      g.fillRect(0, Math.round(mid), W, 1);
      g.fillStyle = r === n - 1 ? col.muted : col.accent;
      g.globalAlpha = share(d, r) < 0.5 ? 0.45 : 1; // the modes that hold almost nothing, dimmed
      for (let i = 0; i < d.bins; i++) {
        const lo = d.pk[(r * d.bins + i) * 2], hi = d.pk[(r * d.bins + i) * 2 + 1];
        const y1 = mid - hi * amp, y2 = mid - lo * amp;
        g.fillRect(shift + i * scale, y1, Math.max(1, scale), Math.max(1, y2 - y1));
      }
      g.globalAlpha = 1;
      if (lane >= 14 * dpr) {
        const label = laneText(d, r), tw = g.measureText(label).width, pad = 5 * dpr, h = 15 * dpr, ly = y0 + 3 * dpr;
        g.globalAlpha = 0.85;
        g.fillStyle = col.bg;
        g.fillRect(4 * dpr, ly, tw + 2 * pad, h);
        g.globalAlpha = 1;
        g.fillStyle = col.text;
        g.fillText(label, 4 * dpr + pad, ly + h / 2);
      }
    }
  }

  // ---- the instantaneous view: one component's amplitude and frequency ----
  // what the lanes are scaled to: the component's peak, and the frequencies it takes (1st to 99th percentile of the
  // columns that hold one, so a stray value does not flatten the curve)
  function instStats(v, bins) {
    let ref = 0;
    const fq = [];
    for (let j = 0; j < bins; j++) {
      ref = Math.max(ref, Math.abs(v[4 * j]), Math.abs(v[4 * j + 1]));
      if (Number.isFinite(v[4 * j + 3])) fq.push(v[4 * j + 3]);
    }
    fq.sort((a, b) => a - b);
    const q = (p) => fq[Math.min(fq.length - 1, Math.floor(p * fq.length))];
    return { ref, q: fq.length ? [q(0.01), q(0.99)] : null };
  }
  const INST_AMP = 0.38; // the share of the view's height the amplitude lane takes
  // the frequency axis: the band demodulated, else around the frequencies found (a fifth more on each side, never
  // narrower than 4 % of its centre), within 0 (1 Hz on a log axis) and Nyquist
  function instAxis(d, o, rate) {
    const ny = rate / 2, floor = o.scale === 1 ? 1 : 0;
    let lo = floor, hi = ny;
    if (o.hi > 0) { lo = o.lo; hi = o.hi; } else if (d.q) {
      const c = (d.q[0] + d.q[1]) / 2, half = Math.max((d.q[1] - d.q[0]) * 0.7, c * 0.02, 2);
      lo = c - half; hi = c + half;
    }
    lo = Math.max(floor, Math.min(lo, ny * 0.98)); hi = Math.min(ny, Math.max(hi, lo * 1.01 + 1e-3));
    return { fmin: lo, fmax: hi, scale: o.scale === 1 ? 1 : 0 };
  }
  const fmtInstTick = (fq, span) => (span < 200 ? `${+fq.toFixed(span < 4 ? 1 : 0)}` : fmtFreqTick(fq));
  function drawInst(g, d, top, area, W, xOf, col, marks, file) {
    const shift = xOf(d.start), sx = (xOf(d.start + d.span) - shift) / d.bins, X = (j) => shift + (j + 0.5) * sx;
    const hA = Math.round(area * INST_AMP), yF = top + hA, hF = area - hA;
    // the component (faint) inside its envelope (a line on each side)
    const mid = top + hA / 2, amp = (hA * 0.42) / (d.ref || 1);
    g.save();
    g.beginPath(); g.rect(0, top, W, hA); g.clip();
    g.fillStyle = col.faint;
    g.fillRect(0, Math.round(mid), W, 1);
    g.fillStyle = col.accent;
    g.globalAlpha = 0.4;
    let pl = 0, ph = 0;
    for (let j = 0; j < d.bins; j++) {
      const lo0 = d.v[4 * j], hi0 = d.v[4 * j + 1], lo = j ? Math.min(lo0, ph) : lo0, hi = j ? Math.max(hi0, pl) : hi0;
      pl = lo0; ph = hi0;
      const y1 = mid - hi * amp, y2 = mid - lo * amp;
      g.fillRect(shift + j * sx, y1, Math.max(1, sx), Math.max(1, y2 - y1));
    }
    g.globalAlpha = 1;
    g.strokeStyle = col.text;
    g.lineWidth = 1.25 * dpr;
    g.lineJoin = 'round';
    for (const side of [1, -1]) {
      g.beginPath();
      for (let j = 0; j < d.bins; j++) { const y = mid - side * d.v[4 * j + 2] * amp; if (j) g.lineTo(X(j), y); else g.moveTo(X(j), y); }
      g.stroke();
    }
    g.restore();
    if (d.ref > 0) marks.push({ y: Math.round(mid - d.ref * amp), txt: ampLabel(d.ref, file) }, { y: Math.round(mid), txt: '0' });
    // the frequency: a curve on its axis, broken where the component is silent
    g.fillStyle = col.line;
    g.fillRect(0, yF, W, 1);
    const ax = instAxis(d, opts, file.rate), yOf = (fq) => yF + hF * (1 - tAt(fq, ax.scale, ax.fmin, ax.fmax));
    g.fillStyle = col.faint;
    for (const fq of freqTicks(ax.scale, ax.fmin, ax.fmax, 5)) {
      const y = Math.round(yOf(fq));
      if (y < yF + 16 * dpr || y > yF + hF - 4 * dpr) continue;
      g.fillRect(0, y, W, 1);
      marks.push({ y, txt: fmtInstTick(fq, ax.fmax - ax.fmin) });
    }
    marks.push({ y: yF + 8 * dpr, txt: 'Hz', unit: true });
    g.save();
    g.beginPath(); g.rect(0, yF + 1, W, hF - 1); g.clip();
    g.strokeStyle = col.accent;
    g.lineWidth = 1.5 * dpr;
    g.lineJoin = 'round';
    g.beginPath();
    let pen = false;
    for (let j = 0; j < d.bins; j++) {
      const fq = d.v[4 * j + 3];
      if (!Number.isFinite(fq) || (ax.scale === 1 && fq <= 0)) { pen = false; continue; }
      const y = yOf(fq);
      if (pen) g.lineTo(X(j), y); else g.moveTo(X(j), y);
      pen = true;
    }
    g.stroke();
    g.restore();
    // what each lane is, in its corner
    g.font = `${10.5 * dpr}px ${col.font}`;
    g.textBaseline = 'middle';
    for (const [label, y0, room] of [['Amplitude', top, hA], ['Frequency', yF, hF]]) {
      if (room < 22 * dpr) continue;
      const tw = g.measureText(label).width, pad = 5 * dpr, hh = 15 * dpr, ly = y0 + 4 * dpr;
      g.globalAlpha = 0.85;
      g.fillStyle = col.bg;
      g.fillRect(4 * dpr, ly, tw + 2 * pad, hh);
      g.globalAlpha = 1;
      g.fillStyle = col.muted;
      g.fillText(label, 4 * dpr + pad, ly + hh / 2);
    }
  }

  // ---- pointer ----
  let drag = null; // { anchor, moved, edge }
  let lassoPts = $state([]); // the lasso being drawn, CSS px on the canvas
  const lassoOn = $derived(mode === 'spectro' && s.lasso);
  const posOf = (e) => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  const rawAt = (e) => f.view.start + ((e.clientX - canvas.getBoundingClientRect().left) / pw) * f.view.span; // past the sound too
  const frameAt = (e) => Math.max(0, Math.min(f.length, rawAt(e)));

  // ---- markers on the view (markertools.js): an end picked and dragged, or one made with the tool in hand ----
  let mdrag = null; // { m, part, axis, old, moved, made }
  // where times and frequencies are on this view (CSS px of the canvas)
  const markerMap = () => {
    const tx = (sec) => edgeX(sec * f.rate), tf = mode === 'spectro' && opts;
    const b = tf ? bounds(ax, f.rate, f.band) : null;
    const fy = tf ? (hz) => RULER + (h - RULER) * (1 - tAt(Math.min(b.fmax, Math.max(b.fmin, hz)), ax.scale, b.fmin, b.fmax)) : undefined;
    // the name tags, where draw() puts them: a time's at the top, an interval's at the bottom, a band's on the right
    const tag = (m) => {
      const { w: tw, h: th } = tagSize(m.name);
      if (m.kind === 'time') return { x: Math.round(tx(m.at)), y: RULER, w: tw, h: th };
      if (m.kind === 'range') return { x: Math.max(tx(m.at), 0), y: h - th, w: tw, h: th };
      if (!fy) return null;
      return { x: pw - tw - 6, y: fy(m.to), w: tw, h: th };
    };
    return { tx, fy, tag };
  };
  const secAt = (e) => frameAt(e) / f.rate;
  const hzAt = (e) => {
    const r = canvas.getBoundingClientRect(), b = bounds(ax, f.rate, f.band);
    return freqAt(Math.min(1, Math.max(0, 1 - (e.clientY - r.top - RULER) / (r.height - RULER))), ax.scale, b.fmin, b.fmax);
  };
  // the tool in hand: a point marker where clicked (and dragged), an interval or a band drawn from there
  function makeMarker(tool, e) {
    const tf = mode === 'spectro' && opts;
    if (tool === 'band' && !tf) { s.say('Bands: on a time-frequency view or the spectrum'); return null; }
    if (tool === 'time') return startDrag(s.addMarker('time', secAt(e)), 'at', 'x');
    if (tool === 'range') { const t = secAt(e); return startDrag(s.addMarker('range', t, null, t + 1 / f.rate, true), 'to', 'x'); }
    const hz = hzAt(e);
    return startDrag(s.addMarker('band', hz, null, hz * 1.0001, true), 'to', 'y');
  }

  function down(e) {
    if (!f || e.button !== 0) return;
    canvas.setPointerCapture(e.pointerId);
    if (lassoOn) { s.shape = null; lassoPts = [posOf(e)]; return; }
    const [mx, my] = posOf(e), hit = mode !== 'modes' ? hitMarker(f.markers, mx, my, markerMap()) : null;
    if (hit) {
      const y = hit.axis === 'y', grab = hit.part === 'body' ? (y ? hzAt(e) : secAt(e)) : null;
      mdrag = startDrag(hit.m, hit.part, hit.axis, grab, y ? 1 : 0, y ? f.rate / 2 : f.length / f.rate);
      s.markerFocus = hit.m.id;
      return;
    }
    if (s.markerTool && mode !== 'modes') { const d = makeMarker(s.markerTool, e); if (d) mdrag = { ...d, made: true }; return; }
    s.markerFocus = null; // a click beside the markers: none picked (Delete deletes the selection again)
    const fr = frameAt(e), px = f.view.span / pw, near = 6 * px;
    if (f.sel && Math.abs(fr - f.sel.a) < near) drag = { anchor: f.sel.b, moved: true };
    else if (f.sel && Math.abs(fr - f.sel.b) < near) drag = { anchor: f.sel.a, moved: true };
    else if (e.shiftKey) {
      const from = f.sel ? (Math.abs(fr - f.sel.a) < Math.abs(fr - f.sel.b) ? f.sel.b : f.sel.a) : f.cursor;
      drag = { anchor: from, moved: true };
      move(e);
    } else drag = { anchor: fr, moved: false, x: e.clientX };
  }

  function move(e) {
    if (!f) return;
    if (lassoOn && lassoPts.length) {
      const p = posOf(e), q = lassoPts[lassoPts.length - 1];
      if (Math.hypot(p[0] - q[0], p[1] - q[1]) >= 3) lassoPts = [...lassoPts, p];
    }
    const fr = frameAt(e), r = canvas.getBoundingClientRect();
    hover = { frame: fr, x: Math.min(1, (e.clientX - r.left) / pw), y: (e.clientY - r.top) / r.height };
    // the frequency pointed: where a band typed without values goes
    if (mode === 'spectro' && opts) {
      const yy = (e.clientY - r.top - RULER) / (r.height - RULER), b = bounds(ax, f.rate, f.band);
      s.hoverFreq = yy >= 0 && yy <= 1 ? freqAt(1 - yy, ax.scale, b.fmin, b.fmax) : null;
    }
    if (mdrag) { dragTo(mdrag, mdrag.axis === 'y' ? hzAt(e) : secAt(e)); return; }
    if (!drag && !lassoOn && mode !== 'modes') {
      // over a marker's end: it can be dragged; else the tool in hand draws
      const [px, py] = posOf(e), hit = hitMarker(f.markers, px, py, markerMap());
      canvas.style.cursor = hit ? (hit.part === 'body' ? 'move' : hit.axis === 'x' ? 'ew-resize' : 'ns-resize') : s.markerTool ? 'crosshair' : '';
    }
    if (!drag) return;
    if (!drag.moved && Math.abs(e.clientX - drag.x) < 3) return;
    drag.moved = true;
    const a = Math.round(Math.min(drag.anchor, fr)), b = Math.round(Math.max(drag.anchor, fr));
    f.sel = b > a ? { a, b } : null;
  }

  async function up(e) {
    if (mdrag) {
      const d = mdrag;
      mdrag = null;
      s.endMarkerDrag(d, !!d.made);
      if (!d.moved && !d.made) s.markerEdit = { id: d.m.id, x: e.clientX, y: e.clientY }; // a click on it: its bubble
      return;
    }
    if (lassoOn && lassoPts.length) {
      const pts = lassoPts;
      lassoPts = [];
      const xs = pts.map((p) => p[0]), ys = pts.map((p) => p[1]);
      if (pts.length < 4 || Math.max(...xs) - Math.min(...xs) < 4 || Math.max(...ys) - Math.min(...ys) < 4) return;
      const b = bounds(ax, f.rate, f.band), area = h - RULER;
      s.shape = {
        pts: simplify(pts, 24).map(([x, y]) => [
          (f.view.start + (x / pw) * f.view.span) / f.rate,
          freqAt(Math.min(1, Math.max(0, 1 - (y - RULER) / area)), ax.scale, b.fmin, b.fmax),
        ]),
      };
      return;
    }
    if (!drag || !f) return;
    const d = drag;
    drag = null;
    if (!d.moved) {
      f.sel = null;
      f.cursor = Math.round(frameAt(e));
      if (s.playing) { await s.stop(); s.play(); }
    } else if (f.sel) f.cursor = f.sel.a;
  }

  // a double-click on a marker: its name to type; elsewhere, all selected
  function dbl(e) {
    const [mx, my] = posOf(e), hit = mode !== 'modes' && f ? hitMarker(f.markers, mx, my, markerMap()) : null;
    if (hit) s.markerEdit = { id: hit.m.id, x: e.clientX, y: e.clientY, name: true };
    else s.selectAll();
  }

  // right-click: what can be done there (the marker under the pointer, the selection, the crop)
  let ctx = $state(null);
  function menu(e) {
    if (!f) return;
    e.preventDefault();
    const [mx, my] = posOf(e), hit = mode !== 'modes' ? hitMarker(f.markers, mx, my, markerMap()) : null, sel = f.sel, t = secAt(e);
    const full = f.full ?? f.length, cropped = f.gen == null && f.crop && (f.crop[0] > 0 || f.crop[1] < full);
    const items = [];
    if (hit) {
      s.markerFocus = hit.m.id;
      items.push({ label: `Remove the marker ${hit.m.name}`, kbd: 'Del', run: () => s.removeFocusedMarker() }, 'sep');
    }
    if (sel) {
      items.push(
        { label: 'Crop to the selection', run: s.cropToSelection, disabled: f.gen != null },
        { label: 'Zoom to the selection', run: s.zoomSel },
        { label: 'Interval marker', kbd: 'M', run: () => s.addMarker('range', sel.a / f.rate, null, sel.b / f.rate) },
        { label: 'Delete the selection', kbd: '⌫', run: () => s.edit('delete') },
        'sep',
      );
    } else if (!hit) items.push({ label: 'Time marker here', kbd: 'M', run: () => s.addMarker('time', t) }, 'sep');
    if (cropped) items.push({ label: 'Keep the whole file', run: s.uncrop });
    items.push({ label: 'Show the whole file', kbd: '0', run: s.fit });
    ctx = { x: e.clientX, y: e.clientY, items };
  }

  // the selection's edges as handles to drag (as a clip's trim handles in CapCut or iMovie), with their time shown
  // while hovered or dragged
  let edge = $state(null); // 'a' | 'b' while one is dragged
  const edgeX = (fr) => ((fr - f.view.start) / f.view.span) * pw;
  function edgeDown(e, k) {
    if (!f?.sel || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    edge = k;
    drag = { anchor: k === 'a' ? f.sel.b : f.sel.a, moved: true };
  }
  function edgeUp(e) {
    if (!edge) return;
    edge = null;
    up(e);
  }

  $effect(() => {
    const el = canvas;
    const wheel = (e) => {
      if (!s.file) return;
      e.preventDefault();
      const file = s.file;
      // a notch of a mouse wheel and a trackpad's flick alike: in pixels, at most 60 per event (×1.8)
      const dy = Math.max(-60, Math.min(60, e.deltaY * (e.deltaMode === 1 ? 33 : e.deltaMode === 2 ? 600 : 1)));
      if (e.altKey) { // zoom in Y: the frequencies of a time-frequency view (around the pointer's), the amplitude of the waveform
        const k = Math.exp(dy * 0.01);
        if (mode === 'spectro' && opts) {
          const r = canvas.getBoundingClientRect(), y = (e.clientY - r.top - RULER) / (r.height - RULER);
          const b = bounds(ax, file.rate, file.band);
          file.band = zoomBand(ax, file.rate, file.band, k, freqAt(Math.min(1, Math.max(0, 1 - y)), ax.scale, b.fmin, b.fmax));
        } else if (mode === 'wave') {
          file.amp = Math.min(1000, Math.max(1, (file.amp ?? 1) / k));
        }
      } else if (e.ctrlKey || e.metaKey) {
        s.zoom(Math.exp(dy * 0.01), rawAt(e));
      } else {
        const dx = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
        s.setView(file.view.start + (dx / pw) * file.view.span, file.view.span);
      }
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  });

  const readout = $derived.by(() => {
    if (!f || !hover) return '';
    const t = fmtTime(hover.frame, f.rate, s.unit);
    if (mode === 'modes') {
      const d = data, y = (hover.y * h - RULER) / (h - RULER);
      if (d?.kind !== 'modes' || y < 0 || !d.lanes.length) return t;
      return `${t} · ${laneText(d, Math.min(d.lanes.length - 1, Math.floor(y * d.lanes.length)))} of the energy`;
    }
    if (mode === 'inst') {
      const d = data, j = d?.kind === 'inst' ? Math.floor(((hover.frame - d.start) / d.span) * d.bins) : -1;
      if (j < 0 || j >= d.bins) return t;
      const a = d.v[4 * j + 2], hz = d.v[4 * j + 3];
      return [t, a > 0 ? `${(20 * Math.log10(a)).toFixed(1)} ${dbRef(f)}` : '', Number.isFinite(hz) ? `${hz < 1000 ? `${hz.toFixed(1)} Hz` : fmtFreq(hz, 3)} · ${noteName(hz)}` : ''].filter(Boolean).join(' · ');
    }
    if (mode !== 'spectro') return `${t}`;
    const area = 1 - RULER / h, y = (hover.y - RULER / h) / area;
    if (y < 0) return t;
    const b = bounds(ax, f.rate, f.band), fq = freqAt(1 - y, ax.scale, b.fmin, b.fmax);
    if (roll) { // the key under the pointer, and its frequency on the grid
      const a4 = 440 * 2 ** (keys.cents / 1200), m = Math.round(69 + 12 * Math.log2(fq / a4)), hz = a4 * 2 ** ((m - 69) / 12);
      return `${t} · ${noteName(440 * 2 ** ((m - 69) / 12)).split(' ')[0]} · ${hz < 1000 ? `${hz.toFixed(1)} Hz` : fmtFreq(hz, 3)}`;
    }
    return `${t} · ${fmtFreq(fq)} · ${noteName(fq)}${levelAt(hover.x, y)}`;
  });
  // the colour bar's labelled levels: a round step, the floor and the top
  function cbarTicks(lo, hi) {
    const step = [5, 10, 20, 30].find((d) => (hi - lo) / d <= 5) ?? 40, out = [hi, lo];
    for (let v = Math.ceil(lo / step) * step; v < hi; v += step) if (v - lo >= step * 0.6 && hi - v >= step * 0.6) out.push(v);
    return out;
  }
  // the level under the pointer, read in the tile (its 256 steps between floor and top: within a fraction of a dB)
  function levelAt(x, y) {
    const d = data;
    if (d?.kind !== 'tile' || !d.lv || y < 0 || y > 1) return '';
    const c = Math.min(d.cols - 1, Math.max(0, Math.floor(x * d.cols))), r = Math.min(d.rows - 1, Math.max(0, Math.floor(y * d.rows)));
    const v = d.lv[r * d.cols + c], db = d.floorDb + (v / 255) * (d.topDb - d.floorDb);
    return v === 0 ? ` · ≤ ${d.floorDb} ${dbRef(f)}` : v === 255 ? ` · ≥ ${d.topDb} ${dbRef(f)}` : ` · ${db.toFixed(1)} ${dbRef(f)}`;
  }
</script>

<div class="wave" class:fixed={height} style={height ? `height:${height}` : ''} bind:clientWidth={w} bind:clientHeight={h}>
  <canvas bind:this={canvas} class:lasso={lassoOn} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={() => (drag = null)}
          onpointerleave={() => { hover = null; if (mode === 'spectro') s.hoverFreq = null; }} ondblclick={dbl} oncontextmenu={menu} style="width:{w}px;height:{h}px" aria-label="Waveform: drag to select"></canvas>
  {#if f?.sel}
    {#each [['a', f.sel.a], ['b', f.sel.b]] as [k, fr] (k)}
      {@const x = edgeX(fr)}
      {#if x >= -2 && x <= pw + 2}
        <div class="edge {k}" class:on={edge === k} style="left:{x}px;top:{RULER}px" role="slider" tabindex="-1"
             aria-label="Selection {k === 'a' ? 'start' : 'end'}" aria-valuetext={fmtTime(fr, f.rate, s.unit)}
             onpointerdown={(e) => edgeDown(e, k)} onpointermove={move} onpointerup={edgeUp} onpointercancel={edgeUp}>
          <span class="grip"></span>
          <span class="etime mono">{fmtTime(fr, f.rate, s.unit)}</span>
        </div>
      {/if}
    {/each}
  {/if}
  {#if canCrop && RULER}
    {#each [0, 1] as which (which)}
      {@const x = edgeX(flagFr(which))}
      {#if x >= -12 && x <= pw + 12}
        <div class="cflag" class:end={which} class:on={cdrag?.which === which} style="left:{x}px">
          <span class="tab" style="height:{RULER}px" role="slider" tabindex="-1" aria-label="Crop {which ? 'end' : 'start'}" aria-valuetext={flagTime(flagFr(which))}
                title="Crop {which ? 'end' : 'start'}: drag to move it" onpointerdown={(e) => flagDown(e, which)} onpointermove={flagMove} onpointerup={flagUp}
                onpointercancel={() => (cdrag = null)}><i></i></span>
          {#if cdrag?.which === which && cdrag.moved}<span class="ctime mono" style="top:{RULER + 6}px">{flagTime(cdrag.fr)}</span>{/if}
        </div>
      {/if}
    {/each}
    {#if cdrag?.moved && (cdrag.which ? cdrag.fr < f.length : cdrag.fr > 0)}
      {@const x0 = Math.max(0, edgeX(cdrag.which ? cdrag.fr : 0))}
      {@const x1 = Math.min(pw, edgeX(cdrag.which ? f.length : cdrag.fr))}
      <div class="cveil" style="left:{x0}px;width:{Math.max(0, x1 - x0)}px;top:{RULER}px"></div>
    {/if}
  {/if}
  {#if ctx}<ContextMenu {...ctx} onclose={() => (ctx = null)} />{/if}
  {#if s.monitorLabel}<span class="monchip" style="top:{RULER + 6}px">{s.monitorLabel}</span>{/if}
  {#if !hint && readout}<span class="readchip mono">{readout}</span>{/if}
  {#if computing}<span class="computing mono" role="status"><span class="spin"></span>Computing…</span>{/if}
  {#if f}<div class="gutter" style="top:{RULER}px;width:{GUTTER}px" title={roll ? 'The keys, each C named (Alt + wheel zooms them)' : mode === 'spectro' ? `Colour bar in ${dbRef(f)}: ${dbRefLong(f)}. Floor and top: in the view's settings` : mode === 'wave' ? `Amplitude, ${f.unit ? `in ${f.unit}` : '1 = full scale'} (Alt + wheel zooms it)` : mode === 'inst' ? `Amplitude, ${f.unit ? `in ${f.unit}` : '1 = full scale'}, over the frequency in Hz` : ''}></div>{/if}
</div>
{#if hint}<p class="hint readout" title="Drag selects · Shift+click extends · Wheel scrolls · Ctrl/⌘+wheel zooms · Alt+wheel zooms the amplitude">{readout || '\u00a0'}</p>{/if}

<style>
  .wave { position: relative; height: clamp(240px, calc(100vh - 400px), 900px); /* the view takes the room the page leaves */ border-radius: 0 0 var(--radius) var(--radius); overflow: hidden; }
  .wave.fixed { border-radius: 0; }
  canvas { position: absolute; inset: 0; display: block; cursor: text; touch-action: none; }
  canvas.lasso { cursor: crosshair; }
  .edge { position: absolute; bottom: 0; width: 14px; transform: translateX(-50%); z-index: 2; cursor: ew-resize; touch-action: none; }
  .edge::before { content: ''; position: absolute; left: 50%; top: 0; bottom: 0; width: 2px; transform: translateX(-50%); background: var(--accent); }
  .grip { position: absolute; left: 50%; top: 50%; width: 8px; height: 30px; transform: translate(-50%, -50%); border-radius: 4px; background: var(--accent);
    box-shadow: 0 0 0 2px var(--surface), 0 2px 6px rgba(0, 0, 0, .25); transition: height .1s, width .1s; }
  .grip::after { content: ''; position: absolute; left: 50%; top: 50%; width: 2px; height: 12px; transform: translate(-50%, -50%); border-radius: 1px;
    background: color-mix(in srgb, var(--surface) 70%, transparent); }
  .edge:hover .grip, .edge.on .grip { width: 10px; height: 38px; }
  .etime { position: absolute; bottom: 6px; padding: 2px 6px; border-radius: 5px; font-size: 10.5px; white-space: nowrap; pointer-events: none;
    background: var(--accent); color: var(--on-accent, #fff); opacity: 0; transition: opacity .1s; }
  .edge.a .etime { right: 9px; }
  .edge.b .etime { left: 9px; }
  .edge:hover .etime, .edge.on .etime { opacity: 1; }
  /* shown only if the computation lasts (a quick one never flashes it) */
  .computing { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); z-index: 3; display: inline-flex; align-items: center; gap: 8px;
    padding: 6px 12px; border-radius: 8px; font-size: 12px; color: var(--text); background: color-mix(in srgb, var(--surface) 88%, transparent);
    box-shadow: 0 0 0 1px var(--line); opacity: 0; animation: show 0s .4s forwards; pointer-events: none; }
  @keyframes show { to { opacity: 1; } }
  .spin { width: 12px; height: 12px; border-radius: 50%; border: 2px solid var(--line); border-top-color: var(--accent); animation: turn .8s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  .gutter { position: absolute; right: 0; bottom: 0; }
  /* the crop's flags: a line down the view, a tab in the ruler (pointing into the part kept), which is the handle:
     wider than its drawing (the <i>), so it is easy to take */
  .cflag { position: absolute; top: 0; bottom: 0; width: 0; z-index: 3; pointer-events: none; }
  .cflag::before { content: ''; position: absolute; top: 0; bottom: 0; left: -1px; width: 2px; background: var(--text); opacity: .8; }
  .cflag .tab { position: absolute; top: 0; left: -7px; width: 26px; pointer-events: auto; cursor: ew-resize; touch-action: none; }
  .cflag.end .tab { left: auto; right: -7px; }
  .cflag .tab i { position: absolute; top: 0; bottom: 0; left: 6px; width: 13px; background: var(--text); clip-path: polygon(0 0, 100% 0, 100% 45%, 0 100%); }
  .cflag.end .tab i { left: auto; right: 6px; clip-path: polygon(0 0, 100% 0, 100% 100%, 0 45%); }
  .cflag .tab:hover i, .cflag.on .tab i { background: var(--accent); }
  .cflag.on::before { background: var(--accent); opacity: 1; }
  .ctime { position: absolute; left: 6px; padding: 2px 6px; border-radius: 5px; font-size: 10.5px; white-space: nowrap; background: var(--accent); color: var(--on-accent, #fff); }
  .cflag.end .ctime { left: auto; right: 6px; }
  .cveil { position: absolute; bottom: 0; z-index: 2; pointer-events: none; background: color-mix(in srgb, var(--bg) 62%, transparent); }
  .readout { min-height: 1.5em; margin: 0; padding: 6px 14px 8px; border-top: 1px solid var(--line); }
</style>
