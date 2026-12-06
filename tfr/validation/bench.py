"""Speed of tfr against the Python references of validate.py, on the same signals and settings: PyEMD (EMD, EEMD,
CEEMDAN), SciPy (Hilbert), librosa (reassigned spectrogram), ssqueezepy (synchrosqueezed STFT) and the TFTB's port
(pseudo Wigner-Ville). tfr natively (the dump example, timed inside the process: no start-up, no I/O) and, for the
decompositions, as WebAssembly in Node (analysis.wasm, what the editor runs). Median of several runs after a warm-up;
everything on one thread (tfr has one; the references' thread pools and ssqueezepy's parallel mode are switched off),
so the ratios compare the code, not the cores.

Run from the repository root, after `cargo build --release -p tfr --example dump` and `just web` (for the WASM rows):
    python3 tfr/validation/bench.py      → tfr/validation/BENCH.md
"""

import os

for k in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "NUMBA_NUM_THREADS"):
    os.environ[k] = "1"
os.environ["SSQ_PARALLEL"] = "0"

import importlib.metadata
import json
import platform
import subprocess
import time

import numpy as np

from validate import DUMP, HERE, ROOT, chirp, pyemd, tftb_compat

ROWS = []


def ours(cmd, x, *args, runs=5):
    """tfr's median time in ms (TFR_BENCH), and its output."""
    p = subprocess.run(
        [str(DUMP), cmd, *map(str, args)],
        input=np.asarray(x, "<f8").tobytes(),
        capture_output=True,
        check=True,
        env={**os.environ, "TFR_BENCH": str(runs)},
    )
    ms = float(p.stderr.decode().split("bench ")[1].split()[0])
    a = np.frombuffer(p.stdout, "<f8")
    return ms, a[2:].reshape(int(a[0]), int(a[1]))


def theirs(f, runs=5):
    """A reference's median time in ms, after a warm-up run (imports, JIT), and its last output."""
    out = f()
    times = []
    for _ in range(runs):
        t = time.perf_counter()
        out = f()
        times.append((time.perf_counter() - t) * 1e3)
    return float(np.median(times)), out


def row(group, what, ref_name, ms_ref, ms_tfr, ms_wasm=None, same=""):
    ROWS.append(
        {
            "group": group,
            "what": what,
            "ref": ref_name,
            "ms_ref": ms_ref,
            "ms_tfr": ms_tfr,
            "ms_wasm": ms_wasm,
            "same": same,
        }
    )
    wasm = f"{ms_wasm:9.1f}" if ms_wasm is not None else " " * 9
    print(f"{group:10s} {what:44s} {ref_name:26s} {ms_ref:9.1f} {ms_tfr:9.1f} {wasm} ×{ms_ref / ms_tfr:6.1f}")


def wasm_times(jobs):
    """Each job {x, o, runs} decomposed by analysis.wasm in Node → median ms each."""
    api = (ROOT / "web" / "ui" / "public" / "wasm-api.js").as_posix()
    wasm = (ROOT / "web" / "ui" / "public" / "analysis.wasm").as_posix()
    if not os.path.exists(wasm):
        return [None] * len(jobs)
    script = f"""
import {{ readFileSync }} from 'node:fs';
import {{ instantiate, Analysis }} from '{api}';
const an = new Analysis(await instantiate(readFileSync('{wasm}')));
const jobs = JSON.parse(readFileSync(0, 'utf8'));
const out = [];
for (const j of jobs) {{
  const x = Float32Array.from(j.x);
  an.emd(x, j.o);
  const t = [];
  for (let i = 0; i < j.runs; i++) {{ const t0 = performance.now(); an.emd(x, j.o); t.push(performance.now() - t0); }}
  t.sort((a, b) => a - b);
  out.push(t[t.length >> 1]);
}}
console.log(JSON.stringify(out));
"""
    p = subprocess.run(
        ["node", "--input-type=module", "-e", script],
        input=json.dumps([{**j, "x": list(map(float, j["x"]))} for j in jobs]),
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(p.stdout)


def decompositions():
    from PyEMD import CEEMDAN, EEMD

    rate = 48000
    t = np.arange(rate) / rate
    rng = np.random.default_rng(3)
    audio = {
        "1 s at 48 kHz: chirp + 100 Hz + noise": 0.5 * np.sin(2 * np.pi * (300 * t + 4000 * t * t))
        + 0.3 * np.sin(2 * np.pi * 100 * t)
        + 0.05 * rng.standard_normal(rate),
        "1 s at 48 kHz: white noise": rng.standard_normal(rate),
    }
    jobs, pending = [], []
    for name, x in audio.items():
        for stop, label, kw, code in [
            ("fixe:10", "EMD, 10 siftings", {"FIXE": 10}, {"sift": 1, "k": 10}),
            ("snum:4", "EMD, S-number 4", {"FIXE_H": 4}, {"sift": 2, "k": 4}),
        ]:
            ms_ref, ref = theirs(lambda kw=kw, x=x: pyemd(**kw).emd(x), runs=3)
            ms_tfr, mine = ours("emd", x, stop, 2, runs=5)
            same = "same modes" if mine.shape == ref.shape and np.max(np.abs(mine - ref)) < 1e-9 else "differ"
            pending.append(("EMD", f"{label}, {name}", "PyEMD EMD", ms_ref, ms_tfr, same))
            jobs.append({"x": x, "o": {"kind": 0, **code}, "runs": 5})

    n, trials = 8192, 20
    x = audio["1 s at 48 kHz: chirp + 100 Hz + noise"][:n]
    noises = np.random.default_rng(5).standard_normal((trials, n))

    def ceemdan():
        c = CEEMDAN(trials=trials, epsilon=0.2, parallel=False)
        c.EMD = pyemd(FIXE=10)
        c.range_thr, c.total_power_thr = -1.0, -1.0
        c.generate_noise = lambda scale, size: noises * scale
        return c.ceemdan(x)

    ms_ref, ref = theirs(ceemdan, runs=1)
    ms_tfr, mine = ours("ceemdan", np.concatenate([x, noises.ravel()]), "fixe:10", trials, 0.2, runs=3)
    same = "same modes" if mine.shape == ref.shape and np.max(np.abs(mine - ref)) < 1e-9 else "differ"
    pending.append(("CEEMDAN", f"20 trials, ε = 0.2, 10 siftings, {n} samples", "PyEMD CEEMDAN", ms_ref, ms_tfr, same))
    jobs.append({"x": x, "o": {"kind": 2, "sift": 1, "k": 10, "trials": trials, "noise": 0.2}, "runs": 3})

    def eemd():
        e = EEMD(trials=trials, noise_width=0.2 * np.std(x) / (np.max(x) - np.min(x)), parallel=False)
        e.EMD = pyemd(FIXE=10)
        return e.eemd(x)

    ms_ref, _ = theirs(eemd, runs=1)
    scaled = noises * 0.2 * np.std(x)
    ms_tfr, _ = ours("eemd", np.concatenate([x, scaled.ravel()]), "fixe:10", trials, runs=3)
    pending.append(("EEMD", f"20 trials, ε = 0.2, 10 siftings, {n} samples", "PyEMD EEMD", ms_ref, ms_tfr, "same work"))
    jobs.append({"x": x, "o": {"kind": 1, "sift": 1, "k": 10, "trials": trials, "noise": 0.2}, "runs": 3})

    for (group, what, ref_name, ms_ref, ms_tfr, same), ms_wasm in zip(pending, wasm_times(jobs)):
        row(group, what, ref_name, ms_ref, ms_tfr, ms_wasm, same)


def time_frequency():
    import librosa
    import scipy.signal
    import ssqueezepy as sq
    from scipy.signal import windows as sw

    tftb_compat()
    from tftb.processing import PseudoWignerVilleDistribution

    x = chirp(48000, 0.01, 0.4) + 0.3 * np.cos(2 * np.pi * 0.05 * np.arange(48000))

    ms_ref, _ = theirs(lambda: scipy.signal.hilbert(x, 65536))
    ms_tfr, _ = ours("hilbert", x, runs=9)
    row("Hilbert", "analytic signal, 48000 samples (FFT 65536)", "scipy.signal.hilbert", ms_ref, ms_tfr, same="same")

    n, hop = 1024, 256
    kw = {
        "sr": 1,
        "n_fft": n,
        "hop_length": hop,
        "window": "hann",
        "center": True,
        "pad_mode": "constant",
        "fill_nan": True,
    }
    ms_ref, _ = theirs(lambda: librosa.reassigned_spectrogram(x, **kw))
    ms_tfr, _ = ours("reassign", x, "hann", n, n, hop, -1)
    row("Reassign", "reassigned spectrogram, 48000 samples, 1024 / 256", "librosa", ms_ref, ms_tfr, same="same")

    xs = x[:8192]
    h = sw.hann(256, sym=False)
    ms_ref, _ = theirs(lambda: sq.ssq_stft(xs, window=h, n_fft=256, win_len=256, hop_len=1, padtype="zero"))
    ms_tfr, _ = ours("sst", xs, "hann", 256, 256, 1)
    row(
        "SST",
        "synchrosqueezed STFT, 8192 samples, 256, hop 1",
        "ssqueezepy ssq_stft",
        ms_ref,
        ms_tfr,
        same="tfr also inverts",
    )

    xw = x[:1024]
    z = scipy.signal.hilbert(xw)
    hw = sw.hann(128, sym=False)
    ms_ref, _ = theirs(
        lambda: PseudoWignerVilleDistribution(z, timestamps=np.arange(len(z)), n_fbins=128, fwindow=hw[1:]).run(),
        runs=3,
    )
    ms_tfr, _ = ours("wvd", xw, "hann", 128, 0, 1)
    row(
        "Wigner-Ville",
        "pseudo WV, 1024 samples, lag 128, every sample",
        "tftb (Python port)",
        ms_ref,
        ms_tfr,
        same="same grid",
    )


def wasm_calls(jobs):
    """Each job {kind, x, o, runs}: an Analysis method of analysis.wasm in Node ('pyin': x, rate; 'subspace': x)
    → median ms each."""
    api = (ROOT / "web" / "ui" / "public" / "wasm-api.js").as_posix()
    wasm = (ROOT / "web" / "ui" / "public" / "analysis.wasm").as_posix()
    if not os.path.exists(wasm):
        return [None] * len(jobs)
    script = f"""
import {{ readFileSync }} from 'node:fs';
import {{ instantiate, Analysis }} from '{api}';
const an = new Analysis(await instantiate(readFileSync('{wasm}')));
const jobs = JSON.parse(readFileSync(0, 'utf8'));
const out = [];
for (const j of jobs) {{
  const x = Float32Array.from(j.x);
  const run = j.kind === 'pyin' ? () => an.pyin(x, j.rate, j.o) : () => an.subspace(x, j.o);
  run();
  const t = [];
  for (let i = 0; i < j.runs; i++) {{ const t0 = performance.now(); run(); t.push(performance.now() - t0); }}
  t.sort((a, b) => a - b);
  out.push(t[t.length >> 1]);
}}
console.log(JSON.stringify(out));
"""
    p = subprocess.run(
        ["node", "--input-type=module", "-e", script],
        input=json.dumps([{**j, "x": list(map(float, j["x"]))} for j in jobs]),
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(p.stdout)


def pitch_and_lines():
    import librosa
    import spectrum

    from validate import covariance_ref, pitch_signals, tones

    pending, jobs = [], []
    # pYIN: 10 s of a melody (steady, vibrato, glide, a gap) at 22050 Hz
    sr = 22050
    x = np.tile(pitch_signals(sr)["melody (steady, vibrato, glide, gap)"], 5)
    for frame in (2048, 1024):
        ms_ref, f0 = theirs(
            lambda frame=frame: librosa.pyin(
                x, fmin=65.0, fmax=2000.0, sr=sr, frame_length=frame, hop_length=frame // 4
            )[0],
            runs=3,
        )
        ms_tfr, o = ours("pyin", x, sr, 65.0, 2000.0, frame, frame // 4, runs=3)
        same = (
            "same path"
            if np.array_equal(np.isnan(o[0]), np.isnan(f0)) and np.nanmax(np.abs(o[0] - f0)) < 1e-9
            else "differs"
        )
        pending.append(("pYIN", f"10 s at 22050 Hz, C2–2 kHz, frame {frame}", "librosa.pyin", ms_ref, ms_tfr, same))
        jobs.append(
            {
                "kind": "pyin",
                "x": x,
                "rate": sr,
                "o": {"fmin": 65.0, "fmax": 2000.0, "frame": frame, "hop": frame // 4},
                "runs": 3,
            }
        )

    # subspace methods on 16384 samples: three tones (two 0.03 rad apart) in noise
    xs = tones(16384, [(0.80, 0.0, 1.0, 0.3), (0.83, 0.0, 0.7, -1.0), (2.0, 0.0, 0.5, 2.0)], 0.05)
    nfft = 8192
    for m in (32, 64):
        r = 6

        def music_np(m=m, r=r):
            en = np.linalg.eigh(covariance_ref(xs, m))[1][:, : m - r]
            return m / np.sum(np.abs(np.fft.rfft(en, nfft, axis=0)) ** 2, axis=1)

        ms_ref, _ = theirs(music_np)
        ms_tfr, _ = ours("music", xs, m, r, nfft)
        pending.append(
            (
                "MUSIC",
                f"pseudospectrum, m = {m}, 16384 samples, {nfft} bins",
                "NumPy (LAPACK eigh, FFT)",
                ms_ref,
                ms_tfr,
                "same",
            )
        )
        ms_ref, _ = theirs(lambda m=m, r=r: spectrum.eigen(xs, m - 1, NSIG=r, method="music", NFFT=nfft), runs=3)
        pending.append(
            (
                "MUSIC",
                f"pseudospectrum, m = {m}, 16384 samples, {nfft} bins",
                "spectrum.eigen",
                ms_ref,
                ms_tfr,
                "same subspace",
            )
        )

        def root_np(m=m, r=r):
            en = np.linalg.eigh(covariance_ref(xs, m))[1][:, : m - r]
            cm = en @ en.T
            return np.roots(np.array([np.trace(cm, offset=k) for k in range(m - 1, -m, -1)]))

        ms_ref, _ = theirs(root_np)
        ms_tfr, _ = ours("rootmusic", xs, m, r)
        pending.append(
            (
                "root-MUSIC",
                f"m = {m}, 16384 samples (degree {2 * m - 2})",
                "NumPy (eigh, numpy.roots)",
                ms_ref,
                ms_tfr,
                "same lines",
            )
        )

        def esprit_np(m=m, r=r):
            us = np.linalg.eigh(covariance_ref(xs, m, False))[1][:, -r:]
            vt = np.linalg.svd(np.hstack([us[:-1], us[1:]]))[2].T
            ev = np.linalg.eigvals(-vt[:r, r:] @ np.linalg.inv(vt[r:, r:]))
            ev = ev[np.angle(ev) > 0]
            t = np.arange(len(xs))
            cols = np.column_stack([f(np.angle(e) * t) * np.abs(e) ** t for e in ev for f in (np.cos, np.sin)])
            return np.linalg.lstsq(cols, xs, rcond=None)[0]

        ms_ref, _ = theirs(esprit_np)
        ms_tfr, _ = ours("esprit", xs, m, r, 0)
        pending.append(
            (
                "ESPRIT",
                f"TLS + amplitudes, m = {m}, 16384 samples",
                "NumPy (eigh, SVD, lstsq)",
                ms_ref,
                ms_tfr,
                "same lines",
            )
        )

    # dense linear algebra against LAPACK (OpenBLAS), one thread
    rng = np.random.default_rng(1)
    lin = []
    for n in (64, 128, 256):
        a = rng.standard_normal((n, n))
        a = a + a.T
        ms_ref, _ = theirs(lambda a=a: np.linalg.eigh(a))
        ms_tfr, _ = ours("eigh", a.ravel(), n)
        lin.append(
            ("linalg", f"symmetric eigenvectors, {n} × {n}", "numpy.linalg.eigh (LAPACK)", ms_ref, ms_tfr, "same")
        )
    g = rng.standard_normal((64, 64))
    ms_ref, _ = theirs(lambda: np.linalg.eigvals(g))
    ms_tfr, _ = ours("eigvals", g.ravel(), 64)
    lin.append(("linalg", "eigenvalues, general 64 × 64", "numpy.linalg.eigvals (LAPACK)", ms_ref, ms_tfr, "same"))
    c = rng.standard_normal(127)
    ms_ref, _ = theirs(lambda: np.roots(c))
    ms_tfr, _ = ours("roots", c)
    lin.append(("linalg", "roots, degree 126", "numpy.roots", ms_ref, ms_tfr, "same"))

    wt = wasm_calls(jobs)
    for args, w in zip(pending[:2], wt[:2]):
        row(*args[:5], w, args[5])
    for args in pending[2:]:
        row(*args[:5], None, args[5])
    for args in lin:
        row(*args[:5], None, args[5])


def report():
    import librosa
    import PyEMD
    import scipy
    import ssqueezepy

    node = subprocess.run(["node", "--version"], capture_output=True, text=True, check=True).stdout.strip()
    lines = [
        "# tfr — speed against the Python references",
        "",
        "Written by `bench.py`. Median times in ms, one thread on each side; ×: how many times faster tfr runs",
        "natively. The WASM column is analysis.wasm in Node, what the editor runs (f32 in, f64 inside).",
        "",
        f"Machine: {platform.machine()}, {os.cpu_count()} cores, {platform.platform()}. Python {platform.python_version()},",
        f"NumPy {np.__version__}, SciPy {scipy.__version__}, PyEMD {PyEMD.__version__}, librosa {librosa.__version__},",
        f"ssqueezepy {ssqueezepy.__version__}, spectrum {importlib.metadata.version('spectrum')}, Node {node}.",
        "",
        "| | Computation | Reference | ref. ms | tfr ms | tfr WASM ms | × | |",
        "|---|---|---|---:|---:|---:|---:|---|",
    ]
    for r in ROWS:
        wasm = f"{r['ms_wasm']:.1f}" if r["ms_wasm"] is not None else ""
        lines.append(
            f"| {r['group']} | {r['what']} | {r['ref']} | {r['ms_ref']:.1f} | {r['ms_tfr']:.1f} | {wasm} | "
            f"{r['ms_ref'] / r['ms_tfr']:.1f} | {r['same']} |"
        )
    lines += [
        "",
        "- EMD: PyEMD set as in validate.py (simple extrema, not-a-knot cubic splines, 2 mirrored extrema): the",
        '  same computation, checked mode by mode ("same modes"). EEMD: PyEMD draws its own noises, the same',
        "  number of decompositions.",
        "- Each side computes what the other does, or more on tfr's side: its reassignment dump also writes the",
        "  reassigned positions, its synchrosqueezing also inverts.",
        "- pYIN: the same path as librosa (validate.py checks it to 1e-15); librosa's Viterbi is compiled by numba.",
        "- Subspace methods: the NumPy forms of validate.py (LAPACK eigh / SVD / eigvals, numpy.roots) and the",
        "  `spectrum` package. tfr's MUSIC evaluates its pseudospectrum from one FFT of the noise projector's diagonal",
        "  sums instead of one per noise eigenvector.",
        "- Dense linear algebra: tfr's own small solvers (EISPACK's algorithms) against LAPACK with OpenBLAS; they are",
        "  written for the subspace methods' sizes (m ≤ 128), where the time goes to the covariance.",
    ]
    (HERE / "BENCH.md").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    print(f"{'':10s} {'':44s} {'reference':26s} {'ref ms':>9s} {'tfr ms':>9s} {'wasm ms':>9s}")
    decompositions()
    time_frequency()
    pitch_and_lines()
    report()
    print("report:", HERE / "BENCH.md")
