// session.svelte.js — the page's state and every action: the open files (each with its view, selection and
// cursor), playback and recording, edits and effects (through the catalog read from the engine), the processing
// stack (every operation, effects changed live in the side panel after the fact), the synthetic data, exports (WAV, Opus, recipe JSON) and the small things around them (meter, volume, toast).
// Components read it and call it; nothing else holds state.
import { generate, DEFAULT_FORMULA } from './generator.js';
import { isProject, viewsDoc, viewsFrom, fitDoc, projectLink } from './projectdoc.js';
import { untrack } from 'svelte';
import { theme } from './theme.svelte.js';
import { Engine, isVideo } from './engine.js';
import { remembered, remember } from './prefs.js';
import { offline } from './offline.js';
import { download } from './download.js';
import { newRep, defaultReps, defaultsOf, readReps, VIEWS_REV, repName, repSummary, spectrumScopes } from './reps.js';
import { isRoll } from './methods.js';
import { figure } from './figure.js';
import { planCode, effectValues } from './codeplan.js';
import { isData, parseData, channelsOf } from './dataimport.js';
import { dbRef } from './units.js';
import { COLORS, newMarker, markerText, sameSpan, rangeAt, markerData, markersDoc, readMarkers, markersAtRate, isPair, readValue, stopsOf, nextStop, beatGrid } from './markers.js';
import { fmtTime, fmtRate, fmtBpm } from './timefmt.js';
import { midiFile } from './midi.js';
import { summary } from './operations.js';

const MIN_SPAN = 32; // frames across the whole width at the deepest zoom


// whether this browser shares the system's sound with a screen (getDisplayMedia's audio: Chromium browsers)
export const CAN_RECORD_SYSTEM = typeof navigator !== 'undefined' && !!navigator.mediaDevices?.getDisplayMedia
  && !!navigator.userAgentData?.brands?.some((b) => /Chromium/.test(b.brand));

// the right panel's width at first (CSS px; dragged wider or narrower, double-click: back to it)
export const PANEL_W = 300;

// the sample rates offered to resample to, Hz
export const RATES = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 192000];

// what the page adds to a sound beside what the engine says of it (its info), at first; these are what is kept with
// the sound for the next visit (uiOf), with its view and its markers
const FILE = { name: '', example: null, gen: null, sel: null, cursor: 0, amp: 1, band: null, unit: '', scale: 1, data: false, from: null, video: false, grid: null };
const uiOf = (f) => ({ ...Object.fromEntries(Object.keys(FILE).map((k) => [k, $state.snapshot(f[k])])), view: { ...f.view }, markers: $state.snapshot(f.markers) });

class Session {
  engine = new Engine();
  started = $state(false);
  starting = $state(false);
  // until the first sound is there (the last visit's, the test signal, a link's): the middle waits, it offers nothing yet
  booting = $state(true);
  bootStep = $state(0); // 0 the engine, 1 the sounds kept, 2 the first sound (EditView says which)
  catalog = $state(null);
  files = $state([]);
  cur = $state(-1);
  version = $state(0); // bumps after every change of the audio: the views fetch again
  playing = $state(false);
  playhead = $state(0);
  recording = $state(null); // { label, peaks: [], frames, peak }
  meter = $state({ level: 0, hold: -Infinity });
  volume = $state(remembered('oaeditor.volume', -6));
  // what the panel on the right shows (stages.js): source (the file and its crop, or its formula), process (the stack
  // of effects; always at first) or view (the representations stacked under the waveform; their gear opens it);
  // and its width in px, dragged by its left edge
  stage = $state('process');
  // what is being computed (the engine's requests not answered yet, and a formula's run): the progress bar says it
  work = $state([]);
  ctxRate = $state(0); // the sound card's rate: a file at another one is heard faster or slower (`speed`)
  panelW = $state(remembered('oaeditor.panelW', PANEL_W));
  main = $state('editor'); // editor | code (the project as JSON, from the menu or the palette; always the editor at first)
  unit = $state(remembered('oaeditor.unit', 'time')); // time | samples
  // the representations stacked under the waveform (reps.js), the one whose settings are open in the
  // panel, and what each time-frequency one cost last
  // (stored under a new name since the views on offer changed: everyone starts again from the defaults)
  // (a view of the Levenberg-Marquardt reassignment, no longer offered, comes back as the classical one)
  reps = $state(readReps(remembered('oaeditor.views', null), remembered('oaeditor.views.rev', 1)) ?? defaultReps());
  repOpen = $state(null); // folded open in the inspector
  repActive = $state(remembered('oaeditor.repActive', null)); // the tab shown in the middle
  repStatus = $state({});
  expanded = $state([]); // the operations whose card is open in the stack
  #lastK = null; // the operation changed last: its next changes join the same undo step
  toast = $state(null);
  palette = $state(null); // the command palette, when open: { query, scope }
  loop = $state(remembered('oaeditor.loop', false)); // playback loops the selection (else the whole sound)
  // the settings (the cog at the bottom left): what Record records — the microphone (`recordDevice`: its id, '' the
  // default one) or the system's sound (a screen or tab share, where the browser offers its audio: Chrome, Edge)
  settingsOpen = $state(false);
  recordSource = $state(remembered('oaeditor.recordSource', 'mic')); // mic | system
  recordDevice = $state(remembered('oaeditor.recordDevice', ''));
  // the open sounds kept for the next visit (the engine worker's store.js: the browser's own storage for this site):
  // the preference, and whether this tab has the storage (another tab open on the page may hold it)
  keeping = $state(remembered('oaeditor.keep', true));
  kept = $state(false);
  #keepTimer = null;
  // a new version of the page is ready (offline.js): the function that reloads on it, shown as a notice with its button
  update = $state(null);
  get recordLabel() { return this.recordSource === 'system' && CAN_RECORD_SYSTEM ? 'Record the system sound' : 'Record'; }
  // what is heard and drawn, to compare: -1 the sound as processed, -2 before (every effect off), k effect k alone
  monitor = $state(-1);
  shortcutsOpen = $state(false);
  linesList = $state(null); // the Spectrum's model lines as a table (LinesDialog), when open: { method, what, unit, decay, lines }
  recipeOpen = $state(false);
  dragging = $state(false);
  #rec = null;
  #previewTimer = null;
  #toastTimer = null;
  #busy = false;
  #panelQueue = Promise.resolve(); // preview, apply and cancel run one after the other

  #panelRun(fn) {
    this.#panelQueue = this.#panelQueue.then(fn, fn);
    return this.#panelQueue;
  }

  get file() { return this.files[this.cur] ?? null; }
  get effects() { return this.catalog?.effects ?? []; }

  constructor() {
    $effect.root(() => {
      $effect(() => remember('oaeditor.volume', this.volume));
      $effect(() => { if (theme.rev) untrack(() => this.version++); }); // a new theme: the canvases draw again
      $effect(() => remember('oaeditor.unit', this.unit));
      $effect(() => { remember('oaeditor.views', $state.snapshot(this.reps)); remember('oaeditor.views.rev', VIEWS_REV); });
      $effect(() => remember('oaeditor.repActive', this.repActive));
      $effect(() => remember('oaeditor.loop', this.loop));
      $effect(() => remember('oaeditor.recordSource', this.recordSource));
      $effect(() => remember('oaeditor.recordDevice', this.recordDevice));
      $effect(() => remember('oaeditor.panelW', this.panelW));
      $effect(() => this.engine.setVolume(this.volume));
      // what the page knows of each sound (uiOf) written a moment after it changes, with their order and the one shown
      $effect(() => {
        if (!this.kept) return;
        const said = this.#said();
        clearTimeout(this.#keepTimer);
        this.#keepTimer = setTimeout(() => this.engine.call('keep', said).catch(() => {}), 600);
      });
    });
    // the page left (closed, reloaded, put behind): written at once
    globalThis.addEventListener?.('visibilitychange', () => { if (document.visibilityState === 'hidden') this.keepNow(); });
    // the page can be opened with no network, and says when a new version of it is there: reloading keeps the sounds
    offline((reload) => { this.update = async () => { await this.keepNow(); reload(); }; });
  }

  // ---- start ----

  start = async () => {
    if (this.started || this.starting) return;
    this.starting = true;
    try {
      await this.engine.start();
      this.catalog = this.engine.catalog;
      this.engine.setVolume(this.volume);
      this.engine.on('pos', () => { if (this.playing && !this.#raf) this.#raf = requestAnimationFrame(this.#tick); });
      this.engine.on('ended', () => { this.playing = false; });
      this.engine.on('context', (ctx) => { this.ctxRate = ctx.sampleRate; });
      this.engine.on('busy', (list) => { this.work = list; });
      this.engine.on('store', (m) => { if (m.full) this.say('No room left in the browser\'s storage: the new sounds are not kept for the next visit', 'error'); });
      this.startMeter();
      this.started = true;
    } catch (e) {
      this.say(`Could not start: ${e.message}`, 'error');
    } finally {
      this.starting = false;
    }
  };

  startMeter() {
    let held = -Infinity, buf = null;
    const tick = () => {
      const a = this.engine.analyser;
      if (a) {
        if (!buf || buf.length !== a.fftSize) buf = new Float32Array(a.fftSize);
        a.getFloatTimeDomainData(buf);
        let pk = 0;
        for (const v of buf) pk = Math.max(pk, Math.abs(v));
        const db = 20 * Math.log10(pk + 1e-9);
        held = Math.max(db, held - 0.5);
        this.meter = { level: Math.max(0, Math.min(1, (db + 60) / 60)), hold: held };
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  // ---- kept for the next visit ----

  #said() { return [this.files.map((f) => ({ pid: f.pid, ui: uiOf(f) })), this.cur]; }

  // what is open written now, the changes still waiting first (answered once it is all in the storage)
  keepNow = async () => {
    if (!this.kept) return;
    clearTimeout(this.#keepTimer);
    await this.engine.call('keep', this.#said()).catch(() => {});
  };

  // the sounds of the last visit, as they were left (their effects done again; the undo history starts again) → how
  // many came back. Asked with sounds open already (keeping switched on), the storage starts again from those.
  restore = async () => {
    if (!this.started || !this.keeping) return 0;
    try {
      const r = await this.engine.call('restore');
      for (const { ui, ...info } of r.kept) {
        const f = { ...FILE, name: 'Sound', ...info, view: { start: 0, span: Math.max(info.length, MIN_SPAN) }, ...(ui ?? {}), saved: info.edits };
        f.markers = Array.isArray(f.markers) ? f.markers : [];
        for (const m of f.markers) this.#markerId = Math.max(this.#markerId, (m.id ?? 0) + 1);
        f.cursor = Math.max(0, Math.min(f.cursor || 0, f.length));
        if (f.sel && !(f.sel.b - f.sel.a >= 1 && f.sel.a >= 0 && f.sel.b <= f.length)) f.sel = null;
        this.files.push(f);
        const { lo, hi } = this.extent(f), span = Math.max(MIN_SPAN, Math.min(f.view?.span || hi - lo, hi - lo || MIN_SPAN));
        this.files.at(-1).view = { span, start: Math.max(lo, Math.min(f.view?.start || 0, hi - span)) };
      }
      if (r.kept.length) await this.select(Math.max(0, Math.min(r.active, this.files.length - 1)));
      this.kept = r.on;
      return r.kept.length;
    } catch (e) {
      this.say(`Could not bring back the sounds: ${e.message}`, 'error');
      return 0;
    }
  };

  // keeping switched on or off (Settings): off, what was kept is removed from the browser's storage
  setKeeping = async (on) => {
    this.keeping = on;
    remember('oaeditor.keep', on);
    if (on) { await this.restore(); if (!this.kept) this.say('Not kept: another tab has the storage, or this browser has none'); return; }
    this.kept = false;
    clearTimeout(this.#keepTimer);
    await this.engine.call('keepNothing').catch(() => {});
  };

  say(text, kind = 'info') {
    this.toast = { text, kind };
    clearTimeout(this.#toastTimer);
    this.#toastTimer = setTimeout(() => (this.toast = null), kind === 'error' ? 6000 : 2800);
  }

  // runs an action, turning a failure into a toast
  async guard(fn) {
    try { return await fn(); } catch (e) { this.say(e.message, 'error'); }
  }

  // ---- files ----

  openFiles = async (list) => {
    const files = [...list]; // now: the input's FileList empties once it is reset
    if (!this.started) await this.start();
    for (const f of files) {
      if (isData(f)) { await this.openData(f); continue; } // a table or an array: its dialog says how to read it
      if (/\.json$/i.test(f.name) || f.type === 'application/json') { await this.openJson(f); continue; } // a project, or markers
      await this.guard(async () => {
        // a video is opened as a sound: its soundtrack, the image left (`video`: the Source tab says so)
        const video = isVideo(f);
        if (!video && !/^audio\//.test(f.type) && !/\.(wav|mp3|ogg|opus|flac|m4a|aac|aif+)$/i.test(f.name)) throw new Error(`${f.name}: not a sound nor a video (data: CSV, TXT, NPY)`);
        const info = await this.engine.open(f);
        this.addFile(f.name.replace(/\.[^.]+$/, ''), info, null, null, { video });
      });
    }
  };

  // ---- markers (markers.js; MarkersPanel): per sound, named and coloured, drawn on the views ----
  // An interval can be what an effect learns from (the Denoise's noise sample) and what the Spectrum analyses.
  hoverFreq = null; // the frequency under the pointer on a time-frequency view or the spectrum (a band added without values goes around it)
  // the marker tools beside the views (MarkerTools, markertools.js): the tool in hand (null: Select; else the kind of
  // marker a click or a drag adds) and the marker last picked on a view or in the list (highlighted in both)
  markerTool = $state(null);
  markerFocus = $state(null);
  // the marker edited in its bubble on a view (MarkerBubble): { id, x, y (client px), name (its name to type) }
  markerEdit = $state(null);
  #markerId = 1;
  #nextMarkerId = () => this.#markerId++;

  // a marker: `at` (and `to` for an interval; by default the cursor or the selection; for a band, half an octave
  // around the frequency under the pointer), named `name` (by default T1, R1, B1…); M on a selection: an interval
  addMarker = (kind = 'time', at = null, name = null, to = null, quiet = false) => {
    const f = this.file;
    if (!f) return null;
    f.markers ??= [];
    if (kind === 'time' && at == null && f.sel) kind = 'range';
    if (at == null) {
      if (kind === 'time') at = f.cursor / f.rate;
      else if (kind === 'range') { if (!f.sel) return this.say('Select the interval first', 'error'), null; at = f.sel.a / f.rate; to = f.sel.b / f.rate; }
      else { at = this.hoverFreq ?? Math.min(1000, f.rate / 4); to = Math.min(f.rate / 2, at * Math.SQRT2); at /= Math.SQRT2; }
    }
    let m;
    try { m = newMarker(f.markers, this.#nextMarkerId(), kind, at, to, name); } catch (e) { return this.say(e.message, 'error'), null; }
    f.markers.push(m);
    if (!quiet) this.say(`Marker ${m.name}: ${this.markerText(m)}`);
    this.markerFocus = m.id;
    return f.markers.at(-1);
  };
  markerText = (m, f = this.file) => markerText(m, f.rate, this.unit);
  // an interval moved: the effects that took it as their noise sample follow it (the copy in their parameters,
  // s1/e1 … s4/e4, is found by its old times)
  moveMarker = (m, at, to = m.to) => {
    const f = this.file;
    if (!f) return;
    const [a0, b0] = [m.at, m.to];
    m.at = at;
    if (to != null) m.to = to;
    if (m.kind !== 'range') return;
    f.ops.forEach((op, k) => {
      for (const [ra, rb, i] of this.noiseRegions(op)) {
        if (sameSpan(ra, rb, a0, b0)) this.changeEffect(k, { params: { [`s${i}`]: +at.toFixed(6), [`e${i}`]: +m.to.toFixed(6) } });
      }
    });
  };
  // a drag of a marker on a view ended (markertools.js): its values put back, then moved as from the list (an
  // interval carries the effects that learn from it); `made`: drawn with a tool — kept if it was drawn wide
  // enough (an interval of 10 ms, a band of 1 %), else removed (a click: a point marker keeps its place)
  endMarkerDrag = (d, made = false) => {
    const m = d.m, f = this.file;
    if (!f) return;
    if (made && isPair(m.kind) && (!d.moved || (m.kind === 'range' ? m.to - m.at < 0.01 : m.to / m.at < 1.01))) {
      this.removeMarker(m.id);
      return;
    }
    if (made) { this.say(`Marker ${m.name}: ${this.markerText(m)}`); return; }
    if (!d.moved) return;
    const [at, to] = [m.at, m.to];
    [m.at, m.to] = d.old;
    if (m.to === undefined) delete m.to;
    this.moveMarker(m, at, to);
  };
  // the interval marker an effect's noise part is (the same times), if any
  rangeOf = (ra, rb, f = this.file) => rangeAt(f?.markers, ra, rb);
  // how many effects learn from interval m
  learnersOf = (m, f = this.file) => (f?.ops ?? []).filter((op) => this.noiseRegions(op).some(([ra, rb]) => sameSpan(ra, rb, m.at, m.to))).length;
  // the markers as their JSON file (markers.js markersDoc)
  exportMarkers = () => {
    const f = this.file;
    if (!f?.markers?.length) return this.say('No marker to export', 'error');
    const name = `${f.name}.markers.json`.replace(/[^\p{L}\p{N} ._-]/gu, '');
    download(JSON.stringify(markersDoc(f.name, f.rate, f.markers), null, 2), name, 'application/json');
    this.say(`Saved ${name}`);
  };
  // markers from JSON (a file as exported, the project's), checked (markers.js readMarkers)
  markersFrom = (list) => readMarkers(list, this.#nextMarkerId, this.file?.markers?.length ?? 0);
  importMarkers = async (file) => {
    const f = this.file;
    if (!f || !file) return;
    await this.guard(async () => {
      let doc;
      try { doc = JSON.parse(await file.text()); } catch { throw new Error(`${file.name}: not JSON`); }
      const list = Array.isArray(doc) ? doc : doc?.markers;
      if (!Array.isArray(list)) throw new Error(`${file.name}: no "markers" list`);
      const ok = this.markersFrom(list);
      f.markers = [...(f.markers ?? []), ...ok];
      this.say(`${ok.length} marker${ok.length === 1 ? '' : 's'} added${ok.length < list.length ? ` (${list.length - ok.length} not read)` : ''}`);
    });
  };
  removeMarker = (id) => {
    const f = this.file;
    if (f?.markers) f.markers = f.markers.filter((m) => m.id !== id);
    if (this.markerEdit?.id === id) this.markerEdit = null;
  };
  // one end of a marker typed (`which`: 'at' | 'to'): it moves there when the value reads and keeps the order (an
  // interval carries the effects that learn from it); false when it did not move
  placeMarker = (m, which, text) => {
    const f = this.file, v = readValue(text, m.kind, f.rate, this.unit);
    if (v == null || Number.isNaN(v)) return false;
    if (which === 'to') { if (!(v > m.at)) return false; this.moveMarker(m, m.at, v); }
    else { if (isPair(m.kind) && !(v < m.to)) return false; this.moveMarker(m, v); }
    return true;
  };
  // the marker picked on a view or in the list, removed (Delete): false when none is picked
  removeFocusedMarker = () => {
    const m = this.file?.markers?.find((x) => x.id === this.markerFocus);
    this.markerFocus = null;
    if (!m) return false;
    this.removeMarker(m.id);
    this.say(`Marker ${m.name} removed`);
    return true;
  };
  // the cursor (a time) or the selection (an interval) there, in view
  // ---- tempo and beats (tfr::beat, through the engine worker) ----
  // The sound's grid, f.grid = { bpm, beats: [seconds…] }: found on a command, over the selection else the whole
  // sound as processed; drawn as faint lines on the time views, stops of Alt + ← →, kept with the sound. As a
  // marker's, its times stay where they are when the sound is edited: detected again then.
  detectBeats = async () => {
    const f = this.file;
    if (!f?.length) return;
    const [a, b] = f.sel ? [f.sel.a, f.sel.b] : [0, f.length];
    await this.guard(async () => {
      const r = await this.engine.call('beats', [f.pid, a, b]);
      // the grid covers the stretch analysed: the beats found, continued to both of its ends (beatGrid)
      f.grid = r.beats.length < 2 ? null : { bpm: r.bpm, ...beatGrid(r.beats.map((x) => x / f.rate), a / f.rate, b / f.rate) };
      this.version++;
      this.say(f.grid ? `${fmtBpm(r.bpm)} · ${f.grid.beats.length} beats` : 'No steady beat found');
    });
  };
  clearBeats = () => {
    if (!this.file?.grid) return;
    this.file.grid = null;
    this.version++;
  };
  // the beats as time markers (numbered, one colour), to move, name or export them; the grid goes
  beatsToMarkers = () => {
    const f = this.file;
    if (!f?.grid) return;
    f.markers ??= [];
    for (const [i, t] of f.grid.beats.entries()) f.markers.push({ ...newMarker(f.markers, this.#nextMarkerId(), 'time', t, null, `${i + 1}`), color: COLORS[7] });
    this.say(`${f.grid.beats.length} markers added`);
    f.grid = null;
    this.version++;
  };

  // ---- the notes as a MIDI file (midi.js) ----
  // Of the selection, else the whole sound, as processed: one voice read by pYIN, or (`chords`) the notes of an
  // instrument that plays several at once, each as loud as it was found (100 for the loudest, 2 less per dB).
  // Read with the settings of the view of that kind when there is one; written at the tempo found (else 120: the
  // times are the same in seconds).
  exportMidi = async (chords = false) => {
    const f = this.file;
    if (!f?.length) return;
    const [a, b] = f.sel ? [f.sel.a, f.sel.b] : [0, f.length];
    const r = this.reps.find((x) => x.kind === 'tf' && x.method === (chords ? 15 : 12));
    const opts = chords ? { chords: true, notesFloor: r?.notesFloor, notesStiff: r?.notesStiff, a4: r?.a4, chan: r?.chan }
      : r ? { pitchMin: r.pitchMin, pitchMax: r.pitchMax, pitchFrame: r.pitchFrame, a4: r.a4, chan: r.chan } : {};
    await this.guard(async () => {
      const notes = await this.engine.call('notes', [f.pid, a, b, opts]);
      if (!notes.length) return this.say(chords ? 'No note found' : 'No note found: one voice or one instrument at a time is read', 'error');
      const name = `${f.name}.mid`.replace(/[^\p{L}\p{N} ._-]/gu, '');
      const top = Math.max(...notes.map((n) => n.level ?? 0));
      const velocity = (n) => (chords ? Math.max(16, Math.min(127, Math.round(100 + 2 * (n.level - top)))) : undefined);
      download(midiFile(notes.map((n) => ({ start: (n.start - a) / f.rate, end: (n.end - a) / f.rate, midi: n.midi, velocity: velocity(n) })), { bpm: f.grid?.bpm || 120, name: f.name }), name, 'audio/midi');
      this.say(`Saved ${name} · ${notes.length} note${notes.length > 1 ? 's' : ''}`);
    });
  };

  goToMarker = (m) => {
    const f = this.file;
    if (!f || (m.kind !== 'time' && m.kind !== 'range')) return;
    const a = Math.max(0, Math.min(f.length, Math.round(m.at * f.rate)));
    if (m.kind === 'range') {
      const b = Math.max(a + 1, Math.min(f.length, Math.round(m.to * f.rate)));
      f.sel = { a, b };
      f.cursor = a;
      if (a < f.view.start || b > f.view.start + f.view.span) this.setView(Math.max(0, a - (b - a) * 0.1), Math.max(f.view.span, (b - a) * 1.2));
      return;
    }
    f.cursor = a;
    f.sel = null;
    if (a < f.view.start || a > f.view.start + f.view.span) this.setView(a - f.view.span / 2, f.view.span);
  };

  // ---- data (dataimport.js, DataImport.svelte) ----
  dataImport = $state(null); // { file, parsed } while its dialog is open

  openData = async (file) => {
    await this.guard(async () => {
      const parsed = await parseData(file);
      this.dataImport = { file, parsed };
    });
  };

  // the dialog's choice: the columns kept as channels, the rate, the unit, the factor the values are divided by
  openDataAs = async ({ keep, rate, unit, scale }) => {
    const d = this.dataImport;
    if (!d) return;
    if (!this.started) await this.start();
    await this.guard(async () => {
      const chans = channelsOf(d.parsed, keep, scale), hz = Math.max(1, Math.round(rate));
      const info = await this.engine.call('openPcm', [hz, chans], chans.map((c) => c.buffer));
      this.dataImport = null;
      // unit: what the values are in ('' a sound's: 1 = full scale); scale: what they were divided by; data: not a sound
      this.addFile(d.file.name.replace(/\.[^.]+$/, ''), info, null, null, { unit: unit || '', scale, data: true });
      if (hz !== rate) this.say(`Rate ${+rate.toPrecision(8)} Hz kept as ${hz} Hz`);
    });
  };

  // example: its name in the synthetic data when it is one of them, as made (the sidebar lists it there); gen: the formula it was made from
  addFile(name, info, example = null, gen = null, extra = {}) {
    // amp: the waveform's amplitude zoom (1: ±1 fills a lane); band: the frequencies its time-frequency views show
    // ([lo, hi] Hz; null: all), both zoomed by Alt + wheel
    this.files.push({ ...FILE, ...info, name, example, gen, saved: info.edits, view: { start: 0, span: Math.max(info.length, MIN_SPAN) }, markers: [], ...extra });
    this.select(this.files.length - 1);
  }

  select = async (i) => {
    if (i < 0 || i >= this.files.length) return;
    await this.stop();
    await this.setMonitor(-1);
    this.#lastK = null;
    this.expanded = [];
    this.cur = i;
    // the Source tab follows the sound: the formula it was made from, when it was
    const g = this.file;
    if (g.gen != null && this.formula?.target !== g.pid) { this.#keepDraft(); this.formula = this.#formulaOf(g.gen, g.pid); }
    this.engine.prepare(this.file.rate); // the audio output at its rate: made beside, the sound is shown at once
    this.version++;
  };

  step = (d) => this.select((this.cur + d + this.files.length) % this.files.length);

  close = async (i = this.cur) => {
    const f = this.files[i];
    if (!f) return;
    if (i === this.cur) await this.stop();
    await this.engine.call('close', [f.pid]);
    this.files.splice(i, 1);
    this.cur = Math.min(this.cur >= i ? this.cur - 1 : this.cur, this.files.length - 1);
    if (this.cur < 0 && this.files.length) this.cur = 0;
    this.version++;
  };

  refresh(info) {
    Object.assign(this.file, info);
    if (!info.monitor) this.monitor = -1; // a change of the processing ends a comparison
    const f = this.file;
    f.cursor = Math.min(f.cursor, f.length);
    if (f.sel) f.sel = { a: Math.min(f.sel.a, f.length), b: Math.min(f.sel.b, f.length) };
    if (f.sel && f.sel.b - f.sel.a < 1) f.sel = null;
    const { lo, hi } = this.extent(f), span = Math.max(MIN_SPAN, Math.min(f.view.span, hi - lo || MIN_SPAN));
    f.view = { span, start: Math.max(lo, Math.min(f.view.start, hi - span)) };
    this.version++;
  }

  // ---- view ----

  // What the time views can show, in the sound's frames: the sound [0, length], and beside it, greyed, the parts of
  // the file the crop leaves out (as a clip's sample past its start and end markers in Ableton Live): before 0 and
  // past the length, in proportion when edits changed the length. k: file frames per sound frame.
  extent(f = this.file) {
    if (!f) return { lo: 0, hi: 0, k: 1 };
    const full = f.full ?? f.length, [a, b] = f.crop ?? [0, full], k = f.length ? (b - a) / f.length : 1;
    if (f.gen != null || !f.length || !(k > 0)) return { lo: 0, hi: f.length, k: 1 };
    return { lo: -a / k, hi: f.length + (full - b) / k, k };
  }
  setView(start, span) {
    const f = this.file;
    if (!f) return;
    const { lo, hi } = this.extent(f);
    span = Math.max(MIN_SPAN, Math.min(span, Math.max(hi - lo, MIN_SPAN)));
    start = Math.max(lo, Math.min(start, Math.max(lo, hi - span)));
    f.view = { start, span };
  }
  zoom = (factor, centre) => {
    const f = this.file;
    if (!f) return;
    const c = centre ?? (this.playing ? this.playhead : f.sel ? (f.sel.a + f.sel.b) / 2 : f.cursor);
    const span = f.view.span * factor;
    const t = (c - f.view.start) / f.view.span; // keep `c` where it is on screen
    this.setView(c - t * Math.max(MIN_SPAN, span), span);
  };
  fit = () => { const e = this.extent(); if (this.file) this.setView(e.lo, e.hi - e.lo); }; // the whole file, crop or not
  // the zoom in Y back to the whole: the amplitude, the frequencies
  fitY = () => { const f = this.file; if (f) { f.amp = 1; f.band = null; } };
  zoomSel = () => { const f = this.file; if (f?.sel) this.setView(f.sel.a, f.sel.b - f.sel.a); };

  // ---- the cursor by the keys ----

  // The cursor to `frame`, as a text editor's caret: alone, the selection goes; `extend` (Shift), the selection runs
  // from where the cursor was (its anchor: the cursor stays there) to `frame`. The view follows; what is playing
  // goes on from there.
  moveTo = async (frame, extend = false) => {
    const f = this.file;
    if (!f) return;
    const x = Math.max(0, Math.min(f.length, Math.round(frame)));
    if (extend) {
      const anchor = f.sel ? (f.cursor === f.sel.b ? f.sel.b : f.sel.a) : f.cursor;
      f.cursor = anchor;
      f.sel = x === anchor ? null : { a: Math.min(anchor, x), b: Math.max(anchor, x) };
    } else {
      f.sel = null;
      f.cursor = x;
    }
    const v = f.view;
    if (x < v.start) this.setView(x - v.span * 0.1, v.span);
    else if (x > v.start + v.span) this.setView(x - v.span * 0.9, v.span);
    if (this.playing && !extend) { await this.stop(); await this.play(); }
  };
  // the end of the selection the keys move: the one the cursor is not at
  #head(f) { return !f.sel ? f.cursor : f.cursor === f.sel.b ? f.sel.a : f.sel.b; }
  // ← → : a step (a fiftieth of the view, so the zoom sets how fine); `jump` (Alt or Ctrl, as a word in a text): to
  // the next marker, else the end of the sound. A selection without Shift: the cursor to its end on that side.
  nudge = (dir, extend = false, jump = false) => {
    const f = this.file;
    if (!f) return;
    const from = extend ? this.#head(f) : f.sel ? (dir < 0 ? f.sel.a : f.sel.b) : f.cursor;
    if (f.sel && !extend && !jump) return this.moveTo(from);
    const step = Math.max(1, Math.round(f.view.span / 50));
    return this.moveTo(jump ? nextStop(stopsOf(f.markers, f.rate, f.length, f.grid?.beats), from, dir) : from + dir * step, extend);
  };
  // Page Up / Down: the view one screen back or on
  page = (dir) => { const f = this.file; if (f) this.setView(f.view.start + dir * f.view.span, f.view.span); };
  // a stretch selected by its two times (the palette's `select 10 20`), brought in view
  selectRange = (a, b) => {
    const f = this.file;
    if (!f) return;
    const lo = Math.max(0, Math.min(a, b)), hi = Math.min(f.length, Math.max(a, b));
    if (hi - lo < 1) return this.say('Nothing to select there');
    f.sel = { a: lo, b: hi };
    f.cursor = lo;
    const v = f.view;
    if (lo < v.start || hi > v.start + v.span) this.setView(lo - (hi - lo) * 0.1, Math.max(v.span, (hi - lo) * 1.2));
  };

  // the playhead follows what is heard, every frame of the display (engine.heardFrame: the output's latency taken
  // out), inside the range played (a loop wraps)
  #raf = 0;
  #range = null; // [from, to) being played
  #tick = () => {
    this.#raf = 0;
    if (!this.playing) return;
    let x = this.engine.heardFrame();
    const r = this.#range;
    if (x !== null && r) {
      if (x >= r[1]) x = this.loop ? r[0] + ((x - r[0]) % (r[1] - r[0])) : r[1];
      this.follow(Math.max(r[0], Math.round(x)));
    }
    this.#raf = requestAnimationFrame(this.#tick);
  };

  // the playhead moving: the view turns the page when it reaches the right edge
  follow(frame) {
    this.playhead = frame;
    const f = this.file;
    if (f && (frame > f.view.start + f.view.span || frame < f.view.start)) this.setView(frame, f.view.span);
  }

  // ---- playback ----

  togglePlay = async () => (this.playing ? this.stop() : this.play());

  play = async () => {
    const f = this.file;
    if (!f || !f.length || this.recording) return;
    const from = f.sel ? f.sel.a : f.cursor >= f.length ? 0 : f.cursor;
    const to = f.sel ? f.sel.b : f.length;
    this.playhead = from;
    this.#range = [from, to];
    this.playing = true;
    await this.guard(() => this.engine.play(f.pid, f.rate, from, to, this.loop));
  };

  // the loop on or off, taken at once by what is playing
  toggleLoop = () => {
    this.loop = !this.loop;
    if (this.playing) this.engine.call('setLoop', [this.loop]);
  };

  // compare: hear and see the sound before the effects (which -2, while B is held) or with one effect alone
  // (`which` its operation), and back (-1). It ends by itself with any change of the processing.
  setMonitor = async (which) => {
    const f = this.file;
    if (!f || which === this.monitor) return;
    this.monitor = which;
    await this.#panelRun(() => this.guard(async () => this.refresh(await this.engine.call('setMonitor', [f.pid, which]))));
  };
  soloEffect = (k) => this.setMonitor(this.monitor === k ? -1 : k);
  // what the comparison makes heard, in words (null: the sound as processed)
  get monitorLabel() {
    if (this.monitor === -2) return 'Before: no effect';
    if (this.monitor < 0) return null;
    const op = this.file?.ops?.[this.monitor];
    return `Solo: ${this.effects.find((e) => e.id === op?.effect)?.name ?? 'effect'}`;
  }

  stop = async () => {
    if (!this.playing) return;
    this.playing = false;
    await this.engine.stop();
  };

  // ---- recording ----

  toggleRecord = async () => {
    if (this.recording) return this.stopRecord();
    await this.stop();
    if (!this.started) await this.start();
    await this.guard(async () => {
      // a recording is a sound of its own: at the rate of the one shown when that is an audio rate (the output is
      // there already), else at 48 kHz (a recording at the 250 Hz of a data file would be none)
      const r = this.file?.rate;
      if (r >= 44100 && r <= 192000) await this.engine.ensureRate(r); else if (r) await this.engine.ensureRate(48000); else await this.engine.context();
      const state = { label: '', peaks: [], frames: 0, peak: 0, rate: this.engine.ctx.sampleRate };
      const system = this.recordSource === 'system' && CAN_RECORD_SYSTEM;
      this.#rec = await this.engine.record((b) => {
        state.peaks.push(b.peak);
        state.frames += b.chans[0].length;
        state.peak = b.peak;
        this.recording = { ...state, peaks: state.peaks };
      }, { source: system ? 'system' : 'mic', device: this.recordDevice, onend: () => this.recording && this.stopRecord() });
      state.label = this.#rec.label;
      this.recording = state;
    });
  };

  async stopRecord() {
    const rec = this.#rec;
    this.#rec = null;
    if (!rec) { this.recording = null; return; }
    const { rate, chans } = await rec.stop();
    this.recording = null;
    if (!chans[0].length) return;
    // always a new sound, never added to the one shown: Recording N, N past every one there is
    await this.guard(async () => {
      const info = await this.engine.call('openPcm', [rate, chans], chans.map((c) => c.buffer));
      const n = Math.max(0, ...this.files.map((x) => +(/^Recording (\d+)$/.exec(x.name)?.[1] ?? 0))) + 1;
      this.addFile(`Recording ${n}`, info);
    });
  }

  // ---- sounds from a formula (generator.js) ----

  // the formula panel's state: the code typed, the code the sound was made from (`applied`: as in an editor, the
  // typing changes nothing until Apply), what its last run said, and the sound it makes (its project's pid; null
  // while it has made none yet). A change not applied is kept per sound while another one is shown.
  formula = $state(null);
  #drafts = new Map(); // pid → code typed, not applied
  #formulaOf = (code, target, name = null) => ({ code: (target != null && this.#drafts.get(target)) || code, applied: target != null ? code : null, target, name, error: null, line: 0, note: '' });
  get formulaDirty() { return !!this.formula && this.formula.code !== this.formula.applied; }

  // opens the formula of the sound in the view if it was made from one (unless `fresh`), else a new one (from `start`,
  // a formula of generator.js's list, or its first): the panel on the right shows it, and the sound is made at once.
  // `example`: one of the synthetic data opened as it is (openExample): named as it is, the panel left on its tab
  openFormula = async (start = null, fresh = false, example = false) => {
    const f = this.file;
    this.#keepDraft();
    if (!start && !fresh && f?.gen != null) {
      this.formula = this.#formulaOf(f.gen, f.pid);
      this.stage = 'source';
      return;
    }
    const g = start ?? DEFAULT_FORMULA;
    this.formula = { ...this.#formulaOf(g.code, null, g.name), example: example ? g.name : null, named: !!g.named };
    if (!example) this.stage = 'source';
    await this.runFormula(); // a new sound: made at once
  };

  // the code typed: kept, not run (Apply runs it)
  editFormula = (code) => { if (this.formula) this.formula.code = code; };
  // the code back to the one the sound was made from
  revertFormula = () => { const g = this.formula; if (g?.applied != null) { g.code = g.applied; g.error = null; g.line = 0; } };
  // the formula shown is left (another sound's shown): its change not applied is kept for when it comes back
  #keepDraft() {
    const g = this.formula;
    if (g?.target == null) return;
    if (g.code !== g.applied) this.#drafts.set(g.target, g.code); else this.#drafts.delete(g.target);
  }

  // the code of the panel run now (Apply): a new sound the first time, then that sound's audio replaced (its effects
  // applied again, in order; its edits, which hold audio of the old one, dropped). An error leaves the sound as it was.
  runFormula = async () => {
    const g = this.formula;
    if (!g) return;
    if (!this.started) await this.start();
    if (!this.started) return;
    const code = g.code;
    g.busy = true;
    g.t0 = performance.now();
    const r = await generate(code);
    if (r.cancelled || this.formula !== g || g.code !== code) return;
    g.busy = false;
    if (r.error) { g.error = r.error; g.line = r.line; return; }
    g.error = null;
    g.line = 0;
    g.applied = code;
    if (g.target != null) this.#drafts.delete(g.target);
    const secs = r.chans[0].length / r.rate;
    g.note = `${secs < 10 ? +secs.toFixed(3) : secs.toFixed(1)} s · ${r.rate / 1000} kHz · ${r.chans.length === 1 ? 'mono' : r.chans.length === 2 ? 'stereo' : `${r.chans.length} channels`} · ${Math.max(1, Math.round(r.ms))} ms`
      + (r.peak > 1 ? ` · peaks at ${r.peak.toFixed(2)} (+${(20 * Math.log10(r.peak)).toFixed(1)} dB): it clips when exported` : '');
    await this.guard(async () => {
      const i = this.files.findIndex((f) => f.pid === g.target);
      if (i < 0) {
        const info = await this.engine.call('openPcm', [r.rate, r.chans], r.chans.map((c) => c.buffer));
        const n = this.files.filter((x) => x.gen != null).length + 1;
        g.target = info.pid;
        this.addFile(g.example ?? ((g.name && n === 1) || g.named ? g.name : `${g.name ?? 'Code'} ${n}`), info, g.example, code); // named: a project's sound keeps its name
      } else {
        await this.#replaceSound(i, r, code);
      }
    });
  };

  async #replaceSound(i, r, code) {
    const old = this.files[i];
    const here = i === this.cur, wasPlaying = here && this.playing;
    if (here) { await this.stop(); await this.setMonitor(-1); }
    let info = await this.engine.call('openPcm', [r.rate, r.chans], r.chans.map((c) => c.buffer));
    const pid = info.pid, k = r.rate / old.rate; // frames of the old sound to the new one's (a new rate)
    let edits = 0;
    for (const op of old.ops ?? []) {
      if (op.op !== 'effect') { edits++; continue; }
      const e = this.effects.find((x) => x.id === op.effect);
      if (!e) continue;
      const a = Math.min(Math.round(op.start * k), info.length - 1), b = Math.min(Math.round(op.end * k), info.length);
      if (b <= a) continue;
      const v = e.params.map((q) => op.params?.[q.id] ?? q.default);
      info = await this.engine.call('effect', [pid, a, b, op.effect, v]);
      if (op.on === false) info = await this.engine.call('setEffect', [pid, info.ops.length - 1, a, b, false, v, false]);
    }
    await this.engine.call('close', [old.pid]);
    const clampSel = (x) => (x ? { a: Math.min(Math.round(x.a * k), info.length), b: Math.min(Math.round(x.b * k), info.length) } : null);
    const sel = clampSel(old.sel);
    const span = Math.max(MIN_SPAN, Math.min(Math.round(old.view.span * k), info.length));
    this.files[i] = {
      ...info, pid, name: old.name, example: null, gen: code, saved: old.saved === old.edits ? info.edits : -1,
      view: { span, start: Math.max(0, Math.min(Math.round(old.view.start * k), info.length - span)) },
      sel: sel && sel.b - sel.a >= 1 ? sel : null, cursor: Math.min(Math.round(old.cursor * k), info.length),
      amp: old.amp ?? 1, band: old.band ?? null, unit: old.unit ?? '', scale: old.scale ?? 1, data: !!old.data, markers: old.markers ?? [],
    };
    if (this.formula?.target === old.pid) this.formula.target = pid;
    if (edits && this.formula) this.formula.note += ` · ${edits} edit${edits > 1 ? 's' : ''} (cut, paste…) dropped: they held the old audio`;
    if (here) {
      this.#lastK = null;
      this.engine.prepare(info.rate);
      this.version++;
      if (wasPlaying) await this.play();
    }
  }

  // A view as an image (figure.js): 'wave' (the waveform) or 'view' (the representation shown under it). Given at
  // once (the image itself a promise), so the clipboard is written within the click that asked. Throws when nothing
  // is drawn.
  #figure(which) {
    const f = this.file, r = which === 'view' ? this.activeRep : null;
    const src = which === 'wave' ? document.querySelector('.wavewrap canvas')
      : r?.kind === 'spectrum' || r?.kind === 'cepstrum' ? document.querySelector('.reps .spec canvas') : document.querySelector('.reps .wave canvas');
    if (!src || (which === 'view' && !r)) throw new Error('Nothing drawn yet');
    const v = f.view;
    const span = `${fmtTime(v.start, f.rate)} – ${fmtTime(Math.min(f.length, v.start + v.span), f.rate)}`;
    const what = which === 'wave' ? `Waveform · ${span} · amplitude${f.unit ? ` in ${f.unit}` : ': 1 = full scale'}`
      : r.kind === 'spectrum' ? `Spectrum of ${spectrumScopes(f, r).map((x) => x.name).join(', ')} · ${repSummary(r, f.rate, f.channels)} · ${dbRef(f)}${r.density ? '/Hz' : ''}`
      : r.kind === 'cepstrum' ? `Cepstrum of ${spectrumScopes(f, r).map((x) => x.name).join(', ')} · ${repSummary(r, f.rate, f.channels)} · quefrency in ms`
        : `${repName(r)} · ${repSummary(r, f.rate, f.channels)} · ${span}${r.kind === 'tf' && !isRoll(r) ? ` · ${dbRef(f)}` : ''}`;
    const blob = figure(src, {
      title: f.name, subtitle: what, plot: +src.dataset.plot || src.width,
      time: which === 'view' && r?.kind !== 'spectrum' && r?.kind !== 'cepstrum' ? { start: v.start, span: v.span, rate: f.rate } : null,
      cbar: r?.kind === 'tf' && !isRoll(r) ? { map: r.cmap, floor: r.floorDb, top: r.topDb, unit: dbRef(f) } : null, // a piano roll keeps its keyboard
    });
    return { blob, name: `${f.name} - ${which === 'wave' ? 'waveform' : repName(r).toLowerCase()}.png`.replace(/[^\p{L}\p{N} ._-]/gu, '') };
  }

  // saved as a file
  exportImage = async (which = 'view') => {
    if (!this.file) return;
    await this.guard(async () => {
      const fig = this.#figure(which);
      download(await fig.blob, fig.name, 'image/png');
      this.say(`Saved ${fig.name}`);
    });
  };

  // on the clipboard, to paste in a slide or a document (the same figure as the file)
  copyImage = async (which = 'view') => {
    if (!this.file) return;
    await this.guard(async () => {
      if (typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) throw new Error('This browser cannot copy an image: save it as a file instead');
      const fig = this.#figure(which);
      try { await navigator.clipboard.write([new ClipboardItem({ 'image/png': fig.blob })]); }
      catch (e) { throw new Error(e?.name === 'NotAllowedError' ? 'The browser did not allow the copy: save the image as a file instead' : e.message); }
      this.say('Image copied: paste it where you want');
    });
  };

  // the link of a sound made from code, in the clipboard: the page opens on its project — the code as typed, the
  // effects, the markers and the views (projectdoc.js; the edits, which hold audio, are not in it)
  copyFormulaLink = async () => {
    const g = this.formula;
    if (!g) return;
    await this.guard(async () => {
      const made = this.file?.pid === g.target, doc = made ? JSON.parse(await this.codeText()) : { ops: [], ...viewsDoc($state.snapshot(this.reps), this.repActive) };
      const url = await projectLink({ ...doc, formula: g.code, ops: doc.ops.filter((op) => op.op === 'effect') });
      await navigator.clipboard.writeText(url);
      this.say(url.length > 2000 ? 'Link copied (long: some apps may cut it)' : 'Link copied: it opens this sound with its effects, markers and views');
    });
  };

  // ---- edits ----

  needSel() {
    const f = this.file;
    if (!f?.sel) { this.say('Select a range first (drag on the waveform)'); return null; }
    return f.sel;
  }

  edit = async (op) => {
    const f = this.file;
    if (!f || this.#busy) return;
    const sel = op === 'paste' ? (f.sel ?? { a: f.cursor, b: f.cursor }) : this.needSel();
    if (!sel) return;
    await this.stop();
    this.#lastK = null;
    this.#busy = true;
    await this.guard(async () => {
      const before = f.length;
      const info = await this.engine.call('edit', [f.pid, op, sel.a, sel.b]);
      if (op === 'copy') { Object.assign(f, info); this.say('Copied'); return; }
      this.refresh(info);
      if (op === 'paste') { const n = info.length - before + (sel.b - sel.a); f.sel = n > 0 ? { a: sel.a, b: sel.a + n } : null; f.cursor = sel.a; }
      else if (op === 'trim') { f.sel = null; f.cursor = 0; this.fit(); }
      else { f.sel = null; f.cursor = sel.a; }
    });
    this.#busy = false;
  };

  // the range an effect applies to: the selection, else the whole file
  effectRange() {
    const f = this.file;
    return f.sel ? [f.sel.a, f.sel.b] : [0, f.length];
  }

  openPalette = (scope = null) => { this.palette = { query: '', scope }; };

  // ---- the synthetic data (generator.js's list, in the sidebar) ----

  // one of them: shown if it is open already, else made from its code like any sound from code (its code is in the
  // Source tab; changed and applied, the sound is no longer the one of the list)
  openExample = async (g) => {
    const i = this.files.findIndex((f) => f.example === g.name);
    if (i >= 0) return this.select(i);
    await this.openFormula(g, true, true);
  };

  // ---- the representations (View) ----

  addRep = (type) => {
    const r = newRep(type);
    this.reps.push(r);
    this.repOpen = r.id;
    this.repActive = r.id;
    this.stage = 'view';
  };
  removeRep = (id) => {
    this.reps = this.reps.filter((r) => r.id !== id);
    if (this.repOpen === id) this.repOpen = null;
    if (this.repActive === id) this.repActive = this.reps[0]?.id ?? null;
  };
  moveRep = (id, d) => {
    const i = this.reps.findIndex((r) => r.id === id), j = i + d;
    if (i < 0 || j < 0 || j >= this.reps.length) return;
    const list = [...this.reps];
    [list[i], list[j]] = [list[j], list[i]];
    this.reps = list;
  };
  // a representation put at position `to` of the list (a tab dragged)
  moveRepTo = (id, to) => {
    const i = this.reps.findIndex((r) => r.id === id);
    if (i < 0 || to === i) return;
    this.repActive = this.activeRep?.id ?? null; // the one shown stays shown wherever it goes
    const list = [...this.reps], [r] = list.splice(i, 1);
    list.splice(Math.max(0, Math.min(list.length, to)), 0, r);
    this.reps = list;
  };
  resetRep = (id) => { const r = this.reps.find((x) => x.id === id); if (r) Object.assign(r, defaultsOf(r)); };
  toggleRep = (id) => {
    this.repOpen = this.repOpen === id ? null : id;
    if (this.repOpen) this.repActive = id; // its settings open: it is shown
  };
  // a tab of the middle picked: it is shown, its settings unfolded in the views' panel
  showRep = (id) => { this.repActive = id; this.repOpen = id; };
  // the representation shown in the middle (the first when none was picked, or it was removed)
  // how much faster than taken the sound is heard (1: as taken; data far from the audio rates: not 1)
  get speed() { return this.ctxRate && this.file ? this.ctxRate / this.file.rate : 1; }
  get activeRep() { return this.reps.find((r) => r.id === this.repActive) ?? this.reps[0] ?? null; }

  // ---- the processing stack ----

  // one more effect at the end of the stack, on the selection, else the whole file; its card opens. Its settings
  // start where they were left the last time it was used; `set` ({ id: value }: the values typed in the palette)
  // goes over them.
  addEffect = async (e, set = null) => {
    const f = this.file;
    if (!f) return;
    const kept = remembered(`oaeditor.fx.${e.id}`, null);
    const values = e.params.map((p, i) => set?.[p.id] ?? (Array.isArray(kept) && Number.isFinite(kept[i]) ? kept[i] : p.default));
    const [a, b] = this.effectRange();
    await this.#panelRun(() => this.guard(async () => {
      this.refresh(await this.engine.call('effect', [f.pid, a, b, e.id, values])); // heard at once if playing
      const k = f.ops.length - 1;
      this.expanded = [...this.expanded, k];
      this.#lastK = k; // adjusting it right after adding it is the same step
      this.stage = 'process';
      if (set) remember(`oaeditor.fx.${e.id}`, values);
      this.#used(e.id);
    }));
  };

  // the effects used last, latest first (their ids, five at most): the palette lists them first, and `.` does the
  // latest again
  recentFx = $state(remembered('oaeditor.fx.recent', []));
  #used(id) {
    this.recentFx = [id, ...this.recentFx.filter((x) => x !== id)].slice(0, 5);
    remember('oaeditor.fx.recent', this.recentFx);
  }
  // the effect used last, as it was left ({ e, text: 'Gain −3 dB' }); null when none was
  get lastEffect() {
    const e = this.effects.find((x) => x.id === this.recentFx[0]);
    if (!e) return null;
    const kept = remembered(`oaeditor.fx.${e.id}`, null);
    const params = Object.fromEntries(e.params.map((p, i) => [p.id, Array.isArray(kept) && Number.isFinite(kept[i]) ? kept[i] : p.default]));
    return { e, text: [e.name, summary({ op: 'effect', params }, { effect: e }, this.file?.rate ?? 48000, this.unit, true)].filter(Boolean).join(' ') };
  }
  // the last effect again, with the settings it was left at, on the selection (else the whole sound)
  repeatEffect = () => {
    const last = this.lastEffect;
    if (!last) return this.say('No effect used yet');
    return this.addEffect(last.e);
  };

  // The effects of another open sound (`from`: its place in the list), added to this one in their order, as settings
  // copied from one photo to another: one made on the whole sound covers this one whole, one made on a part keeps
  // its times (left out when it is past the end); the edits (cut, paste…) are not copied.
  copyEffects = async (from) => {
    const f = this.file, src = this.files[from];
    if (!f || !src || src === f) return;
    const k = f.rate / src.rate;
    let n = 0, left = 0;
    await this.#panelRun(() => this.guard(async () => {
      for (const op of $state.snapshot(src.ops) ?? []) {
        const e = op.op === 'effect' && this.effects.find((x) => x.id === op.effect);
        if (!e) continue;
        const whole = op.start === 0 && op.end >= src.length;
        const a = whole ? 0 : Math.min(Math.round(op.start * k), f.length), b = whole ? f.length : Math.min(Math.round(op.end * k), f.length);
        if (b <= a) { left++; continue; }
        const v = e.params.map((q) => op.params?.[q.id] ?? q.default);
        this.refresh(await this.engine.call('effect', [f.pid, a, b, op.effect, v]));
        if (op.on === false) this.refresh(await this.engine.call('setEffect', [f.pid, f.ops.length - 1, a, b, false, v, false]));
        n++;
      }
      this.#lastK = null;
      this.stage = 'process';
      this.say(n ? `${n} effect${n > 1 ? 's' : ''} of ${src.name} added${left ? ` · ${left} past the end left out` : ''}` : `No effect of ${src.name} fits this sound`);
    }));
  };

  toggleCard = (k) => {
    this.expanded = this.expanded.includes(k) ? this.expanded.filter((x) => x !== k) : [...this.expanded, k];
  };

  // a change of the processing, already shown, done again in the engine: now, or when `live` (a slider or a handle
  // still moving) at its last position after a short pause. `key` names what changes: the changes of one thing in a
  // row are one undo step, until `last` ends the run. Playback goes on, the change heard at once (the worker
  // renders again from where the ear is), unless the change moves the sound in time (`stops`: the crop).
  #change(key, live, apply, last = false, stops = false) {
    const f = this.file;
    clearTimeout(this.#previewTimer);
    const run = () => this.#panelRun(() => this.guard(async () => {
      if (this.file !== f) return;
      if (stops) await this.stop();
      await apply(f, this.#lastK !== key);
      this.#lastK = last ? null : key;
    }));
    if (live) this.#previewTimer = setTimeout(run, 35);
    else run();
  }

  // a change of effect `k` (range a / b, on, or one value), shown at once and done again live; the changes of one
  // effect in a row are one undo step
  changeEffect = (k, patch) => {
    const op = this.file?.ops?.[k];
    const e = op?.op === 'effect' && this.effects.find((x) => x.id === op.effect);
    if (!e) return;
    if ('a' in patch) op.start = patch.a;
    if ('b' in patch) op.end = patch.b;
    // the whole sound where the effect is done, whatever its length there (an effect before it may shorten it)
    if (patch.whole) { op.start = 0; op.end = 2 ** 31 - 1; }
    if ('on' in patch) op.on = patch.on;
    if (patch.param) op.params = { ...op.params, [patch.param]: patch.value };
    if (patch.params) op.params = { ...op.params, ...patch.params };
    if (patch.defaults) op.params = Object.fromEntries(e.params.map((q) => [q.id, q.default]));
    this.#change(k, !!patch.param, async (f, checkpoint) => {
      const cur = f.ops?.[k];
      if (!cur) return;
      const values = e.params.map((q) => cur.params?.[q.id] ?? q.default);
      this.refresh(await this.engine.call('setEffect', [f.pid, k, cur.start, cur.end, cur.on !== false, values, checkpoint]));
      remember(`oaeditor.fx.${e.id}`, values);
      if (this.recentFx[0] !== e.id) this.#used(e.id);
    });
  };

  // ---- spectral editing: the lasso of the time-frequency views ----
  // `lasso` arms the tool (S); a shape drawn becomes `shape` ({ pts: [[seconds, Hz]…] }, at most SHAPE_VERTICES),
  // then a Spectral edit effect over its time span (± a frame's margin): attenuated or isolated, its gain set in
  // its card. The shapes of the stack are drawn on the views.
  lasso = $state(false);
  shape = $state(null);
  spectralShapes() {
    return (this.file?.ops ?? []).flatMap((op, k) => {
      if (op.op !== 'effect' || op.effect !== 'spectral' || op.on === false) return [];
      const p = op.params ?? {}, n = Math.round(p.n ?? 0);
      const pts = Array.from({ length: n }, (_, i) => [p[`t${i + 1}`] ?? 0, p[`f${i + 1}`] ?? 0]);
      return n >= 3 ? [{ k, pts, mode: Math.round(p.mode ?? 0), gain: p.gain ?? -30 }] : [];
    });
  }
  applyShape = async (mode) => {
    const f = this.file, sh = this.shape;
    const e = this.effects.find((x) => x.id === 'spectral');
    if (!f || !sh || !e) return;
    this.shape = null;
    const ts = sh.pts.map((p) => p[0]);
    const margin = 4096; // a frame on each side: the STFT gives the sound back exactly there
    const a = Math.max(0, Math.floor(Math.min(...ts) * f.rate) - margin), b = Math.min(f.length, Math.ceil(Math.max(...ts) * f.rate) + margin);
    const given = { mode, gain: mode ? -60 : -30, n: sh.pts.length };
    sh.pts.forEach(([t, hz], i) => { given[`t${i + 1}`] = +t.toFixed(5); given[`f${i + 1}`] = +hz.toFixed(2); });
    const values = e.params.map((p) => given[p.id] ?? p.default);
    await this.#panelRun(() => this.guard(async () => {
      this.refresh(await this.engine.call('effect', [f.pid, a, b, e.id, values]));
      const k = f.ops.length - 1;
      this.expanded = [...this.expanded, k];
      this.#lastK = k;
    }));
    this.say(mode ? 'Shape isolated: the rest turned down 60 dB around it (its card sets how much)' : 'Shape turned down 30 dB (its card sets how much)');
  };

  // ---- the denoiser's noise sample ----
  // The noise is learnt from interval markers (up to four): Learn noise makes the selection one (Noise 1…) and gives
  // it to the last Denoise of the stack (or to a new one on the whole sound); the Denoise card picks among the
  // intervals. The effect keeps their times in its hidden parameters s1/e1 … s4/e4 (−1: unused); an interval moved
  // carries its copies (moveMarker); one removed leaves its times in the effect (said in the card).
  noiseRegions(op) {
    if (op?.op !== 'effect' || op.effect !== 'denoise') return [];
    return [1, 2, 3, 4].map((i) => [op.params?.[`s${i}`] ?? -1, op.params?.[`e${i}`] ?? -1, i]).filter(([a, b]) => a >= 0 && b > a);
  }
  learnNoise = async () => {
    const f = this.file;
    if (!f?.sel) return;
    // the selection as an interval marker (named Noise …), unless one is already there: the effect takes it
    const a = +(f.sel.a / f.rate).toFixed(6), b = +(f.sel.b / f.rate).toFixed(6);
    const m = this.rangeOf(a, b) ?? this.addMarker('range', a, `Noise ${(f.markers ?? []).filter((x) => x.kind === 'range' && /^Noise \d+$/.test(x.name)).length + 1}`, b);
    if (m) await this.useNoiseRange(m);
  };
  // an interval marker as the noise sample of the last Denoise (a new one on the whole sound if there is none; up to
  // four parts, a fifth replacing the oldest)
  useNoiseRange = async (m, k = null) => {
    const f = this.file;
    if (!f || m?.kind !== 'range') return;
    const a = +m.at.toFixed(6), b = +m.to.toFixed(6);
    k ??= f.ops.map((o, i) => (o.op === 'effect' && o.effect === 'denoise' ? i : -1)).filter((i) => i >= 0).pop();
    if (k === undefined) {
      const e = this.effects.find((x) => x.id === 'denoise');
      if (!e) return;
      const values = e.params.map((p) => ({ noise: 2, s1: a, e1: b }[p.id] ?? p.default));
      await this.#panelRun(() => this.guard(async () => {
        this.refresh(await this.engine.call('effect', [f.pid, 0, f.length, e.id, values]));
        const kk = f.ops.length - 1;
        this.expanded = [...this.expanded, kk];
        this.#lastK = null;
        this.stage = 'process';
      }));
      this.say(`Denoise added on the whole sound, its noise learnt from ${m.name}`);
      return;
    }
    const used = this.noiseRegions(f.ops[k]);
    if (used.some(([ra, rb]) => sameSpan(ra, rb, a, b))) return this.say(`${m.name} is already its noise sample`);
    const free = [1, 2, 3, 4].find((i) => !used.some((r) => r[2] === i)) ?? used[0][2]; // full: the oldest goes
    this.changeEffect(k, { params: { noise: 2, [`s${free}`]: a, [`e${free}`]: b } });
    if (!this.expanded.includes(k)) this.expanded = [...this.expanded, k];
    this.stage = 'process';
    this.say(`Noise learnt from ${m.name}${used.length >= 4 ? ' (in place of the oldest part)' : ''}`);
  };
  forgetNoise = (k, i) => this.changeEffect(k, { params: { [`s${i}`]: -1, [`e${i}`]: -1 } });

  // the part of the file as opened that the processing starts from, [a, b) in its frames: one undo step. Set by a
  // command only (Crop to the selection, a bound typed in the card, the whole file again), never by a drag on the
  // view; the view then shows what is kept.
  // `keep` (a flag dragged on the waveform): the view stays where it is on the file, instead of showing what is kept
  setCrop = (a, b, keep = false) => {
    const f = this.file;
    if (!f || !(a < b)) return;
    const e = this.extent(f), at = (f.crop?.[0] ?? 0) + f.view.start * e.k, span = f.view.span * e.k; // the view, in the file's frames
    f.crop = [a, b];
    this.#change('crop', false, async (f, checkpoint) => {
      this.refresh(await this.engine.call('setCrop', [f.pid, f.crop[0], f.crop[1], checkpoint]));
      const k = this.extent(f).k;
      if (keep) this.setView((at - f.crop[0]) / k, span / k);
      else this.setView(0, f.length);
      f.sel = null;
      f.cursor = 0;
    }, true, true);
  };
  // Crop from Add effect or the palette: to the selection (the card is the first of the Effects, always there)
  addCrop = () => {
    const f = this.file;
    if (!f || f.gen != null) return;
    this.stage = 'process';
    if (f.sel) this.cropToSelection();
  };
  // the crop brought to the selection (its frames on the sound as it is, from the crop's start)
  cropToSelection = () => {
    const f = this.file;
    if (!f?.sel) return;
    const a0 = f.crop?.[0] ?? 0, { k } = this.extent(f);
    this.setCrop(Math.round(a0 + f.sel.a * k), Math.round(a0 + f.sel.b * k));
  };
  uncrop = () => { const f = this.file; if (f) this.setCrop(0, f.full ?? f.length); };

  // an operation taken out of the stack; the ones after it are done again at their positions
  removeOp = async (k) => {
    const f = this.file;
    if (!f) return;
    clearTimeout(this.#previewTimer);
    await this.#panelRun(() => this.guard(async () => {
      await this.#keepPlaying(f, async () => this.refresh(await this.engine.call('removeOp', [f.pid, k])));
      this.expanded = this.expanded.filter((x) => x !== k).map((x) => (x > k ? x - 1 : x));
      this.#lastK = null;
    }));
  };

  undo = async () => {
    const f = this.file;
    if (!f?.canUndo) return;
    clearTimeout(this.#previewTimer);
    await this.#panelRun(() => {});
    this.#lastK = null;
    await this.guard(() => this.#keepPlaying(f, async () => this.refresh(await this.engine.call('undo', [f.pid]))));
  };

  // an operation that may or may not move the sound in time (undo, redo, removing an operation): playback goes on,
  // the change heard at once, unless the length changed (a cut undone, an insertion…): then it stops
  async #keepPlaying(f, run) {
    const before = f.length;
    await run();
    if (this.playing && f.length !== before) await this.stop();
  }

  redo = async () => {
    const f = this.file;
    if (!f?.canRedo) return;
    this.#lastK = null;
    await this.guard(() => this.#keepPlaying(f, async () => this.refresh(await this.engine.call('redo', [f.pid]))));
  };

  // back to the file as opened (or last exported): undo step by step (Redo brings the edits back)
  revert = async () => {
    const f = this.file;
    if (!f) return;
    await this.stop();
    await this.guard(async () => {
      while (f.edits > f.saved && f.canUndo) this.refresh(await this.engine.call('undo', [f.pid]));
    });
  };

  selectAll = () => { const f = this.file; if (f?.length) f.sel = { a: 0, b: f.length }; };

  // a band filter (effect k: band pass or band stop) set to a band marker's edges: its centre their geometric mean,
  // its width their ratio in octaves (one undo step)
  fitBand = (k, m) => {
    const op = this.file?.ops?.[k], e = op && this.effects.find((x) => x.id === op.effect);
    if (!e || !(m?.kind === 'band' && m.to > m.at && m.at > 0)) return;
    const within = (id, v) => { const q = e.params.find((x) => x.id === id); return Math.min(q.max, Math.max(q.min, v)); };
    this.changeEffect(k, { params: { freq: +within('freq', Math.sqrt(m.at * m.to)).toFixed(2), width: +within('width', Math.log2(m.to / m.at)).toFixed(3) } });
  };

  // ---- sample rate ----

  // the sound as processed (its effects rendered), at another rate, as a new sound beside it: the original and its
  // edits stay as they are. Its markers come along (they are in seconds and hertz); those above its Nyquist are left.
  resample = async (to) => {
    const f = this.file;
    to = Math.round(to);
    if (!f || !(to >= 1000 && to <= 768000) || to === f.rate) return;
    await this.guard(async () => {
      const info = await this.engine.call('resample', [f.pid, to]);
      this.addFile(`${f.name} ${fmtRate(to, true)}`, info, null, null, { unit: f.unit, scale: f.scale, data: f.data, markers: markersAtRate(f.markers, to), from: f.name });
      this.say(`Resampled to ${fmtRate(to)}: a new sound, with its effects in it (the original is unchanged)`);
    });
  };

  // ---- export ----

  exportWav = async (bits = 24) => {
    const f = this.file;
    if (!f) return;
    await this.guard(async () => {
      const [a, b] = f.sel ? [f.sel.a, f.sel.b] : [0, f.length];
      const bytes = await this.engine.call('exportWav', [f.pid, a, b, bits]);
      download(bytes, `${f.name}${f.sel ? '-selection' : ''}.wav`, 'audio/wav');
      if (!f.sel) f.saved = f.edits;
      this.say(`Exported ${f.name}.wav (${bits === 32 ? '32-bit float' : `${bits}-bit`})`);
    });
  };

  exportOpus = async (bitrate = 128000) => {
    const f = this.file;
    if (!f) return;
    await this.guard(async () => {
      this.say('Encoding Opus…');
      const [a, b] = f.sel ? [f.sel.a, f.sel.b] : [0, f.length];
      const bytes = await this.engine.call('exportOpus', [f.pid, a, b, bitrate]);
      download(bytes, `${f.name}${f.sel ? '-selection' : ''}.opus`, 'audio/ogg');
      if (!f.sel) f.saved = f.edits;
      this.say(`Exported ${f.name}.opus (${bitrate / 1000} kb/s)`);
    });
  };

  // ---- the Code view: the project as JSON ----

  // the open sound's project: the file, its crop and its operations (the engine's recipe)
  codeText = async () => {
    const f = this.file;
    if (!f) return '';
    const r = await this.engine.call('recipe', [f.pid]);
    const doc = { format: r.format, version: r.version, file: f.name, rate: r.rate, channels: r.channels,
      crop: f.crop ?? [0, f.full ?? f.length], ops: r.ops, ...(f.gen != null ? { formula: f.gen } : {}),
      ...(f.markers?.length ? { markers: f.markers.map(markerData) } : {}), ...viewsDoc($state.snapshot(this.reps), this.repActive) };
    return JSON.stringify(doc, null, 2);
  };

  // the project as a file (Export → Project): the Code view's JSON — the sound's name, its code when it is made
  // from one, the crop, the operations, the markers, the views. No audio: opened again on its sound (openProject)
  exportProject = async () => {
    const f = this.file;
    if (!f) return;
    await this.guard(async () => {
      const name = `${f.name}.project.json`.replace(/[^\p{L}\p{N} ._-]/gu, '');
      download(await this.codeText(), name, 'application/json');
      this.say(f.gen != null ? `Saved ${name}` : `Saved ${name} (no audio in it: open the sound, then the project)`);
    });
  };

  // a JSON file opened or dropped: a project (it has operations), else markers for the sound shown
  openJson = async (file) => {
    let doc = null;
    try { doc = JSON.parse(await file.text()); } catch { /* said below */ }
    if (isProject(doc)) return this.openProject(doc);
    if (Array.isArray(doc) || Array.isArray(doc?.markers)) return this.file ? this.importMarkers(file) : this.say(`${file.name}: markers, but no sound is open`, 'error');
    this.say(`${file.name}: neither a project nor markers`, 'error');
  };

  // A project's document (a link's, a file's) opened: made from code, its sound is made first, as a new sound; else
  // it is done on the sound shown, which a document holds no audio of. Then the crop, the effects (those of the
  // sound shown replaced; the edits left out: they hold audio), the markers and the views (projectdoc.js fitDoc).
  // `once` (the page's own address, read at each load): a sound already open under that name with that code is
  // shown as it was left, not opened a second time.
  openProject = async (doc, once = false) => {
    if (!this.started) await this.start();
    if (typeof doc.formula === 'string') {
      const name = typeof doc.file === 'string' ? doc.file.trim().slice(0, 80) : '';
      const had = once ? this.files.findIndex((f) => f.gen === doc.formula && f.name === (name || 'Shared project')) : -1;
      if (had >= 0) return this.select(had);
      await this.openFormula({ name: name || 'Shared project', code: doc.formula, named: true }, true);
      if (!this.formula || this.formula.error || this.file?.pid !== this.formula.target) return; // the panel says what is wrong with the code
    } else if (!this.file) {
      return this.say(`${doc.file ? `Open ${doc.file} first` : 'Open its sound first'}: a project file holds no audio`, 'error');
    }
    const f = this.file, full = f.full ?? f.length, fit = fitDoc(doc, f.rate, full), crop = fit.doc.crop;
    if (crop[0] !== (f.crop?.[0] ?? 0) || crop[1] !== (f.crop?.[1] ?? full)) { // first: the effects' places are on what it keeps
      try { this.refresh(await this.engine.call('setCrop', [f.pid, crop[0], crop[1], true])); f.crop = crop; } catch (e) { return this.say(e.message, 'error'); }
    }
    const err = await this.applyCode(JSON.stringify(fit.doc), true);
    if (err) return this.say(err, 'error');
    const left = [fit.edits ? `${fit.edits} edit${fit.edits > 1 ? 's' : ''} left out (they hold audio)` : '', fit.past ? `${fit.past} effect${fit.past > 1 ? 's' : ''} past the end left out` : ''].filter(Boolean);
    this.say([doc.formula != null ? 'Project opened' : `Project done on ${f.name}`, ...left].join(' · '));
  };

  // brings the project to a JSON text: '' when done, else what is wrong (nothing changed then); what may change and
  // how: codeplan.js. Then its markers and its formula.
  applyCode = async (text, quiet = false) => {
    const f = this.file;
    if (!f) return 'No sound open';
    let doc;
    try { doc = JSON.parse(text); } catch (e) { return `JSON: ${e.message}`; }
    const plan = planCode(doc, f.ops ?? [], this.effects, f.full ?? f.length);
    if (plan.error) return plan.error;
    const { removed, kept, added, crop } = plan, byId = Object.fromEntries(this.effects.map((e) => [e.id, e]));
    let err = '';
    await this.#panelRun(() => this.guard(async () => {
      try {
        await this.stop();
        for (const k of [...removed].reverse()) this.refresh(await this.engine.call('removeOp', [f.pid, k]));
        // the kept ones are now 0, 1, 2… in order
        for (const [n, op] of kept.entries()) {
          if (op.op !== 'effect') continue;
          const now = f.ops[n], e = byId[op.effect], v = effectValues(e, op), on = op.on !== false, old = effectValues(e, now);
          if (now.start !== op.start || now.end !== op.end || (now.on !== false) !== on || v.some((x, i) => x !== old[i])) {
            this.refresh(await this.engine.call('setEffect', [f.pid, n, op.start, op.end, on, v, true]));
          }
        }
        for (const op of added) {
          const v = effectValues(byId[op.effect], op);
          this.refresh(await this.engine.call('effect', [f.pid, op.start, op.end, op.effect, v]));
          if (op.on === false) this.refresh(await this.engine.call('setEffect', [f.pid, f.ops.length - 1, op.start, op.end, false, v, false]));
        }
        if (crop && (crop[0] !== (f.crop?.[0] ?? 0) || crop[1] !== (f.crop?.[1] ?? f.full ?? f.length))) {
          this.refresh(await this.engine.call('setCrop', [f.pid, crop[0], crop[1], true]));
          f.crop = crop;
        }
        this.expanded = [];
        this.#lastK = null;
      } catch (e) {
        err = e.message ?? String(e);
      }
    }));
    if (!err && Array.isArray(doc.markers)) { f.markers = []; f.markers = this.markersFrom(doc.markers); } else if (!err && doc.markers === undefined && f.markers?.length) f.markers = [];
    if (!err && typeof doc.formula === 'string' && f.gen != null && doc.formula !== f.gen) {
      this.formula = this.#formulaOf(f.gen, f.pid);
      this.formula.code = doc.formula;
      await this.runFormula();
      if (this.formula.error) return `formula: ${this.formula.error}${this.formula.line ? ` (line ${this.formula.line})` : ''}`;
    }
    // the views, when the document says them and they are not those shown already
    const views = !err && viewsFrom(doc.views);
    if (views?.length && JSON.stringify(viewsDoc(views, views[doc.shown]?.id)) !== JSON.stringify(viewsDoc($state.snapshot(this.reps), this.repActive))) {
      this.reps = views;
      this.repActive = (views[doc.shown] ?? views[0]).id;
    }
    if (!err && !quiet) this.say('Applied the code to the project');
    return err;
  };

  exportRecipe = async () => {
    const f = this.file;
    if (!f) return;
    await this.guard(async () => {
      const r = await this.engine.call('recipe', [f.pid]);
      download(JSON.stringify({ ...r, file: f.name }, null, 2), `${f.name}.recipe.json`, 'application/json');
    });
  };
}

export const session = new Session();
