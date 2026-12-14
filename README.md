# OpenAudioEditor by Choc

A fast audio editor that runs in the browser: open a URL, drop a file, edit, export. The engine is Rust compiled to
WebAssembly, the interface Svelte; nothing is installed and no audio leaves your computer.

- **Non-destructive editing**: cut, copy, paste, delete, trim, crop, unlimited undo/redo; the original audio is
  never changed (an edit list over immutable sources).
- **Effects from a JSON catalog**, each editable after the fact and switched on or off: gain, fades, normalize,
  loudness (ITU-R BS.1770), denoise, de-hum, low / high cut, band pass / stop, equalizer, compressor, limiter, a
  filter designer (IIR and linear-phase FIR), stereo tools, spectral editing, empirical modes. The engine describes
  each effect and its parameters; the interface is generated from that description.
- **See the sound**: waveform down to the samples, Welch spectrum, cepstrum, and time-frequency views from the
  [tfr](tfr/README.md) library: spectrogram, reassigned spectrogram, synchrosqueezing, scalogram, the Cohen class
  (Wigner-Ville, Choi-Williams, Born-Jordan), the Hilbert-Huang spectrum, pitch and notes (pYIN for one voice, a harmonic model for several notes at once; exported as MIDI), tempo and beats; the
  instantaneous amplitude and frequency of one component (Hilbert, Teager-Kaiser).
- **Sounds from anywhere**: audio files, a video's sound, tables and NumPy arrays, the microphone, or a formula in JavaScript.
- **Where you left off**: the open sounds, with their edits, effects and markers, are kept in the browser's own
  storage and back at the next visit (nothing is uploaded; Settings turn it off).
- **Offline**: once opened, the page works with no network and can be installed as an app.
- **Markers** at a time, over an interval or over a band of frequencies, exported as JSON.
- **Recipe**: every edit is recorded as JSON (Recipe view, export).
- **Export** WAV (16/24-bit with dither, 32-bit float) and Opus (WebCodecs, Ogg muxed in Rust).

```
engine/     Rust → editor.wasm    timeline, undo, peaks, effects catalog, filter design, WAV, Ogg (w_* C ABI)
tfr/        Rust library          time-frequency representations, no dependency (see tfr/README.md)
analysis/   Rust → analysis.wasm  the a_* C ABI over tfr (tiles, spectrum, modes, pitch), lazy-loaded
web/ui/     Svelte + Vite         the page; public/ holds the workers, the worklets and wasm-api.js
```

## Build

```sh
brew install just            # or cargo install just
just setup                   # rustup target add wasm32-unknown-unknown + npm install
just web                     # builds both .wasm, then http://localhost:5173
just check                   # fmt, clippy, Rust tests, wasm smoke test under Node, web build
just web-dist                # static site in web/ui/dist (deployed by .github/workflows/pages.yml)
```

See [CLAUDE.md](CLAUDE.md) for the architecture, the rules and the roadmap. The interface follows
[OASynth](https://github.com/vincentchoqueuse/openaudiosynth)'s.

## Licence

MIT (`LICENSE`). The Rust code has no third-party dependency. The algorithms ported from permissively licensed
projects (SciPy, PyEMD, librosa) keep their notices: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and
`LICENSES/`. No audio file is included: the sounds the page offers are computed from formulas.
