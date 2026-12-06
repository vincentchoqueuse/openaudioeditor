# web — the browser app

`ui/` is a Vite + Svelte 5 app in plain JavaScript. The engines are not bundled: `vite.config.js` serves
`editor.wasm` and `analysis.wasm` from `target/wasm32-unknown-unknown/release` in development and emits them next to
the app in the build.

- `ui/public/wasm-api.js`: `Editor` and `Analysis`, the JavaScript side of the raw C ABIs (no glue code). Shared by
  the worker and the Node tests.
- `ui/public/engine-worker.js`: owns the editor engine and every PCM buffer; answers the page's requests; renders
  playback ahead into the player worklet's port; plans the analyses and hands them out; encodes Opus with WebCodecs.
- `ui/public/analysis-worker.js`: the analysis threads (1 to 4), each with its own analysis engine; a tile's columns
  are shared between them.
- `ui/public/player-worklet.js`, `ui/public/recorder-worklet.js`: the audio thread, playing and capturing.
- `ui/src/lib/session.svelte.js`: the page's state and actions; `engine.js`: AudioContext, worker, decode, record.
- `test_wasm.mjs`: `node web/test_wasm.mjs` loads the real `.wasm` and runs an edit session, every effect of the
  catalog, the exports and a spectrogram of a chirp.
