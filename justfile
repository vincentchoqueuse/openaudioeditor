# justfile — the project's verbs (`just` lists them). The engines are Rust crates compiled to
# wasm32-unknown-unknown; the web app is Vite + Svelte in web/ui. Once: `just setup`.

wasm_dir := "target/wasm32-unknown-unknown/release"

# list the tasks
default:
    @just --list

# once: the wasm target and the web app's packages
setup:
    rustup target add wasm32-unknown-unknown
    npm --prefix web/ui install

# editor.wasm + analysis.wasm (then wasm-opt -Oz when binaryen is installed)
wasm:
    cargo build --release --target wasm32-unknown-unknown
    @if command -v wasm-opt >/dev/null; then for f in editor analysis; do wasm-opt -Oz {{wasm_dir}}/$f.wasm -o {{wasm_dir}}/$f.wasm; done; fi
    @ls -l {{wasm_dir}}/editor.wasm {{wasm_dir}}/analysis.wasm

# the dev server, http://localhost:5173
web: wasm
    npm --prefix web/ui run dev

# the static site in web/ui/dist
web-dist: wasm
    npm --prefix web/ui run build

# unit tests (Rust) and the smoke test of the real wasm under Node
test: wasm
    cargo test
    node web/test_wasm.mjs
    node web/test_eq_curve.mjs
    node web/test_dyn_curve.mjs
    node web/test_generator.mjs
    node web/test_units.mjs
    node web/test_markers.mjs
    node web/test_codeplan.mjs
    node web/test_palette.mjs
    node web/test_midi.mjs
    node web/test_store.mjs
    node web/test_sw.mjs

# tfr against Python references (NumPy, SciPy, librosa, ssqueezepy, PyWavelets, TFTB):
# writes tfr/validation/REPORT.md. Once: pip install -r tfr/validation/requirements.txt
tfr-validate:
    cargo build --release -p tfr --example dump
    python3 tfr/validation/validate.py

# the filter designer (engine/src/dsp/design) against scipy.signal: writes engine/validation/REPORT.md
filters-validate:
    cargo build --release -p editor --example design
    python3 engine/validation/filters.py

# tfr's speed against the same references, one thread each: writes tfr/validation/BENCH.md
tfr-bench:
    cargo build --release -p tfr --example dump
    python3 tfr/validation/bench.py

# what each analysis costs on the real analysis.wasm, one thread, under Node (other builds: pass their directories)
analysis-bench *dirs: wasm
    node web/bench_analysis.mjs {{dirs}}

# everything that must pass before handing back
check:
    cargo fmt --all -- --check
    cargo clippy --all-targets -- -D warnings
    just test
    npm --prefix web/ui run build

# remove build outputs
clean:
    cargo clean
    rm -rf web/ui/dist
