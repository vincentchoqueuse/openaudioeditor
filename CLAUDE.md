# CLAUDE.md — Browser Audio Editor (Rust/WASM + Svelte)

## Vision

A fast, minimal audio editor that runs entirely in the browser. The goal is to replace
Audacity-style desktop tools for everyday editing: open a URL, drop a file, edit, export.

Core principles, in priority order:

1. **Instant** — zero install, usable in under one second, no account, no backend.
2. **Non-destructive** — source audio is never modified; unlimited undo/redo.
3. **Minimal UX** — one screen, keyboard-first, one Menu button instead of a menu bar.
   Settings open in a side panel.
4. **Local by design** — audio never leaves the user's machine. Smart features (silence
   removal, pitch detection) run locally in WASM.
5. **See the sound** — time, frequency and time-frequency views (spectrum, spectrogram,
   wavelets…) are first-class, not hidden in a menu. This is a key difference from
   Audacity.

When a decision trades simplicity against features, choose simplicity.

## Reference project: OASynth

The web part copies the **solution** of OASynth by the same author, not only its look:
https://github.com/vincentchoqueuse/openaudiosynth (`web/`, `web/ui/`, `justfile`,
`.github/workflows/pages.yml`). It covers:

- the stack and tooling;
- how the WASM is loaded (no glue code, compiled once, sent to the audio thread);
- the layout, component set, CSS tokens and interaction rules;
- deployment.

When something is not specified here, do it the way OASynth does, adapted to audio
editing. Never copy its synth-specific parts.

## Tech stack (same as OASynth)

| Layer        | Choice                                                                   |
|--------------|--------------------------------------------------------------------------|
| Audio engine | Rust → `wasm32-unknown-unknown`, **raw C ABI exports** (`w_*`), no wasm-bindgen, no JS glue |
| UI           | Svelte 5 (runes) + **plain JavaScript** (ES modules, no TypeScript) + Vite |
| State        | classes using runes in `*.svelte.js`, exported as singletons             |
| Styles       | one `app.css`: theme tokens + every shared style; no CSS framework       |
| Audio        | Web Audio: `AudioWorklet` for playback/recording, `AnalyserNode` for meters |
| Tooling      | `just` (task runner), npm (`package-lock.json`)                          |
| Tests        | `cargo test` for the engine; `node web/test_*.mjs` smoke tests on the real `.wasm` |
| Hosting      | GitHub Pages, deployed by GitHub Actions on every push to `main`; a service worker makes the page work offline and installable |

Runtime dependencies: as close to zero as possible (OASynth ships Svelte and little else).
No `SharedArrayBuffer`, no COOP/COEP headers, so GitHub Pages works as is.

## Repository layout

```
/
├── CLAUDE.md
├── justfile
├── Cargo.toml                  # workspace: engine, analysis, tfr; release = lto, panic abort
├── engine/                     # Rust crate "editor" → editor.wasm (uses tfr for its FFTs)
│   └── src/
│       ├── lib.rs              # the w_* C ABI ONLY (thin wrappers, no logic)
│       ├── project.rs          # Engine: sources pool, projects, clipboard, edits, render, recipe
│       ├── ops.rs              # one operation of the processing list (what it does, how to redo it)
│       ├── timeline.rs         # edit list (segments referencing sources)
│       ├── history.rs          # undo/redo snapshots (timeline + operations)
│       ├── store.rs            # a project written down and brought back (what the browser keeps for the next visit)
│       ├── peaks.rs            # min/max peak pyramid for waveform display
│       ├── effects.rs          # THE CATALOG: every processing, its parameters, `apply`
│       ├── json.rs             # minimal JSON writer (catalog, info, recipe)
│       ├── dsp/                # gain.rs, fade.rs, normalize.rs, resample.rs, decimate.rs (one sample kept in m, unfiltered), silence.rs (the silences found and shortened)…
│       │   └── design/         # filter design (IIR, FIR, minimum orders, SOS, zero-phase): Filter effect
│       ├── decode/wav.rs       # native WAV import (PCM 8/16/24/32, float 32/64, extensible)
│       └── encode/             # wav.rs (TPDF dither), ogg.rs (Ogg Opus muxer, RFC 7845)
├── tfr/                        # THE time-frequency library (pure Rust, no dependency, f64) — see tfr/README.md
│   └── src/
│       ├── stft.rs             # STFT, window-centred convention, derived spectra (t·h, h′, t²·h, t·h′, h″)
│       ├── window.rs           # windows + analytic derivatives, suits_reassignment()
│       ├── reassign.rs         # spectrogram, classical and Levenberg-Marquardt reassignment
│       ├── sst.rs              # synchrosqueezed STFT + exact inverse
│       ├── cwt.rs              # Morlet CWT (per frame, frequency domain) + its synchrosqueezing
│       ├── wvd.rs              # pseudo and smoothed pseudo Wigner-Ville
│       ├── emd.rs              # EMD / EEMD / CEEMDAN, analytic signal, Hilbert-Huang spectrum
│       ├── demod.rs            # one component's amplitude and frequency: analytic signal (a band), Teager-Kaiser (DESA-1)
│       ├── subspace.rs         # MUSIC, root-MUSIC, TLS-ESPRIT, MDL / AIC order, line amplitudes, a sound's lines band by band
│       ├── pitch.rs            # pYIN (librosa's, to the bit) and the notes of its F0 path
│       ├── beat.rs             # tempo and beats: onset strength, tempo by autocorrelation, beats by dynamic programming
│       ├── multipitch.rs       # several notes at once: a sparse harmonic model of the spectrogram, stiff strings
│       ├── linalg.rs           # symmetric eig (Householder + divide and conquer), eigvals (Hessenberg + Francis QR), roots, LU, QR
│       ├── cost.rs             # pre-diagnosis: estimated operations of a tile
│       ├── tile.rs, grid.rs    # any method on a screen grid (linear / log / mel)
│       ├── signals.rs          # fmlin, fmsin, fmconst, amgauss, impulse, noise, string (a struck stiff string)
│       ├── measures.rs         # Rényi entropy
│       └── fft.rs, complex.rs  # radix-2² FFT, real FFT, plans cached (Fft::cached), C64
├── analysis/                   # Rust crate → analysis.wasm: the a_* C ABI over tfr (lazy-loaded)
│   └── src/
│       ├── lib.rs              # a_tile (method, μ, window, axis…), a_spectrum
│       ├── modes.rs            # a_emd, a_emd_work, a_emd_info, a_hht (the empirical modes)
│       ├── inst.rs             # a_inst: a stretch demodulated, per screen column (the Instantaneous view)
│       ├── subspace.rs         # a_subspace (the Spectrum's lines), tile p packing (m + 256 × order code)
│       ├── pitch.rs            # a_pyin: the F0 path and notes of a stretch
│       ├── beat.rs             # a_beats: the tempo and the beats of a stretch
│       ├── notes.rs            # a_notes: the notes of a stretch where several sound together
│       └── spectrum.rs         # Welch-averaged magnitude spectrum
├── web/
│   ├── README.md
│   ├── test_wasm.mjs           # smoke test: the real .wasm under Node, through wasm-api.js
│   ├── test_eq_curve.mjs       # the filters' drawn response (eqcurve.js) against the engine
│   ├── test_dyn_curve.mjs      # the compressor's and limiter's drawn curve (dyncurve.js) against the engine
│   ├── test_generator.mjs      # sounds from a formula: the worker, the synthetic data (the waves' harmonics, the two tones' lines, the AM and FM laws), errors, links
│   ├── test_units.mjs          # levels (dBFS, density), ENBW, quantities; data: tables, NumPy; Hz typed
│   ├── test_markers.mjs        # markers.js: names, colours, words, JSON both ways, intervals, rates, the beats as a grid
│   ├── test_codeplan.mjs       # codeplan.js: changes, removals, additions, crop, every error; projectdoc.js: the views both ways, a document fitted to a sound, a link
│   ├── test_palette.mjs        # palette.js on the real catalog: words and values, an effect's values, times, ranking
│   ├── test_midi.mjs           # midi.js: a file written and read back — tempo, keys, times, order, what is left out
│   ├── test_store.mjs          # store.js on a directory in memory: saved, brought back, shared audio, damage, no room
│   ├── test_sw.mjs             # sw.js on a cache in memory: a build cached whole, served from it, the old one removed; offline.js: a new build offered, or taken by a reload
│   ├── bench_analysis.mjs      # what each analysis costs on the real .wasm, one thread (just analysis-bench)
│   └── ui/                     # Vite + Svelte app
│       ├── vite.config.js      # serves the .wasm from target/ in dev, emits them in the build, fills sw.js with the build's files
│       ├── public/             # served as is (workers and worklets cannot be bundled)
│       │   ├── wasm-api.js         # Editor / Analysis classes over the raw ABIs (shared with Node tests)
│       │   ├── engine-worker.js    # Worker: owns editor.wasm and all PCM, feeds the player, Opus export, plans the analyses
│       │   ├── analysis-worker.js  # Workers (1 to 4): analysis.wasm, the jobs the engine worker hands out
│       │   ├── player-worklet.js   # AudioWorkletProcessor: plays the blocks the worker sends
│       │   ├── recorder-worklet.js # AudioWorkletProcessor: captures raw PCM
│       │   ├── generator-worker.js # Worker: runs a formula's signal(t), apart from the page
│       │   ├── store.js            # the open sounds kept in the browser's own storage (OPFS), used by the engine worker
│       │   ├── sw.js               # service worker: the built site cached whole, so the page opens with no network
│       │   └── manifest.webmanifest, icon.svg, icon-*.png, apple-touch-icon.png   # the page as an installable app
│       └── src/
│           ├── App.svelte      # layout, keyboard, drop
│           ├── app.css         # tokens + shared styles, taken from OASynth's
│           └── lib/            # flat, one file per component or concern:
│               ├── engine.js           # main-thread side: AudioContext, worker RPC, decode, record
│               ├── session.svelte.js   # app state + every action
│               ├── commands.js         # every action once: label, icon, key, run, enabled
│               ├── generator.js        # sounds from a formula: the worker's client, the synthetic data, links
│               ├── units.js            # what the numbers mean: dB references, ENBW, quantities
│               ├── dataimport.js       # tables (CSV, TSV, TXT) and NumPy arrays read as signals
│               ├── figure.js           # a view saved as a PNG figure: title, axes, colour bar
│               ├── markers.js          # the markers as data: kinds, names, words, JSON both ways, rates
│               ├── codeplan.js         # the Code view's JSON checked and planned (what changes)
│               ├── projectdoc.js       # a project as a document: the views as data, fitted to a sound, carried by a link (#p=)
│               ├── palette.js          # what the palette reads in what is typed: words, values, ranking
│               ├── midi.js             # notes written as a Standard MIDI File (the Export menu's Notes)
│               ├── theme.svelte.js, prefs.js, keys.js, icons.js, timefmt.js (times, rates,
│               │   channels, frequencies as they read, and typed: parseFreq), draw.js (canvases,
│               │   envelopes, marker lines / spans / tags), fields.js (Enter commits), colormap.js,
│               │   freqscale.js, slider.js, download.js, links.js, offline.js (registers sw.js), methods.js (the TF methods),
│               │   operations.js, stages.js, reps.js, eqcurve.js, filterdesign.js (the Filter's
│               │   responses and exports), clipboard.js
│               └── TopBar, SignalList, ViewTitle, EditView, CodeView, CodeEditor, Waveform,
│                   Overview, AnalyseStack, Spectrum, SubspaceSettings, SidePanel, ProcessingStack,
│                   FilterView, FilterDesign, AnalysisPanel, AnalysisSettings, EmdSettings, InstSettings, FormulaPanel, SourcePanel,
│                   MarkersPanel, DataImport, SpectrumFrames, Busy,
│                   CommandPalette, RecipeView, ShortcutsDialog, LinesDialog, Param, Seg, Select, Meter, Menu, Icon (.svelte)
└── .github/
    ├── workflows/ci.yml        # fmt, clippy, cargo test, wasm build, node smoke test, web build
    ├── workflows/pages.yml     # build + deploy to GitHub Pages
    └── ISSUE_TEMPLATE/web_bug.md   # target of Menu → Report a bug
```

## Commands

```bash
just            # list the tasks
just wasm       # editor.wasm + analysis.wasm: cargo build --release --target wasm32-unknown-unknown
                # (+ wasm-opt -Oz if present)
just web        # wasm, then the Vite dev server (http://localhost:5173)
just web-dist   # wasm, then the static build in web/ui/dist
just test       # cargo test + node web/test_*.mjs
just check      # everything that must pass before handing back:
                # cargo fmt --check, cargo clippy -D warnings, cargo test,
                # wasm build, node smoke tests, npm run build
```

## Architecture

### Loading the engine (the OASynth way)

- The main thread compiles `editor.wasm` **once** with `WebAssembly.compileStreaming` and
  posts the `WebAssembly.Module` to the engine worker, which instantiates it with
  `new WebAssembly.Instance(module, {})`. No imports, no generated glue code.
- `analysis.wasm` is compiled by the page the first time a view needs it (`engine.js` `analyses()`), and the
  module posted to the analysis workers and to the engine worker (which keeps an instance to plan with).
- ABI: plain `#[no_mangle] pub extern "C" fn w_*` (editor) and `a_*` (analysis) on numbers
  and pointers. `public/wasm-api.js` wraps them (`Editor`, `Analysis`) for both the worker
  and the Node tests.
  - Buffers go through `w_alloc` / `w_free`. Planar f32 everywhere.
  - Errors: negative return, message from `w_last_error()`; the JS wrapper throws.
  - ABI version: `w_abi()` / `a_abi()` (the crates' `ABI`) must equal `W_ABI` / `A_ABI` in `wasm-api.js`, else the
    page refuses the .wasm with "run `just wasm`". **Raise both sides whenever an export's arguments change.**
  - Panics: a panic aborts (the trap "unreachable code should not be executed"). A hook keeps its
    message and place, read by `w_panic()` / `a_panic()`; on wasm a noting allocator records an
    out-of-memory there too. `wasm-api.js` wraps every export: a trap throws "internal error in
    <export>: <message>" and marks the instance `broken` (the worker rebuilds the analysis one,
    which keeps no state). Pointer-returning exports are read unsigned (memory past 2 GB).
  - Strings (catalog, info, recipe) come back as a pointer to a NUL-terminated JSON string.
  - Byte results (WAV, Ogg, 48 kHz render) go to a result buffer (`w_result_ptr/len/free`).
  - Current ABI: `w_catalog`, `w_source_wav`, `w_source_pcm`, `w_project_new/close`,
    `w_load` (an opened file: not an edit), `w_insert`, `w_set_effect`, `w_remove_op`, `w_set_crop`, `w_set_monitor`, `w_base_peaks`, `w_loudness`, `w_len`, `w_info`, `w_recipe`, `w_peaks`, `w_render`, `w_columns`, `w_signal` (one signal of the channels: mix, side or one; the spectrum's input),
    `w_copy/cut/paste/delete/trim`, `w_effect`, `w_undo/redo`, `w_gc`, `w_export_wav`,
    `w_render48k`, `w_resampled` (a range as processed, at another rate, as a new source; ABI 3), `w_ogg_begin/packet/finish`,
    `w_project_state` / `w_project_restore` (a project written down, and brought back on sources given again),
    `w_source_uid` / `w_source_set_uid` / `w_source_ptr` (a source's lasting name and its audio in place; ABI 5); `a_tile`, `a_spectrum`, `a_emd`, `a_emd_work`, `a_emd_info`,
    `a_hht`, `a_inst` (the instantaneous amplitude and frequency of a stretch, per screen column; ABI 4); `a_tile`
    takes `c0` and `total` (a part of a tile: its columns c0 … of `total`; analysis ABI 5); `a_beats` (the tempo and
    the beats of a stretch; analysis ABI 6); `a_subspace` takes the bands' decimation `d` and gives back the
    stretch fitted and the decimation used (analysis ABI 7); `a_notes` (the notes of a stretch where several sound
    together; analysis ABI 8); `a_pyin` and `a_notes` take the grid's `a4` (Hz; 0: found) and `a_pyin` gives the
    tuning back (analysis ABI 9).
- Startup handshake: the worker answers `ready` (with the catalog) or `error`; the main
  thread rejects after a timeout, so a crash never hangs the page. Requests carry an id.
- `web/test_wasm.mjs` loads the same `.wasm` under Node: the end-to-end test of the ABI.
  `web/test_eq_curve.mjs` checks the response drawn over the equalizer and the cuts
  (`eqcurve.js`) against sines through the engine (within 1e-6 dB); `web/test_dyn_curve.mjs` the level
  curve drawn over the compressor and the limiter (`dyncurve.js`) the same way (within 1e-3 dB). `web/test_generator.mjs` runs
  the formula worker under Node (every one of the synthetic data, the samples, the helpers, the
  errors and their lines, the limits, the link round trip). `web/test_units.mjs` checks the
  levels through the analysis module (a sinusoid of amplitude A at 20·log10 A; white noise's
  density at 2σ²/fs for every window), the windows' ENBW, the quantities, and the data reader
  (tables of every kind, NumPy arrays, Fortran order, channels first).

### Threads

- **Main thread**: UI and Canvas only. It never loops over samples.
- **Engine worker** (`public/engine-worker.js`): owns the WASM instance and all PCM.
  Edits, effects, peaks and export run here. It plans the analyses (cost, budget, the samples to cut) and hands
  them out.
- **Analysis workers** (`public/analysis-worker.js`): the cores less two, 1 to 4 (`engine.js` `THREADS`), each with
  its own instance of `analysis.wasm`, started by the page at the first view that needs one and joined to the
  engine worker by a `MessagePort` each (no nested worker, no `SharedArrayBuffer`: the samples of a job are
  transferred). One job at a time each: `run(method, args)` in the engine worker calls the `Analysis` method of
  that name there; with no analysis worker the engine worker does it itself.
  - **A tile is shared between them** (`wasm-api.js` `tileParts`, `joinParts`): its columns cut once, then split in
    as many parts; `a_tile`'s `c0` / `total` keep each part's centres and grid those of the whole tile, so the
    parts joined are the whole tile byte for byte (Rust and Node tests). A reassigned view moves energy across
    columns, by half a window at most (`tfr::tile` drops what the operator sends further): its parts compute
    that many columns more on each side (`tileHalo`) and drop them; when those margins would be most of a part,
    fewer parts.
  - **The budget is the wait**: the estimate is the widest part's work, so k workers hold about k times the
    columns before a tile is reduced. The speed per method is one thread's (the workers' own times).
  - **A view's tile still waiting when it asks for another is dropped** (`drop(tag)`, the tag from the
    representation's id): scrolling or zooming computes the first and the last, not every one between.
  - Measured (`just analysis-bench` for one thread; the page for the rest), a 1200 × 400 tile of the test signal on
    a 12-core laptop, one thread → 4 workers: spectrogram 41 → 16 ms, scalogram 176 → 55 ms, Choi-Williams
    249 → 81 ms (× 2.5 to × 3.2); eight scalograms asked in a row (a zoom): 1.4 s → 0.12 s. WebAssembly SIMD
    (`-C target-feature=+simd128`) was measured too: × 1.00 to × 1.07, the FFTs are not vectorized by the
    compiler; not enabled.
- **Generator worker** (`public/generator-worker.js`): runs a formula's code, apart from the
  page (it reaches nothing of it); ended and started again when a run is no longer wanted or
  lasts over 8 s. Its channels go to the engine worker as a new source (`openPcm`).
- **Player worklet** (`public/player-worklet.js`): a `MessageChannel` connects it
  directly to the worker.
  - The worker renders the timeline from the playhead in blocks of 2048 frames and keeps
    about 0.5 s queued ahead (a margin for what the worker does besides: an effect rendered, a file opened; the
    analyses are not its work). The worklet plays them.
  - A change of the sound (effect added, set, switched, removed; edit; undo / redo; monitor) is heard at
    once: the worker's ops wrapped in `changes()` call `rewind()`, which renders again from where the ear is
    and marks the first block `replace`; the worklet drops its queue and crossfades the old sound into the
    new over 256 frames. Playback goes on through effect changes (a slider moved while listening); it stops
    only when the sound moves in time (the crop; an undo, redo or removal that changes the length).
  - The playhead follows what is heard: the worklet reports a frame with the context time it plays at,
    `engine.heardFrame()` carries it to the time the speakers are at (`getOutputTimestamp`, so the output
    latency, Bluetooth included, is taken out), and the session redraws it every display frame
    (`requestAnimationFrame`), a loop wrapping. No `SharedArrayBuffer` is involved.
- **Recorder worklet**: posts raw `Float32Array` blocks (with their peak, for the meter) to
  the page; at stop they are concatenated and sent to the worker as one new source, opened as
  a new sound ("Recording N"), never added to the one shown. It is taken at the rate of the
  sound shown when that is an audio rate (44.1 kHz and up: the output is there already), else
  at 48 kHz.
- Output chain: player → `AnalyserNode` (Out meter) → listening-volume `GainNode` →
  destination. The volume is outside the engine and never changes the exported audio.

### Data model (non-destructive)

- **Source**: an immutable buffer of planar `f32` PCM in `[-1, 1]`. Imported files,
  recordings and the results of baked effects are all sources. Sources are never mutated.
- **Segment**: `{ source_id, start_frame, end_frame }`.
- **Timeline**: an ordered `Vec<Segment>`. Cut, copy, paste and delete only rewrite this
  list.
- **A project = its base (the file as opened, `w_load`: not an edit) + its processing list**
  (`engine/src/ops.rs`): every operation in order (cut, delete, trim, paste, insert, effect),
  each with what it needs to be done again (pasted segments, an effect's parameters, range,
  on / off). The timeline is the base with the operations done in order.
- **Effects** render their input range into a **new source** and point the segments to it.
  The output may be shorter or longer than the input (Remove silences): the timeline's length follows, the
  project's info says what the effect gave (`"out"`, not in the recipe), and the stack's row how much was removed.
  A range "on the whole sound" is asked as such (`changeEffect({ whole: true })`), never by the current length.
  Each remembers its input segments, parameters and output: done again on the same input
  with the same parameters, it reuses the output instead of rendering.
- **Changing an operation after the fact** (`w_set_effect`: range, on / off, parameters;
  `w_remove_op`) does them all again from the base (`replay`); only the effects whose input
  changed are rendered. A removed edit leaves the later operations at their recorded
  positions (clamped).
- **The crop** (`w_set_crop`): the part of the base the operations start from, kept in the
  state (not destructive, undone like an edit, not in the recipe: it belongs to the file).
  Changing it does the operations again on it, each moved by what the start moved so it stays
  where it was on the sound. An effect made on the whole sound (`whole`, in the info and the
  recipe) covers all of the timeline it is done on, whatever the crop and the edits before
  it. `w_base_peaks` draws the whole file as opened.
- **History**: snapshots of the timeline, the crop and the operations (cheap). `w_set_effect` takes a
  `checkpoint` flag: a live preview pushes one undo step for a whole series of changes.
  Sources that nothing references (base, timelines, operations, history, clipboard) are freed
  (`w_gc`).

### Kept for the next visit (`engine/src/store.rs`, `public/store.js`)

- **The open sounds come back when the page is opened again**, as they were left: the file as opened, the crop,
  every operation, and what the page knows of each (name, markers, view, selection, cursor, the code it was made
  from; `session.svelte.js` `FILE`, `uiOf`), in their order, the one shown first. Nothing leaves the machine: it
  is the browser's own storage for the site (the origin private file system), written by the engine worker.
- **What is written**: `p-<key>.bin`, the project as the engine writes it down (`w_project_state`, the "OAEP"
  format at the top of `store.rs`: its sources by a lasting `uid`, the base, the crop, the operations with their
  effects' parameters by id); `p-<key>.json`, the page's words; `s-<uid>.f32`, a source's audio (planar f32,
  written once since a source never changes, in 4 MB pieces so the sound goes on, shared by the projects that
  stand on it); `index.json`, the order. **Effects' renderings are not stored**: bringing a project back gives
  the sources again (read from the file straight into the engine's memory, `w_source_pcm`, `w_source_set_uid`) and does its operations again
  (`w_project_restore` → `replay`), so the storage costs the audio as opened, and a new version of an effect is
  what is heard. An effect the catalog no longer has is left out. **The undo history starts again.**
- **When**: a project is saved once it has been still for 0.5 s after a change (`touch` in the worker's
  `changes()`), the page's words 0.6 s after they change and at once when the page is left (`visibilitychange`).
  A closed sound is forgotten, and the audio no project stands on removed (`sweep`).
- **One tab keeps** (a Web Lock held for the worker's life): another tab open on the page starts on the test
  signal and writes nothing. While the kept sounds come back, the worker's other requests wait.
- **Refused without harm**: a damaged or foreign file (`restore` checks every length; that sound is forgotten,
  the others come back), no room (`QuotaExceededError`: said once in a toast, the sound stays open, tried again
  after something is forgotten), no such storage in the browser (nothing is kept, nothing said), a storage that
  does not answer (Safari's private windows: `Store.open` gives the lock, the directory and a file written and
  removed 1.5 s in all, then goes on with no storage, so the page's start never hangs on it).
- **Settings → Sounds**: Kept (at first) or Forgotten, which removes what was kept (`session.setKeeping`).
- `web/test_store.mjs` runs `store.js` on a directory in memory with the real engine: a project comes back to the
  sample, shared audio is written once, a closed sound's files go, a damaged one is dropped, no room is said.

### Offline and installable (`public/sw.js`, `lib/offline.js`, `public/manifest.webmanifest`)

- **Once opened, the page opens again with no network**, and the browser offers to install it as an app (its own
  window and icon). No dependency: the service worker is some thirty lines.
- **One cache per build.** `vite.config.js` (`offline`, at the end of `vite build`) writes into `sw.js` every file
  of `dist` and a version made from their contents. At install the worker fetches them all (past the HTTP cache)
  into `oaeditor-<version>`; it then answers the page and its files from that cache alone, and leaves the rest to
  the network. So a visit never mixes two builds, though the workers and the `.wasm` keep their names.
- **A new build waits** while the page is open: its worker fills its own cache beside the old one, and the page
  says "A new version is ready · Reload" (`session.update`). Reload writes the open sounds (`keepNow`), tells the
  worker to take over (`skipWaiting`), and loads the page again; the old cache is removed. Another tab still open
  on the old page gets the same notice (its Reload only reloads).
- **A build already downloaded is taken by the next load** (`offline.js` `watch`): a page that loads with a worker
  waiting — it was reloaded, or opened again — tells it to take over at once and loads once more on it, with nothing
  to click (the page has nothing to lose yet; it costs one short load). A browser does not do that by itself: a
  reload alone leaves the new worker waiting. If the worker has not taken over after 3 s, the notice is shown as
  before. So after a deployment: the first load still shows the old build while the new one downloads (the notice
  then appears), the next one is on the new build.
- **Not in dev**: `offline.js` registers only on the built site (`import.meta.env.PROD`). To try it:
  `npm --prefix web/ui run build`, then `npm --prefix web/ui run preview`.
- **Icons**: `icon.svg` is the drawing (the favicon's two bars on the dark theme's background); the PNG are it at
  192 and 512 px, a full-bleed 512 (`maskable`) and a 180 px one for iOS, rendered once with ImageMagick.
- `web/test_sw.mjs` runs `sw.js` on a cache storage in memory: a build cached whole, the page and its files from
  the cache, the network for the rest, the old cache removed when the new build takes over, and only then; then
  `offline.js`'s `watch` on a registration made by hand: a first visit, a build that arrives on an open page
  (offered), one waiting when the page loads (taken; offered if it does not take over), another tab's takeover.

### The JSON: processing catalog and recipe (as OASynth's descriptor tables)

- **Catalog** (`engine/src/effects.rs`, exported by `w_catalog()`): the single source of
  truth for every processing. Each effect has `id`, `name`, `icon`, `key`, `help` and its
  `params` (`id`, `name`, `min`, `max`, `default`, `step`, `unit`, `labels`, `log` (a
  logarithmic slider: frequencies, times, ratios), `help`).
  - Today (25): gain, fade in / out, normalize (peak), **denoise** (spectral: STFT √Hann 43 ms, 75 % overlap; noise per bin from the quietest tenth of
    the range, by minimum statistics over ±0.75 s, or — the classic way — from a noise sample: parts marked
    with **Learn noise** (selection bar, or the card's button) as range markers (see Markers), up to 4, kept in seconds in hidden parameters
    s1/e1 … s4/e4 (`Param.hidden`: set by a tool, never a control), their audio read from the sound before the
    effect, outside its range too (`effects::apply_with`, cached with the op as `Rendered.extra`) and drawn
    hatched on the waveform; decision-directed Wiener gain floored at the reduction), **de-hum** (notches at 50 / 60 Hz and harmonics), **loudness** (ITU-R BS.1770-4 / EBU
    R 128 integrated loudness to a target, peaks limited to a ceiling), **low cut / high
    cut** (Butterworth 12 or 24 dB/oct), **band pass / band stop** (Butterworth, scipy's
    `iirfilter` by the bilinear transform, `effects::band_sos`: a geometric centre and a width in
    octaves, −3 dB at the edges, 12 or 24 dB/oct per edge; the card's curve in closed form,
    `eqcurve.js bandFilterDb`; **Edges from** a band marker sets both), **equalizer** (low shelf, peak, high shelf; RBJ
    cookbook biquads in f64), **compressor** (peak envelope of the loudest channel, soft
    knee, attack / release, makeup), **limiter** (look-ahead, never past its ceiling), **stereo**
    (keep both, left or right on both, swap, mono, side on both; then the width, mid / side, and
    the balance; a mono sound left as it is), **filter** (designed from a template, below),
    **empirical modes**, remove DC, **decimate** (`dsp/decimate.rs`: undersampling by hand — one sample kept in 2 to 32,
    with no filter before it, so what is over half the new rate folds back; the sound keeps its rate and length, the
    samples left out rebuilt by a Blackman-windowed sinc over 32 kept samples each side (what the sound is at the
    lower rate), held, or left at zero (the spectrum repeats); the anti-aliasing filter is a High cut or a Filter
    added before it, and its power switch shows the lesson; Source → Resample is the proper change of rate), invert, reverse, silence, **remove silences** (`dsp/silence.rs`: a silence is a
    stretch where no channel reaches the threshold, −40 dBFS at first, for 0.5 s or more; each is cut down to the
    pause asked for, 0.2 s at first and 10 ms at least, half from each side, joined by a 5 ms crossfade taken inside
    the silence, so the sound around it comes back to the sample; one at the very start or end keeps the side that
    touches the sound. Live as any effect: its switch gives the sound back whole, undo is one step).
    Effects get the project's sample rate.
  - **Filter** (`dsp/design/`, as MATLAB's filterDesigner): a response (low, high, band-pass,
    band-stop), passband edges, a transition, ripple and attenuation; Butterworth, Chebyshev I / II,
    elliptic, Bessel (−3 dB at the edge), or a linear-phase FIR (Kaiser window, least squares,
    Parks-McClellan); the minimum order (SciPy's *ord formulas; FIR: Kaiser's or Herrmann's
    estimate, then the shortest odd length that meets the template) or a set one; causal or
    zero-phase (sosfiltfilt; FIR delay removed). Ported from scipy.signal (BSD-3, see
    `THIRD_PARTY_NOTICES.md`), Parks-McClellan written from the paper. `just filters-validate`
    checks it against SciPy (`engine/validation/REPORT.md`, 53 checks: zpk / SOS / b, a to 1e-13,
    orders, firwin, firls, remez, sosfilt, sosfiltfilt, every method meeting its template). The
    UI (`FilterDesign`): gain over the template, phase, group delay, impulse, z-plane; export as a
    C header (double and float coefficients, a reference `_process`), JSON or CSV
    (`filterdesign.js`). `w_filter_design` gives the design as JSON.
  - A parameter may have `when` (catalog): `id=v,v|id!=v` — shown only when it matters
    (`slider.js` `shown`; the Filter's, the EMD effect's trials and noise).
  - The DSP lives in `engine/src/dsp/` (biquad, dynamics, loudness, denoise…; FFTs from
    `tfr`, the engine's only dependency), each with tests against
    known answers: the BS.1770 coefficients and its 997 Hz reference (−3.01 LUFS per channel),
    pyloudnorm with the standard's filters (to 1e-6 LU), filter slopes, the compressor's static
    curve, the limiter's ceiling.
  - The UI generates everything from it: the stack's Add effect menu, its cards'
    `Param` rows (a slider, or a `Seg` when `labels` is set), shortcuts, tooltips.
  - **Adding an effect = one entry in `EFFECTS`, one arm in `apply`, one test.** Never
    write effect-specific code in the UI.
  - Parameters are passed in table order, resolved (missing → default, clamped).
- **Recipe** (`w_recipe()`): every edit applied to a project, in order, frames at the
  project rate: `{"format":"oaeditor-recipe","version":1,"rate","channels","ops":[…]}` with
  ops `insert`, `delete`, `cut`, `paste`, `trim`, `effect` (`effect` id + `params` by id,
  `"on": false` when switched off). It is the processing list itself (also in `w_info` as
  `ops`). Undo takes back the last change. Shown in the Recipe view, exported from the Menu.
  - Next: replaying a recipe on another file (batch processing) needs a JSON reader in
    the engine; keep ops replayable (no reference to sources, only ranges and params).

### Units and conventions

- The engine works in **frames**, never in seconds. Seconds and pixels exist only in the UI.
- Each project has a single sample rate. The `AudioContext` runs at the project rate and
  is recreated if a project with another rate is opened.
- Audio stays in floating point throughout. Clamping and dithering happen **only at
  export**.

### Import

- **WAV**: parsed in Rust so the native sample rate and bit depth are kept.
- **Other formats**: decoded with `decodeAudioData`. It resamples to the context's rate,
  so the project rate becomes the context rate.
- **Videos** (MP4, MOV, WebM, MKV…: `engine.js` `isVideo`, by the type, else the extension) are opened as sounds:
  the same `decodeAudioData` reads the soundtrack and leaves the image; the sound is marked `video` (the Source tab
  says "Sound of a video"). No demuxer of our own: the whole file is read in memory, so a file past what the
  browser reads at once (about 2 GB in Chromium) is refused, and said. A video with no sound, or in a format the
  browser does not know (AVI), says so too.
- While a file is read and decoded on the page's side, `engine.during(op, fn)` reports it with the engine's own
  requests, so Busy shows "Reading the sound…" past 300 ms.
- Browsers start audio only after a click. The engine is created with the page; the `AudioContext` is made
  beside it, at the rate of the sound shown (`engine.prepare`), and nothing shown waits for it: only playing,
  recording and decoding do (`ensureRate`, `context()`; one context made at a time). The first Play or Record
  click resumes it.

### Waveform

- When a source is created, the engine builds a min/max peak pyramid for it (256 frames
  per bin at the base level, then ×4 per level).
- The UI asks for the peaks of the visible range at the current zoom only and draws them
  on Canvas.
- Target: 60 fps scroll and zoom on a 1-hour mono file.

### The tfr library (time-frequency representations)

- **`tfr/` is a standalone crate**: no dependency on the editor, the browser or Python, so it
  can move to its own repository and get Python bindings (PyO3) unchanged. Everything in
  `f64`; conventions in `tfr/README.md` (times in samples, ω in rad/sample, window-centred
  STFT, sinusoid of amplitude A reads A²).
- **Methods today** (code 2, the Levenberg-Marquardt reassignment, stays in the tfr library but is
  not offered in the app; codes of `analysis::method`): 0 spectrogram, 1 reassigned, 3
  synchrosqueezed STFT, 4 scalogram, 5 synchrosqueezed CWT (p: the
  wavelet, packed: kind × 1000 + its setting, `tfr::cwt::Wavelet::unpack`), 6 pseudo Wigner-Ville, 7 smoothed pseudo Wigner-Ville (time smoothing), 13 Choi-Williams (σ), 14
  Born-Jordan (the Cohen class, `wvd::Kernel`; a lag window of 512 at first: their cost ∝ L²); 8 the Hilbert-Huang spectrum,
  which is not a tile method: the worker decomposes the visible range (`a_emd`) and draws `a_hht` from the modes;
  9 MUSIC pseudospectrum, 10 root-MUSIC lines, 11 ESPRIT lines (p = m + 256 × order code: 0 MDL, 1 AIC,
  k ≥ 2 → k − 1 sinusoids) stay in `analysis` and are validated, but the page does not offer them as views (a
  model per column is too heavy to follow a zoom): their place is the Spectrum's lines; 12 pitch and notes
  (pYIN), the worker's own like 8: a spectrogram tile (the rep's window settings) plus `a_pyin` on the visible
  range (kept until it changes, its work estimated as frames × pitch states and declined past twice the budget),
  drawn by `Waveform.drawPitch` (the F0 path outlined, the notes as one-semitone bars, named); 15 notes, several
  at once (below), the worker's own too: a spectrogram tile plus the notes, drawn by the same bars, each as opaque
  as it is loud; or, for both, a piano roll (below), which computes no spectrogram.
- **Several notes at once** (`tfr::multipitch`, `analysis/src/notes.rs`, the view **Notes, several at once**; for a
  piano, a guitar, a harp): the spectrogram (frames of about 93 ms, bands 0.15 ERB wide) fitted by a sum of notes,
  each a comb of partials at k·f0·√(1 + B k²) (a stiff string) under its own smooth envelope (after Vincent, Bertin
  & Badeau 2010), with a penalty λ Σ √h that prefers few notes (β-divergence, β = 1/2, multiplicative updates);
  two fits: every note of the range, then the notes heard, each at its own f0 and B. **The notes looked for are the
  keys of the equal-tempered scale** (the grid, below), and a note is held within 20 cents of it: one further has
  slid onto another note's partials, and is fitted again near the grid. A note starts over a floor
  under the loudest note around it (−20 dB; the view's **Floor**), its start read where its partials' bands rise;
  one that leads less than a third of its own spectrum is another note's partial. **Partials**: Stiff, or
  Harmonic (no B fitted).
  - Measured (`cargo run --release -p tfr --example multipitch`; a note found: the same key within 50 ms): struck
    strings, precision 0.82, recall 0.90; the same scenarios on a sampled piano, 0.88 and 0.94. What it finds that
    was not played is mostly short and 15 to 25 dB under the loudest note. It may take a soft note an octave or a
    twelfth over a loud one for its partial; the lowest octave is the least sure.
  - In the page (`engine-worker.js` `chordsOf`): about 30 ms per second of sound in WebAssembly, the model keeping
    the spectrogram of all it reads, so five minutes at most. A view reads the whole sound once when that fits in
    thirty times its budget (the notes are then there at every zoom, until the sound changes), else the part in
    view and two seconds around it; declined past that ("Notes: zoom in").
  - To try it: the synthetic data's **Struck chords** (four chords of stiff strings, each ringing under the next).
- **The grid: A4** (both note views' **A4** setting, `rep.a4`; `methods.js` `A4S`, `a4Of`): the notes are those of the
  equal-tempered scale from an A4 that is **Auto** — found in the sound, within a quarter tone of 440 Hz, and shown
  ("Auto · 442.1 Hz"; in the view's tooltip too) — or set (392 to 466 Hz: 415 for a baroque pitch, a semitone
  under). Several notes at once: `multipitch::tuning` (the shift of the semitone grid that collects most of the mean
  spectrum), then the middle of the notes as fitted. One voice: `pitch::tuning` (the mean place of the F0 path's
  voiced frames between two semitones, around the circle of a semitone, so a vibrato reads at its centre), and
  `pitch::notes_at` cuts the path on that grid: a voice tuned between two semitones of 440 Hz is no longer cut in
  two notes wherever it wavers across the border. The bars are drawn on the grid; the keys (names, MIDI) are the
  grid's, a note's `pitch` stays in semitones of 440 Hz. Past a quarter tone the sound alone cannot tell a tuning
  from a transposition: that is what setting A4 is for.
- **Piano roll** (the note views' **Drawn on**: Piano roll or Spectrogram, `rep.roll`; `methods.js` `isRoll` — several
  notes at once: a roll unless told otherwise; one voice: a spectrogram unless asked): a row per key of the grid (the
  black keys' rows shaded, a line under each C), the notes as bars in the accent colour (each as opaque as it is
  loud, named in the bar, or over its start when the rows are thin), one voice's F0 path over them, and in the margin
  a keyboard with each C named instead of the colour bar (`Waveform` `drawRoll`, `drawKeyboard`). The keys shown are
  those of the notes found with two around, two octaves at least (`rollKeys`). It is the view's own frequency axis
  (`ax`: those keys as `range` on a log axis, where a semitone is a row; `freqscale.bounds` takes it), so the
  reading (time, key, its frequency on the grid), Alt + wheel, the markers' bands and an image saved (which keeps
  the keyboard) work as on any time-frequency view. The worker then computes the notes alone (`tile` with
  `o.roll`), and the settings show none of the spectrogram's.
- **Notes as MIDI** (`lib/midi.js`, `session.exportMidi`), of the selection, else the whole sound (the worker's
  `notes`: no budget), written as a format-0 file at the tempo found (else 120: the seconds are the same).
  Export → **Notes (.mid)**: one voice, the notes pYIN finds (half an hour at most; the pitch view's settings when
  there is one). Export → **Chords (.mid)**: several notes at once (five minutes at most; the settings of the
  Notes, several at once view when there is one), each note's velocity from its level (100 for the loudest, 2 less
  per dB). The keys written are the grid's (the view's A4); the tuning itself is not written in the file.
- **Tempo and beats** (`tfr::beat`, `analysis/src/beat.rs`, the Markers tab's **Tempo**, the palette's Detect the
  tempo and the beats; Ellis, J. New Music Research 2007, with librosa's choices): the onset strength (a 128-band
  mel spectrogram in dB, its rise from one frame to the next, the median over the bands; frames of about 46 ms
  every 12 ms whatever the rate), the tempo (the onset strength's autocorrelation over 8 s windows, averaged,
  weighted by a log-normal prior around 120 BPM: of a period and its multiples, the nearest to the prior wins, so
  clicks at 180 read 90), the beats (dynamic programming, tightness 100, weak ones at both ends dropped). On the
  selection, else the whole sound as processed (the worker's `beats`, half an hour at most). The result is the
  sound's grid, `file.grid = { bpm, beats, lead, tail }` (seconds; the tempo shown is 60 over the beats' mean
  spacing). **The grid covers the whole stretch analysed** (`markers.js` `beatGrid`): the tracker leaves out the
  weak beats at both ends (a quiet start, a last chord that rings, a first beat at the very start, which no rise
  announces), so the beats go on from the first found back to the start and from the last on to the end, at the
  spacing found there (the median of three intervals); `lead` and `tail` count those added, drawn fainter. Faint
  lines on the time views while they are 5 px apart, stops of Alt + ← →, kept with the sound; **as markers** turns
  them into numbered time markers (to move, name, export). As markers, they stay where they are when the sound is
  edited. Tested on click tracks (tempo to 0.5 %, each beat within two hops of a click); **not yet compared with
  librosa** in `tfr/validation` (the next row to add there).
- **Next for notes**: the multi-pitch model measured on recordings with their notes (MAPS, MAESTRO), not only on
  a sampler; Basic Pitch (Spotify's polyphonic network, Apache-2.0), inference rewritten in Rust and checked
  against the Python package, to compare with; the piano roll's notes edited by hand (moved, removed) before the
  MIDI export.
- **Spectral editing** (`engine/src/dsp/spectral.rs`, the **Spectral edit** effect): S, or the lasso button of a
  time-frequency tab, arms the lasso; a shape drawn on the view (simplified by Ramer-Douglas-Peucker to at most 24
  vertices, kept as (seconds, Hz) in hidden parameters `n`, `t1`/`f1` … `t24`/`f24`) waits in `session.shape` with a
  floating bar: **Attenuate** (−30 dB) or **Isolate** (the rest −60 dB), then becomes an effect over the shape's time
  span ± 4096 samples (`effects::Context.offset` says where its range starts). √Hann STFT, frames every len / 4
  (1024 / 2048 / 4096), the bins inside the polygon (even-odd) scaled, the mask blurred [1 2 3 2 1] / 9 both ways
  (Soft); frames the mask does not touch are not transformed, so the sound is given back exactly away from the
  shape (tested to 1e-5). The stack's shapes are outlined on every time-frequency view with their gain.
- **Subspace methods** (`tfr::subspace` over `tfr::linalg`): a stretch (no window) modelled as sinusoids in
  white noise. Only on the Spectrum (not as time-frequency views): it can add the lines of the selection's central 16384 samples
  (`a_subspace`: root-MUSIC or ESPRIT, with the MUSIC pseudospectrum on a log grid), drawn as markers over the
  Welch curve (a line down the plot at each frequency, a dot at its level; within 60 dB of the strongest) and read by
  pointing at one (frequency, note, level; ESPRIT gives decay times); **List**, under the plot, opens them all as a
  table (`LinesDialog`: every line by frequency, those not drawn dimmed; Copy: tab-separated). `SubspaceSettings.svelte`
  holds the model's settings.
  - **Band by band** (`tfr::subspace::banded`; Laroche, JASA 1993). At an audio rate the lines of a sound are far
    closer than the model can tell on the whole band: snapshots of m = 64 samples last 1.5 ms at 44.1 kHz, and the
    partials of a 110 Hz note came out wrong (222, 855, 597 Hz…). So the stretch, its ends tapered, is transformed
    once, and each band's bins are taken as the whole spectrum of a signal d times shorter (the band and half a
    band on each side: nothing filtered within, so white noise stays white and a line keeps its amplitude), its
    model made on the middle three quarters, and only the lines of the band itself kept (one on a border, found by
    two bands: once). The worker asks for bands decimated to 1.25 kHz at least (`subDecimation`: by 32 at 44.1 and
    48 kHz, 64 bands 345 Hz wide; less when a band would not hold four snapshots: by 16 for m = 128), so a
    snapshot lasts about 46 ms and lines 20 to 30 Hz apart are told apart (a hum's 50 and 100 Hz beside a voice's
    123 Hz). 20 to 110 ms for the 16384 samples.
  - **What is kept as a line** (with MDL or AIC): the eigenvalues are read above a floor 100 dB under the stretch's
    power (a sound with no noise has no dust of lines); a line must stand over what the band's noise gives alone
    (σ √(4 (ln(n/2) + 7) / n), a decaying one by its mean level: noise alone gives no line, a tone 10 dB under the
    noise is one) and under twice the band's peak (lines over it only cancel each other); one that does not turn
    half a cycle over the stretch is none; root-MUSIC reads a decaying line once (its two roots). The lines are
    fitted on, and their levels are those at the start of, the middle three quarters of the stretch.
  - **What it cannot do**: a glide or a vibrato is not a line. Over a third of a second a voice's partial comes out
    as several lines a few hertz apart, a chirp as a row of them; their levels stay under the sound's.
- **Empirical modes** (`tfr::emd`, `analysis/src/modes.rs`): EMD (Rilling's criterion, fixed siftings or
  S-number), EEMD, improved CEEMDAN, seeded so a view is stable. The worker decomposes the visible range plus a
  tenth on each side, keeps it (one decomposition, keyed by range, channel, settings and `session.version`) for
  the lanes and the HHT, and estimates its work beforehand (`a_emd_work`, samples × siftings, timed on each run)
  against its own budgets (fast 0.6 s / balanced 2.5 s / patient 10 s). The **Empirical modes** effect
  (`effects.rs`, `modes`) keeps the modes toggled on (a `mask` parameter: one bit per mode, 10+ and the trend;
  shown as chips by `Param.svelte`).
- **Instantaneous amplitude and frequency** (`tfr::demod`, `analysis/src/inst.rs`, the **Instantaneous** view): one
  component demodulated, x(n) ≈ a(n) cos φ(n), by the analytic signal (Hilbert: |z| and the phase's step) or by the
  Teager-Kaiser energy operator (DESA-1: five samples at a time, follows fast modulations, squares the noise). It
  means something for one component at a time: **On** is the whole sound, or a **band** (lo–hi Hz, typed or taken
  from a band marker; a raised-cosine band on the analytic signal's spectrum, its edges a tenth of its width). The
  worker demodulates the visible range plus a tenth on each side (`a_inst`: per screen column the signal's min and
  max, the amplitude's max, the frequency averaged weighted by the energy, none where the column is 80 dB under the
  peak; declined past 4 M samples) and `Waveform mode="inst"` draws two lanes: the component inside its envelope,
  then its frequency on a linear or log axis (the band's, else around the frequencies found), both scales in the
  margin; the reading gives time, level, frequency and note.
- **Pre-diagnosis**: every method has a cost formula in `cost.rs`. The worker converts it to ms
  with a speed measured per method on the machine, then reduces the columns or declines a tile
  over the budget (fast 120 ms / balanced 350 ms / precise 1.5 s). A new method needs its cost
  formula, or the viewer cannot protect itself. Each method's formulas and paper are
  cited at the top of its file. Written from the papers, never from TFTB code (GPL).
- **Adding a method**: a module in `tfr/src`, its tests against signals whose answer is known
  exactly (sinusoid, impulse, linear chirp + Gaussian window, energy conservation, Rényi
  entropy), then an arm in `tile::render`, its segment length in `Spec::segment_len`, its cost in
  `cost::estimate` and a code in `analysis::method`. The viewer picks it up through `a_tile`'s
  `method` and `p` (and the UI's FAMILIES list in methods.js).
- **Cross-validation against Python** (`just tfr-validate`): `tfr/examples/dump.rs` writes each
  method's raw output; `tfr/validation/validate.py` compares it with NumPy implementations of the
  definitions (direct sums, finite differences of the STFT phase, time-domain wavelets) and with
  SciPy, librosa, ssqueezepy, PyWavelets, the TFTB's Python port and PyEMD (EMD, EEMD and CEEMDAN fed the
  same noises; Rilling's loop redone in NumPy), and writes `tfr/validation/REPORT.md` (71 checks).
  `just tfr-bench` (`bench.py`, timings inside the dump process via `TFR_BENCH=k`) times the same
  pairs on one thread and writes `tfr/validation/BENCH.md`. A new method gets its rows there too. The report
  records three reference bugs found on the way (librosa's half-sample time origin, two in the
  TFTB port), so a disagreement is investigated, never tuned away.
- **Windows and reassignment**: only windows that vanish at their ends are exact
  (`Window::suits_reassignment`): Hann, Blackman-Harris, Gaussian with α ≥ 5. Hamming is
  biased (≈ 0.4 bin) and not offered by the UI for reassigned views.

### Analysis (time, frequency, time-frequency)

- **`analysis.wasm`** (about 100 KB gzipped) is the C ABI over `tfr`, lazy-loaded into the **analysis workers**
  (see Threads).
- **Tiles at screen resolution, not whole files.**
  - `w_columns` (editor) cuts one mono window centred on each screen column of the visible
    range; `a_tile` (analysis) turns them into `u8` levels (dB between floor and top) on the
    rows of the frequency axis (a row covering several bins takes their max).
  - The worker maps the levels through the page's 256-entry colormap LUT
    (`lib/colormap.js`) and returns RGBA pixels, drawn on Canvas.
  - While a new tile is computed, the previous one is stretched to its place.
- **Time-frequency settings** (`AnalysisSettings`; nothing to apply, every change redraws), one set per
  representation of View: the method (a select grouped by family: Fourier, Wavelets, Wigner-Ville, with one line on it), its own
  parameter (μ on a log slider, the WV time smoothing; for the CWT the **wavelet** — Morlet, Morse,
  Bump, Paul, Mexican hat, `methods.js WAVELETS` — and its one setting: ω0, P², σ, the order; their
  defaults are the engine's, checked by test_units), the window / frame / lag window
  (length and shape; Hamming only where nothing is reassigned; the CWT shows its lowest
  frequency instead, from the engine: `a_wavelet_reach`, returned with each tile as `lowHz`), the display (axis linear / log / mel, floor and top in dB, colormap:
  **Theme** at first — the interface's colours, one hue with its lightness rising: azure for the light and dark themes —, magma, viridis or grey; never a rainbow) and the computation budget with
  what it cost last (shown in its card's head too). Kept in `localStorage`, Reset brings back the defaults.
- **The side panel docks** on the right of a window wider than 1100 px (the view shrinks beside
  it, so a live change or a redrawn analysis stays visible); narrower, it floats over the view.
- **The Edit view stays sober**: the card, then one row of icon buttons (zoom, edits, history).
  No settings under the view: the effects and the analysis settings are in the side panel.
- **Cursor readout** in the help line: time, frequency (Hz and note, e.g. `A4 +12 ct`).
- **Analyse view**: the Welch spectrum of its scope (`opts.scope`, in its settings, **On**: **All**, the
  whole file — the default —; **Selection** (the whole file while there is none); or **Ranges**: the range markers ticked, by name
  in `opts.ranges`, one curve each in its colour with a legend drawn in the plot, the reading giving every
  curve's level, the peaks and the subspace lines of the first; `reps.js` `spectrumScopes`) — the scope is
  the spectrum's only, the time-frequency views show the whole time line — with its strongest peaks (the
  levels-and-loudness view was removed: the Loudness effect still measures BS.1770).
- **Cepstrum view** (`Cepstrum.svelte`, rep kind `cepstrum`): the real cepstrum, c(q) = IFFT(ln|X|), of
  the same Welch spectrum (`analysis::spectrum::cepstrum`, `a_cepstrum`), on the same scope and frames as
  the spectrum (their shared settings: `FramesSettings`), a quefrency axis in ms **up to** 10–100 ms; the
  part below 1 ms (the envelope) greyed and left out of the vertical scale; the strongest peak between 1 and
  20 ms named: its period and F0 = 1/q with its note. Checked against a direct sum (test_units).
- **Time-frequency roadmap** (the differentiator): done —
  reassigned spectrogram, synchrosqueezing (STFT), the CWT and its
  SST with five wavelets, the Cohen class (PWV, SPWV, Choi-Williams, Born-Jordan), the cepstrum; next —
  second-order SST, constant-Q, reassigned Cohen-class distributions, spectrogram zeros, ridges and
  the extraction of a component; a side-by-side
  comparison of two representations on the same time axis. Each validated numerically against reference
  outputs (TFTB / ASTRES on their demo signals). The TFTB is GPL: implement from the
  papers, never translate its code.

### Export

- **WAV**: written in Rust as 16-bit or 24-bit PCM, or 32-bit float.
- **Opus in Ogg**:
  - Resample to 48 kHz in Rust.
  - Encode with WebCodecs `AudioEncoder` (`codec: 'opus'`) after feature-detecting it.
  - Mux into Ogg in Rust following RFC 7845 (`OpusHead`/`OpusTags`, pre-skip, 48 kHz
    granule positions).
  - The encoder's pre-skip is read from its `OpusHead` when it gives one (else 312); each
    packet's duration from its TOC byte (`opusPacketSamples`).
  - If WebCodecs Opus is missing: a clear toast today; later, **lazy-load** a libopus
    WASM fallback.
- The file is downloaded through a `Blob` URL. Nothing is uploaded.

## Scope

### V1 — MVP

- Opens on the test signal of the synthetic data; the open sounds and the synthetic data (folded) in the sidebar. Drop works anywhere.
- Waveform with overview, zoom/scroll, selection, playhead, play/pause/seek. Zoomed in far
  enough, the waveform shows individual samples (dots joined by lines).
- The waveform on top, the representations (spectrogram and the others, `analysis.wasm`) under
  it on the same time axis: selection, cut / paste and the playhead work the same on all.
- Cut / copy / paste / delete / trim to selection / select all.
- Unlimited undo/redo.
- Gain, fade in, fade out, normalize (peak) on the selection or the whole file.
- Microphone recording, with `echoCancellation`, `noiseSuppression` and `autoGainControl`
  off.
- Export to WAV and Opus/OGG.

### V2 — Analyse view

A view with its own `Tabs`. All tabs share the time axis and the selection.

- **Time**:
  - waveform with RMS and peak envelopes;
  - crest factor, DC offset and clipping report for the selection;
  - optional zero-crossing rate curve.
- **Spectrum** (Fourier) of the selection:
  - Welch-averaged FFT magnitude in dB, on a log or linear frequency axis;
  - choice of window;
  - peaks labelled in Hz and note name;
  - an optional phase plot;
  - a live mode that follows the playhead during playback.
- **Spectrogram**: STFT with every shared control, plus the **reassigned spectrogram**
  (sharper in both time and frequency).
- **Constant-Q**: one bin per semitone (or finer), suited to music and pitch.
- **Scalogram (wavelets)**: continuous wavelet transform with a complex Morlet wavelet.
  - Settings: log-spaced scales, number of voices per octave and the wavelet's central
    frequency (time/frequency trade-off).
  - Display: magnitude, with the cone of influence shaded.
- **Silence removal**: done as the **Remove silences** effect (threshold, minimum length, the pause left):
  compared with its power switch, changed after the fact, a single undoable step. Not done: the silences listed
  and drawn on the waveform before they go.
- **Fundamental frequency (F0)**: YIN/pYIN in Rust. A pitch curve (Hz + note name) is
  drawn over the waveform, with voiced/unvoiced regions.

### V3 — Ideas (not before V2 is done)

- **Spectral editing**: select a time-frequency box on the spectrogram and attenuate or
  remove it (a click, a whistle, a cough). Done with STFT masking, then overlap-add
  resynthesis.
- Other time-frequency representations: smoothed pseudo Wigner-Ville, synchrosqueezing
  (wavelet or STFT), multitaper spectrum.
- Discrete wavelet decomposition (DWT) as a view of detail levels per band.

### Out of scope (do not build unless asked)

Multitrack, MP3/FLAC export, other effects, plugins, accounts, cloud storage, any
backend, collaboration.

## UX and visual design (as in OASynth `web/ui`)

### Layout: the sounds on the left, the effects on the right, the sound always in the middle

Simple at first sight: one action per place, nothing said twice. The sidebar on the left is where
the sound comes from; the panel on the right holds the **effects** (one large Add effect); the
middle is the waveform and, under it, the representations as tabs, so an effect changed is seen
at once on the one shown. Advanced tools (the Code view, the spectral lasso, the other export
formats, times in samples, the views' settings) are one step away — the Menu, the palette, a
key, a gear — never on screen by default.

```
┌────────────────┬──────────────────────────────────────────────────────────────────────────┐
│▌OpenAudioEditor│ ‹ Test signal ● ›             ⟲ ▶ ●            🔊 ──●  [⤓ Export|˅] ☰ │
├────────────────┼──────────────────────────────────────────────┬───────────────────────────┤
│ [+ Open a sound…] │ ┌ 0:01.200 / 0:04.000   Before ↶ ↷ −Fit+ 🔍 ┐ │ Effects                   │
│ OPEN           │ │ (overview: whole file, crop, view)          │ │ [ + Add effect        A ] │
│  Test signal ● │ │ waveform, ruler, selection + its bar        │ │ On the whole sound…       │
│  interview.wav │ └─────────────────────────────────────────────┘ │ › Denoise 12 dB      ⏻ − │
│ SYNTHETIC DATA›│ ┌ [Spectrogram] Spectrum ───────────────── ⚙ ┐ │ › Gain +2 dB         ⏻ − │
│                │ │ the representation of the tab picked        │ │                           │
│ ◐  GitHub  ⊕   │ └─────────────────────────────────────────────┘ │                           │
└────────────────┴──────────────────────────────────────────────┴───────────────────────────┘
```

- **It opens on a sound**: the sounds of the last visit, as they were left (see Kept for the next visit); the
  first time, or when none was left, the engine starts with the page and one of the synthetic data, the
  test signal (a linear chirp, a sinusoidal FM, a tone from 2 s, a click every second), is made,
  so there is something to see at once. Audio itself starts on the first Play or Record click
  (browsers allow it only then). No splash screen, and never the "Open a sound" screen before the first sound:
  while the page opens (`session.booting`) the editor's place is an empty card, which says what is going on once
  it has lasted 0.3 s (`bootStep`: starting the engine, bringing back the sounds, opening the sound; a bar of
  three steps); `index.html` carries a thin bar for the time before the script is there (`main.js` removes it).
  The start is marked (`performance.mark`: `oae:page`, `oae:engine`, `oae:restored`, `oae:sound`), so a slow one
  can be read in any browser's console.
- **Sidebar** (`SignalList`, 232 px, the whole height of the page: the brand on top, "OAEditor by
  Choc" (the short name on screen; OpenAudioEditor in the page's title, the figures and the repository), level with the top bar; at the bottom, as OASynth's, the theme, GitHub and the author's site;
  under the top bar, its height capped, on a narrow screen): where the sound comes from.
  - **Open a sound** on top, one menu of where a sound comes from: **Audio or video file…** (WAV read in
    Rust at their own rate, 8 to 32-bit and float; FLAC, MP3, OGG, M4A, a video's soundtrack
    decoded by the browser — see Import; ⌘O; drop works anywhere), **Data file…** (CSV, TSV, TXT, NumPy
    `.npy`; see Data), **Project file…** (a project saved here, `.json`: see A project saved), **Code…** (see Sounds from code; such a sound is marked with the code icon
    in the list), **Record** (R: the microphone, or the system's sound, as Settings say). Audio and data have their own file filter. The
    menu, each entry with its icon and a line, is wider than the sidebar (outside its scroll).
  - **Open**: every open file — opened, recorded, or made from code — with its length, rate and
    channels (the only place they are written), a dot when edited since opened or exported, ×
    to close it; the one in the view marked.
  - **Synthetic data**, folded under their heading (unfolded while no file is open; the choice is
    remembered): no audio file is shipped; each is a formula of `generator.js` (`FORMULAS`: name,
    desc, what it makes, code), made in the page by the generator worker (deterministic), **in the order
    one learns to read a sound**: first four steady sounds, which the spectrum says whole — a square wave and a
    sawtooth written sample by sample (at 220.5 Hz: 200 samples a period, so what folds back at half the rate lands
    on the harmonics), their Fourier series (the wave rebuilt sine by sine, one more every 100 periods; Gibbs), and
    two close tones (1000 and 1020 Hz in white noise 20 dB under each, `snr` in the code: one line or two by the
    frame's length, and the two the Spectrum's lines find) —; then what moves, which needs a time-frequency view:
    a linear chirp, AM and FM (one tone, the two modulation indices m and β and their rates set at the top of the
    code: slow, the two laws the Instantaneous view reads; fast, sidebands on the spectrum), a Shepard scale
    (twelve semitones up, again and again, never higher: sines an octave apart under a bell fixed on the
    log-frequency axis), the test signal (what the page opens on: `FIRST_SOUND`, by name), Gaussian atoms,
    synthetic vowels, birdsong, struck chords (stiff strings, several notes at once); then those made for an
    effect or a setting: noisy vowels (for Denoise), mains hum (for De-hum), crossing chirps (stereo, 48 kHz). A click
    opens one (`session.openExample`; it moves to Open, its code in the Source tab: changed and
    applied, it is no longer the one of the list). The same list is the palette's "Synthetic data: …".
- **Stereo**: the waveform has a lane per channel; each time-frequency representation and the
  spectrum analyse one signal, chosen by **Channel**: Mix (the mean), Left, Right, or Side
  (half the difference: what is not in the centre). Shown for a sound of two channels or more
  (the engine's `columns(…, which)`: -1 mix, -2 side, else that channel). The levels are per
  channel. The **Stereo** effect swaps the channels, sets the width and the balance; **Stereo to
  mono** makes them one signal on both: Mix, Left, Right, or Difference ((L − R) / 2: what is
  mixed in the centre, often the voice, cancels out), with **Bass** (Hz, Difference only): the
  mix below it kept, zero-phase Butterworth 4 (`dsp::stereo::to_mono`).
- **Top bar** (`TopBar`, a grid so the transport stays centred): left, the file between ‹ ›
  (shown with two files or more; a dot when edited since opened or exported: a click reverts);
  middle, **loop**, **play** (larger), **record** (while recording, its time and input meter);
  right, the output meter (only while playing), the listening volume, **Export** (one click:
  WAV 24-bit of the sound as processed, or of the selection; its arrow: WAV 16 / 32-bit float,
  Opus, the recipe), the **Menu** (open, record, undo / redo, revert, close, the project as
  code, the recipe, times in samples, the palette, shortcuts, theme, source code, report a bug).
- **Code** (`CodeView`, `CodeEditor`: CodeMirror 6, lazy-loaded; from the Menu or the palette,
  back by its button or Escape): the project as JSON (file, crop, operations as the recipe, markers, the
  code of a sound made from one, and the views: `views`, each a kind with the settings that are not its
  defaults, `shown` the one in front); Copy, Paste (applied at once), Reload, Apply (Cmd/Ctrl+Enter,
  `session.applyCode`: effects changed, removed or added at the end, the crop moved, edits only removed, the
  views replaced when they differ; an error says what and where). The editing keys are off there (Space, ⌘K,
  ⌘O and ? still work).
- **A project saved, shared and opened again** (`projectdoc.js`, `session.openProject`): that JSON is the
  project's document. It holds everything but audio, so it is whole for a sound made from code, and for a
  sound from a file it is what was done to it.
  - **Copy link** (the Source tab of a sound made from code): the page's address with the document in it
    (`#p=`, deflate-raw, base64url; about 1000 characters for a sound with two effects and four views): the
    code as typed, the effects, the markers, the views. The page opens on it: the sound is made under its
    name, then the crop, the effects, the markers, and the views take the place of those shown. A reload does
    not open it twice (a sound open under that name with that code is shown as it was left). A `#f=` link (the
    code alone, as before) still opens.
  - **Export → Project (.json)** saves the document; **Open a sound → Project file…** (or a drop) opens one:
    with code in it, as a link does; without, it is done on the sound shown — open the audio first — whose
    effects it replaces (`fitDoc`: ranges brought to that sound's rate and within its length, one on the whole
    sound over all of it, one past the end left out and said). The edits (cut, paste…) hold audio: they are
    left out, and said. A recipe exported is such a document too (its effects alone), so it is done on another
    file this way. A `.json` that is markers goes to the sound's markers.
  - The views are the page's, not a sound's: opening a project replaces the tabs shown for every sound.
- **Middle** (`EditView`): the editor card — its head says where the cursor is (/ the length)
  or the selection (a → b · its length), and holds the few tools always there, as Descript's:
  Before (when there are effects), paste (when the clipboard holds something), undo / redo, the
  zoom (−, the factor, which fits on a click, +), the search (⌘K) and a gear (the Source tab, as a
  view's gear opens View); then the overview (always there, so the
  layout never moves: the whole file, the part kept lit, the part in view as a box once zoomed in) and the waveform, 160 px, where the selection is dragged
  (what the pointer reads floats in its corner). The selection's **edges are handles** (as a
  clip's trim handles in CapCut or iMovie): a line with a grip, on the waveform and on a
  time-frequency view, dragged to move that edge, its time shown in a chip while hovered or
  dragged. Over a selection floats its **bar** (as Notion's or Google Docs'): its length, play
  it, cut, copy, delete, trim, **Effect…** (the command palette, effects only, on the
  selection), **Learn noise**. Then the representations as **tabs** (`AnalyseStack`): one shown at
  a time, as tall as the page allows (`VIEW_H`); a tab dragged sideways moves it, the others
  making room; the **gear** opens the views' settings in the panel on the right, its tooltip
  says what the view cost; only a declined view says so beside it. A time-frequency one shares
  the waveform's time axis, zoom and selection (dragging on it selects). The tab shown is
  remembered. More tabs than room: the wheel scrolls them sideways, the edges fade where some
  are hidden, the tab shown is kept in sight (also when the bar narrows). With no file: a drop
  zone, Open a sound, Record, and the first synthetic data as chips.
- **Panel on the right** (`SidePanel`, as Figma's right panel; under the view on a narrow
  screen): four tabs, the sound going down (`stages.js`), everything in them editable —
  **Source** (O), **Effects** (P, at first), **View** (V; the gear of a view opens it, adding an
  effect shows Effects, a new formula Source), **Markers** (K). Its left edge dragged sets its width (300 px to
  60 % of the page; 300 at first (`PANEL_W`), double-click: back; remembered). Items are one row each (chevron, kind, name, what it is set to;
  its actions on hover) that unfold into compact rows: a muted label, a control. Number fields
  as Figma's: the label dragged sideways scrubs the value (Shift: finer), a click on the value
  types it, a double-click on the label resets it. Styles: the `.insp` block of `app.css`.
  - **Source** (`SourcePanel`): the sound — its name (typed: renamed everywhere), what it is
    (audio file, sound of a video, recording, formula, resampled from another), rate, channels, length;
    **Resample**: a new sound at the rate chosen (8 to 192 kHz), this one as processed — its
    effects rendered in it, its markers along (those past the new Nyquist left) —, the original
    untouched (windowed sinc, Blackman, 32 zero crossings, cut-off lowered when going down;
    `dsp/resample.rs`, a polyphase table when the rates' ratio is a small fraction); for a
    formula, its code (`FormulaPanel`, filling the tab). Data only: its unit, scale and dB ref.
    The crop is not here: it is an effect (below).
  - **Effects** (`ProcessingStack`): **Add effect** on top, large (the palette, effects only: a
    few letters of the name; A or /), with what it will act on (the selection, else the whole
    sound); first the **Crop** (`CropCard`), there for every sound from a file (done first, before
    every effect; Add effect → Crop: to the selection): its start and end typed, the selection or
    the whole file in one click. Its ends are shown by the **Start and End flags on the waveform**:
    a tab in the ruler, a line down the view. **The tab is a handle** (26 px wide, wider than its drawing): dragged,
    the flag follows the pointer over the file, its time in a chip and the part that would go veiled; the crop is set
    when it is let go (`setCrop(a, b, true)`: the effects done again once, one undo step, the view left where it is
    on the file; 10 ms kept at least). A crop set by a command (Crop to the selection, a bound typed, the whole file
    again; one undo step each) shows what is kept instead.
    The time views show the sound and,
    beside it, greyed, the parts of the file the crop leaves out (`session.extent`: the view runs from
    −head to length + tail, in the sound's frames; the waveform draws them from `basePeaks(a, b)`, the
    analyses compute only the sound); Fit shows the whole file. The **`Overview`** above only
    navigates (always there: the layout never moves). Not destructive: the
    effects are done again on it, each staying where it was on the sound. Then
    one item per operation in the order it was made (the power switch turns an effect on /
    off, − removes). Unfolded, an effect shows its range (in / out typed, the selection, the
    whole sound) and its settings (`Param` rows from the catalog). The **equalizer, low cut and
    high cut** show their frequency response above the settings, as OASynth's EQ (`FilterView`,
    computed by `eqcurve.js` with the engine's cookbook formulas): the whole curve, each band
    faint in its colour, a point per band — drag it (frequency sideways, gain up and down; a
    cut's point only sideways, at −3 dB), the wheel over the peak sets its Q, a double-click puts
    a gain back to 0 dB; dimmed when the effect is off. The **compressor and the limiter** show
    their level curve the same way (`DynamicsView`, `dyncurve.js`: the output level against the input
    level over the diagonal of a sound left as it is, the knee tinted): the point at the threshold (or
    the ceiling) is dragged sideways, the wheel over it sets the knee, the point at full scale is
    dragged up and down (the ratio). Every change is live; the changes of one
    effect in a row are one undo step. No Apply / Cancel.
  - **Markers** (`MarkersPanel`): three kinds, per sound (`file.markers`: `{ id, kind, at, to?,
    name, color }`, times in s, frequencies in Hz): **time** (a point), **range** (an interval of
    time, `at`–`to`), **band** (`at`–`to` Hz; no point frequency marker: tried and removed). A row on top adds one
    (Time / Range / Band, its value — and its end for a pair —, a time as the editor
    writes them, Hz with 1.5k understood; empty: the cursor, the selection, half an octave around
    the frequency pointed —, a name, T1/R1/B1 by default; Add or Enter; a value out of range
    is said). Each one's colour (a palette of eight), name, start and end are edited in place, go
    to (a time: the cursor there; a range: selected), remove. Export as JSON (`{ file, rate,
    markers: [{ kind, at, to?, unit: s | Hz, name, color }] }`; also in the Export menu and the
    palette) and import from such a file (added to the sound's). Under the list, **Tempo**: the tempo found and
    its beats, Detect, the beats as markers, remove them (see Tempo and beats). **M** adds a time marker at the
    cursor, or a range over the selection when there is one. Drawn
    on the views — a time across the waveform and the time-frequency views with a flag; a range
    as a tinted band with its edges; a band as a tinted strip across the time-frequency views and
    the spectrum — so on the images saved too. Kept in the project's
    JSON (Code view: `markers`), and applied back from it. Times stay where they are when the
    sound is edited (they are not moved by a cut).
    - **Marker tools** (`MarkerTools`, `markertools.js`): in the editor card's bar, left of
      Before (Before always there, off without effects: the bar never moves): Select, Time, Interval, Band (and the list, with its count). With a
      tool, a click adds a point marker, a drag draws an interval (on the waveform and the
      time-frequency views) or a band (on the time-frequency views — vertically — and the spectrum);
      an interval or a band drawn too narrow (10 ms, 1 %) is dropped. With any tool, a marker's end
      is dragged on the views (its cursor says so); the drag ends through `moveMarker` (one move:
      the Denoise follows its interval). The marker added or picked (`markerFocus`) is outlined on
      the views and highlighted (in sight) in the list; a row clicked picks it; a click beside the
      markers un-picks it. **Delete** removes the marker picked, else the selection. Escape: Select.
    - **Editing a marker where it is** (`MarkerBubble`, `session.markerEdit`): a click on a marker on a
      view (its line, an end, its name tag) opens a bubble beside the pointer: its name, its place
      (typed as in the list: `markers.valueText` / `readValue`, `session.placeMarker`), its colour,
      go to it, remove it; a double-click opens it with the name to type. Enter or leaving a field
      commits; Escape, a click elsewhere or Delete (outside a field: removed) closes it. The **name
      tag is a handle** (`markertools.hitMarker` with the view's `tag(m)`, `draw.tagSize`): a point
      marker's moves it; an interval's or a band's moves all of it (`part: 'body'`: an interval by the
      difference, a band by the ratio, kept within the sound or the band), so a drag inside an
      interval off its tag still selects.
    - **Right-click on a view** (`ContextMenu`): the marker under the pointer (remove it), the
      selection (Crop to the selection: the view then shows what is kept;
      zoom to it; an interval marker; delete it), else a time marker there; Keep the whole file
      when cropped; Show the whole file.
    - **Ranges are what effects learn from**: the Denoise's noise parts are range markers. Learn
      noise on a selection makes a range "Noise N" (or reuses the one with the same times) and
      gives it to the Denoise (`useNoiseRange`: adds one, or fills a free slot of the open one);
      the card names its parts by marker (a colour dot; the times if the marker was removed) and
      offers the unused ranges ("Add an interval…"). The link is by equal times (`rangeOf`):
      moving a range (`moveMarker`) moves the Denoise's part with it, one undo step; the noise
      hatch is not drawn over a part that is a marker (the marker shows it).
  - **View** (`AnalysisPanel`): **Add a view** on top, large, the same button as the Effects tab's Add effect
    (`.addmain` in `app.css`) and, as it, the palette on its kind: every kind of view (`reps.js` `VIEW_KINDS`) under
    its family while nothing is typed, each with a line on what it is, found by a few letters of its name or its
    family; then the tabs of the middle as items in their order (up, down, − on
    hover); unfolded, the settings (live), and that one shown in the middle. Add a view adds one:
    any time-frequency method (several at once, each with its own settings, to compare them),
    the **Intrinsic mode functions** (`Waveform mode="modes"`: one lane per mode, each scaled to
    its own peak, named with its mean frequency and share of the energy; settings in
    `EmdSettings`, shared with the Hilbert-Huang spectrum), **Instantaneous** (`Waveform mode="inst"`: one
    component's amplitude and frequency, by Hilbert or Teager-Kaiser; settings in `InstSettings`), the **Spectrum** (Welch: frame,
    window and overlap; its settings open on a drawing of the frames, as the equalizer's on its
    curve — `SpectrumFrames`: the first frames with the window's shape and the hop, the stretch
    analysed with every frame's start, the frames averaged; its peaks in Hz and notes;
    optionally the subspace lines: MUSIC, root-MUSIC, ESPRIT), of the whole file, or of the
    selection, as processed. Out of the box, under the waveform (the time): the spectrum and the
    spectrogram; the others on demand. The list is remembered (`reps.js`, `localStorage`
    `oaeditor.views`; a remembered kind since removed is dropped). The whole palette (⌘K) adds one too ("Add …").
- **Busy** (`Busy.svelte`): once a request to the engine (or a run of code) has lasted 300 ms, a
  thin bar runs under the top bar and a word at the bottom of the view says what is computed
  and for how long ("Decomposing into modes (EMD)… 2.4 s"); a view being computed says
  "Computing…" over itself after 400 ms. The engine reports its requests not answered yet
  (`engine.inFlight()`, the `busy` event; `session.work`). Quick ones never show.
- **Units, said everywhere** (`units.js`): every level is a power normalized so a sinusoid of
  amplitude A reads 20·log10 A — **dBFS** for a sound (1 = full scale), **dB re** the file's
  reference for data (`file.unit`, `file.scale`: "dB re 2 mV"); never a bare "dB". The
  waveform's lanes are labelled (±1 and 0, or in the unit; L / R), the time-frequency views
  carry "Hz" on their axis and a **colour bar** (the colormap from the floor to the top, in the
  file's dB). Both scales sit in a **48 px margin on the right of every time view** (`Waveform`
  `GUTTER`: the plot is `pw` wide, the times map to it), so the views stay aligned and nothing
  covers the data; an image saved keeps the waveform's margin and redraws the colour bar as a
  figure's (the canvas says where its plot ends: `data-plot`), their reading under the pointer gives the level (from the tile's 256 steps), and
  their settings, under a folded **Details** (remembered, with the budget and the reset), say
  what is drawn: the levels, the window and its resolution, the columns
  at this zoom (one per pixel: the time between them follows the zoom; reduced by the budget is
  said), the frequency range. The Spectrum says its unit on its axis and in its readings, offers
  **Levels: Power or Density** (dB/Hz: the power less 10·log10(2 · ENBW in Hz)); and **Axis: Linear or Log** (`opts.scale`, log at first; linear starts at 0 Hz, where the harmonics of a periodic sound are evenly apart); its values are
  `scipy.signal.welch`'s (checked to 2e-6 dB; no detrending, whole frames only). No code is
  shown in the panels (Python / MATLAB equivalents were tried and removed: they cluttered). A wrong setting is said: a window longer
  than the sound.
- **Images** (`figure.js`): the Export menu's Image of the waveform and Image of the view shown,
  or the picture button beside a view's gear: a PNG with the sound's name, a line of what is
  drawn (method, settings, unit, stretch), the view, a time axis under a time-frequency view, the
  colour bar with its levels and unit, the date. **Copied instead of saved** (the Export menu's Copy the
  waveform / the view shown, the palette, Alt-click on the picture button; `session.copyImage`): the same figure
  on the clipboard, to paste in a slide — a `ClipboardItem` holding the image as a promise, written within the
  click (Safari asks for that); a browser without it, or that refuses, says so.
- **Data** (`dataimport.js`, `DataImport.svelte`): a table (comma, semicolon with a decimal
  comma, tab or spaces; a header or not; # and % lines skipped) or a NumPy array (float or
  integer, 1-D or 2-D, C or Fortran order, the channels as the short dimension). The dialog
  shows what was found and the first rows; the columns to keep as channels (up to 8), the time
  column (named so, or rising evenly; its mean step gives the rate, ms and µs understood) or a
  rate typed, the unit (read in a header: "lead I (V)"), and whether to divide by the peak (on
  by default: the factor is kept, the axes and levels say the values). Rates are whole hertz,
  1 Hz to 10 MHz. Browsers play 8 to 192 kHz: data outside is heard faster or slower, and a chip
  by the transport says by how much (`session.speed`, from the sound card's rate). Formulas
  take the same rates.
- **Zoom**: in time, Ctrl/⌘ + wheel (around the pointer; a wheel notch is at most ×1.8), + / −,
  the zoom group; in Y, Alt + wheel — the waveform's amplitude (`file.amp`, up to ×1000, what
  goes past clipped at the lane's edges), the frequencies of the time-frequency views
  (`file.band`, [lo, hi] Hz, zoomed in the scale's own coordinates by `freqscale.zoomBand`,
  computed again for that band, the labels from `freqTicks`); a chip by the zoom group says it
  and brings all back (`fitY`). The waveform draws the samples as a line while a pixel holds
  fewer than 4 of them, and joins each column of peaks to the one before (no gaps). The
  Spectrum zooms on its own: Ctrl/⌘ + wheel in frequency (then the wheel moves along), Alt +
  wheel in level, a double-click shows all. Its frequency zoom is in its axis's own coordinates
  (`freqscale.zoomAxis`: octaves on a log axis, hertz on a linear one).
- **Compare and loop** (as Lightroom's before / after): hold **B** (or the **Before** button of
  the editor card's head) to hear and see the sound with no effect; **Alt-click an effect's
  power switch** to hear and see it alone (Escape or Alt-click again ends it). A chip over the
  views says what is heard. The engine's monitor (`w_set_monitor`): a timeline replayed with the
  effects off (or one alone), the edits kept so the positions match; playback (rendered
  again at once from where the ear is), the waveform, the overview and the time-frequency
  views read it; measures and exports keep the project's audio; any change of the processing
  ends it. **Loop** (**C**, or the button by Play): the selection, else the whole sound, plays
  again and again, seamless, while you adjust; remembered.
- **Command palette** (`CommandPalette`, ⌘K, as Linear's, Raycast's or Figma's quick actions):
  every effect (added on the selection or the whole sound), the representations (show, add),
  the edits, crop the source, learn the noise, the spectral lasso, playback, exports, the open
  files and the synthetic data, the Code view, times in samples, the
  theme, found by typing (each word anywhere, better at a word's start; ↑ ↓, Enter, Esc).
  - **A value typed after a name sets it** (`palette.js`: the values are the words that end what is typed — a
    number with or without a unit, a time): `gain -3`, `low cut 80`, `normalize -1` add the effect with its first
    number settings, in the catalog's order (those that matter, a choice skipped; clamped; the row says what it
    will do: "Low cut · frequency 80 Hz"); `go 1:23` puts the cursor there, `select 10 20` selects (Go to a time…
    and Select… picked with no value write their word, the times to follow). A number that is part of a name still
    finds it (`wav 24`).
  - **The effects used last come first** (`session.recentFx`, five, remembered), and **`.` does the last one again**
    on the selection, with the settings it was left at (`repeatEffect`; the palette's "Again: Gain −3 dB").
  - **The effects of another open sound** ("Effects of interview.wav", first in Add effect while this sound has
    none; `session.copyEffects`): added in their order, as settings copied from one photo to another — one made on
    the whole sound covers this one whole, one made on a part keeps its times (left out past the end); the edits
    are not copied.
- **Sounds from code** (`generator.js`, `FormulaPanel`, `public/generator-worker.js`; "Code" in
  the page, with the code icon; "formula" in the code): the
  sound is the JavaScript of `signal(t, n)`, called once per sample (t in seconds, n its index;
  a number, or an array for several channels), with `duration` (3 s) and `rate` (44100) when
  given; `export` before them is accepted. In scope without `Math.`: Math's functions, PI, E,
  TAU, and `rand()`, `randn()` (seeded: the same code gives the same sound; Math.random too),
  `gauss(t, t0, σ)`, `chirp(t, f0, f1, T)`, `expchirp(t, f0, f1, T)`, `fade(t, T, d)` (in and
  out, a raised cosine over d seconds), `square(x, duty)` and `sawtooth(x, width)` (as
  MATLAB's, period 2π), `sinc(x)`, `step(t, t0)`, `rect(t, a, b)`, `midi(note)`, `db(x)`. A state
  may live outside the function (a filter, a phase, a delay line): the first call is sample 0,
  once. Up to 24 M samples (frames × channels). The editor (CodeEditor, `lang="js"`: JavaScript's
  colors, lines wrapped) changes nothing while you type, as in an editor: a dot says the code is
  modified, **Apply** (Cmd/Ctrl+Enter or +S) makes the sound again, Revert brings back the code it
  was made from; a change not applied is kept per sound while another is shown. The waveform, the views and playback follow an Apply. A syntax error is underlined from the
  parse, a run's error marked on its line (from the stack) and said under the editor; a peak
  above 1 is said too (it clips when exported). Made again, the sound keeps its effects
  (applied again in order, their ranges scaled to a new rate, clamped to the new length); its
  edits (cut, paste…), which held the old audio, are dropped and said so; the undo history
  starts again. The panel's heading says the language (a **JavaScript** tag, its tooltip the contract of `signal`). The code to start from is the sidebar's: each of the synthetic data opens as a sound with its code (no list in the panel). **Copy link**: the page's address with the
  sound's whole project in it (its code as typed, effects, markers, views: see A project saved, shared and opened again).
  The project's JSON (Code view) carries the formula, and applying a changed one makes the
  sound again.
- **The recipe** (the processing list as JSON) opens from the Menu in a dialog.

### Look

- **One monospace face everywhere** (`--mono` = `--sans`), 12.5 px,
  `font-variant-numeric: tabular-nums`.
- Tokens in `app.css`: `--bg --side --surface --text --muted --faint --track --line
  --accent --hot --ok --warn --radius --shadow`, in light and dark.
  - Themes (`theme.svelte.js` `THEMES`, picked from the sidebar's theme menu with a swatch each, or
    cycled by the command): as the system, light, dark, then four **instrument panels** of
    science-fiction films — HUD (cyan), Nostromo (amber), Phosphor (green), Mono (black and white, red
    kept for alarms). `data-theme` on `<html>` sets the tokens; `data-hud` the panels' shared
    decoration: radius 2 px, a grid behind the middle, faint scan lines, corner brackets on the
    cards, tracked capitals for headings, a glow on what draws data. Each theme has its map, the views' default
    (`colormap.js` `themeMap`: azure for light and dark; ice, amber, phosphor, grey for the panels). No motion. A theme change bumps
    `theme.rev`: `draw.js` `prepare` reads it, so every canvas draws again, and the session's version.
- **One accent color**; `--accent-soft` = 16 % of the accent. Text on the accent is dark
  or white depending on its luminance.
- Surfaces come in two steps with hairlines. Card radius is 12 px and control radius
  7 px. Toolbar controls are 30 px high.
- Waveform: drawn in the accent color. The selection is `--accent-soft`, the playhead a
  `--text` line, and clipped samples are marked in `--hot`.

### Interface rules

- **One component per kind of control, used everywhere.**

  | Component   | Used for                                          |
  |-------------|---------------------------------------------------|
  | `Seg`       | a mode among a few words (fade curve: linear / log / S) |
  | `Param`     | label · control · value in its unit (a `Select` past four choices) |
  | `Select`    | a choice in a list (never the browser's `<select>`: drawn by each browser its own way). A button and its list in the theme's colours, the list a popover over the page; groups, a placeholder for a list that only acts; a select's keys |
  | `Menu`      | every menu (the top bar's, Open a sound, the theme). Its list is a popover over the page, kept inside the window: never clipped by a narrow panel |
  | `Icon`      | 16×16 SVG paths named in `lib/icons.js`           |

- **Every action is written once** (`lib/commands.js`): the Menu, the command palette, the
  editor card's head and the selection bar take their label, icon, key, action and enabled
  state from it; `App.svelte` binds the keys to the same session functions.
- **Formats once** (`lib/timefmt.js`): times, rates, channels and frequencies read the same
  everywhere, and a frequency typed reads the same everywhere (`parseFreq`: 1500, 1.5k,
  1,5 kHz — the effects' settings, the markers, a data rate; what a setting shows types back).
  **Canvases once** (`lib/draw.js`): sized in device pixels, the theme's colours, the envelope,
  a marker's line, span and name tag. **Logic out of the components and the session when it
  is pure** (`markers.js`, `codeplan.js`, `palette.js`, `eqcurve.js`, `units.js`…), each with its Node test;
  the session keeps the state and says what happened.
- **Little text on screen**: what is shown is values, units and readouts; an explanation is
  the tooltip of what it explains (a setting, a button, a label), never a paragraph under it.
  An empty list says so in two words ("No marker"). Choices in the panels size their buttons to their
  labels (`.seg.wide`), labels kept short (Selection / All / Ranges).
- **The ☰ menu holds what has no button of its own**: the project as JSON, the recipe, revert,
  the palette, the shortcuts, the links (opening, recording, undo, closing and the theme have
  their buttons).
- **Settings** (`Settings.svelte`: the cog at the bottom left, a small panel above it, remembered):
  **Record** from the microphone (which one: `engine.microphones()`, named once the page may
  record; '' the default) or the **system sound** (`getDisplayMedia` with `systemAudio: 'include'`:
  the person picks the screen or a tab and ticks Share audio; the image is not kept; stopping
  the share stops the recording; offered in Chromium browsers only, `CAN_RECORD_SYSTEM`); the
  Record button and menu item say which (`recordLabel`). **Sounds**: kept for the next visit or
  forgotten (see Kept for the next visit). **Times** in m:ss.ms or samples.
- **The page's CSS** in `app.css` (the inspector's `.insp` block, `.ibtn`, `.readchip`…); a
  component keeps only what is its own.
- Tables (`.dt`): the shortcuts, the recipe.
- Number settings (`Param`, `lib/slider.js`): drag the label sideways to scrub (Shift: finer),
  click the value to type it, double-click the label or the slider to reset; Shift while
  dragging a slider is 10× finer, the arrows step.
- Every button has a tooltip naming its shortcut. `?` opens the shortcuts sheet; ⌘K the
  command palette. `Escape` closes any dialog, else clears the selection.
- Space plays/stops everywhere except where a control needs the key
  (`keyIsForControl()` in `lib/keys.js`).
- Undo: the changes of one effect in a row (a slider moving, a point dragged) are one step;
  a crop command is one step (`#change` in `session.svelte.js`).
- Preferences go through `remembered()` / `remember()` (`lib/prefs.js`, `localStorage`
  behind `try/catch`). Audio never goes in the URL; the open sounds are kept by the engine worker (`store.js`).
- Short feedback (exported, error) is shown as a toast.
- Everything is in English.

## Keyboard shortcuts (`Mod` = Ctrl on Windows/Linux, Cmd on macOS)

| Key                     | Action                                 |
|-------------------------|----------------------------------------|
| `Space`                 | Play / stop                            |
| `Mod+X` / `C` / `V`     | Cut / copy / paste                     |
| `Delete`, `Backspace`   | Delete the marker picked, else the selection |
| `Mod+Z` / `Mod+Shift+Z` | Undo / redo                            |
| `Mod+A`                 | Select all                             |
| `+` / `-`               | Zoom in / out                          |
| `←` / `→`               | The cursor a step (a fiftieth of the view); with `Alt` or `Ctrl`: to the next marker or beat |
| `Shift` + `←` `→` `Home` `End` | Select from the cursor, as in a text (`session.moveTo`, `nudge`) |
| `Home` / `End`          | Go to start / end                      |
| `Page Up` / `Page Down` | The view one screen back / on          |
| `.`                     | The last effect again, as it was left  |
| `R`                     | Start / stop recording (a new sound)   |
| `O` / `P` / `V` / `K`   | Right panel: Source / Effects / View / Markers |
| `M`                     | A marker at the cursor (a selection: an interval) |
| `B` (held)              | Before: no effect, heard and drawn     |
| `C`                     | Loop on / off                          |
| Alt-click an effect's eye | That effect alone (Escape ends)      |
| `Mod+K`                 | Command palette                        |
| `T`                     | Trim: keep only the selection          |
| `0`                     | Zoom to the whole sound                |
| `Mod+E`                 | Export                                 |
| `?`                     | Shortcuts sheet                        |
| an effect's letter      | Add it (`G` gain, `N` normalize, `E` EQ, `D` denoise, `L` loudness…) |
| `Escape`                | Close the dialog, clear the selection  |

## Performance budgets

- Initial load (JS + CSS + WASM, gzipped): **< 1 MB** (today about 120 KB). Lazy-load anything optional
  (Opus fallback, analysis).
- Reassigned tiles cost 2 (classical) to 3 (Levenberg-Marquardt) complex FFTs per column: keep
  them interactive at screen resolution (one frame per column).
- Time to interactive on a mid-range laptop: **< 1 s**.
- Timeline edits (cut/paste/delete/undo): **< 16 ms**.
- Spectrogram: the first coarse tile of the visible range appears in **< 100 ms**, and
  scroll/zoom never freezes the UI. The CWT may be slower but must be progressive and
  cancellable.
- Memory: PCM stays in WASM memory as `f32`. MVP target is files up to about 1 h mono /
  30 min stereo at 48 kHz. Warn the user before importing anything much larger.

## Rules for Claude

- **Keep the WASM boundary coarse.** Never call across JS↔WASM per sample. Pass buffers
  through `w_alloc`, and use transferables between threads.
- `lib.rs` holds only `w_*` wrappers. Logic lives in plain Rust modules that can be
  tested with `cargo test`.
- No `unwrap()`/`expect()` on paths reachable from JS (sorting floats: `partial_cmp(..).unwrap_or(Equal)`).
  Errors are returned as codes, with
  the message available from `w_last_error()`, and shown as a toast.
- **Every DSP/analysis function gets unit tests** on known signals (silence, impulse,
  sine of known frequency/amplitude, DC). Pitch detection has a stated tolerance. Check
  for no NaN/Inf and for deterministic output.
- Analysis tests on known signals. Each test states its tolerance.
  - A sine lands on the right FFT bin with the expected amplitude for each window.
  - Parseval holds.
  - STFT + overlap-add resynthesis is identity under COLA.
  - A linear chirp appears as a straight line in the spectrogram.
  - The CWT of a sine peaks at the matching scale.
  - CQT bins line up with equal-tempered notes.
- Any new ABI function is exercised in `web/test_wasm.mjs`.
- No new dependency (crate or npm) without saying why and what it adds to the bundle.
- Never block the main thread. Show progress for anything over about 100 ms.
- Svelte 5 runes only (`$state`, `$derived`, `$effect`, `$props`).
- Each file starts with a 2–3 line comment saying what it does and how it fits.
- Check browser support for APIs (WebCodecs, AudioWorklet…) on MDN/caniuse, and
  feature-detect at runtime.
- Small steps. `just check` must pass before handing back.

## Status

- [x] Engine: timeline, undo/redo, peaks, WAV in/out, resampling, catalog of 8 effects,
  recipe, Ogg Opus muxer (26 Rust tests)
- [x] Analysis: the a_* ABI over tfr, Welch spectrum (2 Rust tests)
- [x] Web: the sounds on the left (open sounds, synthetic data made by code), the effects on the right (a stack, each
  editable after the fact and on / off), representations as tabs under the waveform, record, play,
  export WAV / Opus / recipe, themes, shortcuts
- [x] Sounds from a formula: signal(t) in JavaScript, run apart in a worker, made again on Apply, the synthetic data to start from, shared by a link
- [x] The open sounds kept in the browser's storage and back at the next visit (OPFS; effects done again)
- [x] Offline and installable (a service worker caching each build whole, a manifest)
- [x] Analyses in their own workers (1 to 4), a tile shared between them
- [ ] Recipe replay on other files (batch)
- [x] tfr library: STFT, reassignment (classical, Levenberg-Marquardt), synchrosqueezing,
  tiles, test signals, Rényi entropy (28 tests + doctest); wired into the viewer
- [x] CWT (Morlet), synchrosqueezed CWT, pseudo and smoothed pseudo Wigner-Ville, cost model
  with per-method calibration and a budget in the viewer
- [x] EMD, EEMD, CEEMDAN + Hilbert-Huang spectrum: the modes' lanes, the HHT as a method, the
  Empirical modes effect; validated against PyEMD to 1e-15
- [x] Instantaneous amplitude and frequency of one component (a band): analytic signal, Teager-Kaiser (DESA-1)
- [ ] CQT, other Cohen kernels, zeros
- [x] Cross-validation of every tfr method against Python references (71 checks, REPORT.md)
- [ ] Side-by-side comparison of two representations; Python bindings (PyO3) for tfr
- [x] Silence removal (the Remove silences effect), F0 detection (pYIN) and its notes as a MIDI file
- [x] Several notes at once (a sparse harmonic model, stiff strings): a view, and chords as a MIDI file
- [x] Tempo and beats (onset strength, autocorrelation, dynamic programming); to compare with librosa
- [ ] Spectral editing (select a time-frequency box, attenuate)
- [ ] libopus fallback, OPFS paging for very long files, touch gestures

## Git conventions

- Everything in English: code, comments, docs, commits.
- Conventional Commits (`feat(engine): add peak pyramid`, `fix(ui): …`), one logical
  change per commit, and the message says why.
