"""Cross-validation of tfr against Python references.

Every method of the library is compared with
  * a NumPy implementation written from the definition, independent of tfr's algorithms (direct sums instead of
    FFTs, finite differences of the STFT phase instead of derived windows, time-domain wavelets instead of the
    frequency-domain recurrence, the full-signal analytic signal instead of the per-segment one), and
  * the established Python packages where they compute the same quantity: SciPy (STFT), librosa (reassigned
    spectrogram), ssqueezepy (synchrosqueezing, CWT), PyWavelets (CWT) and the Python port of the TFTB
    (reassigned spectrogram, pseudo and smoothed pseudo Wigner-Ville), PyEMD (EMD, EEMD, CEEMDAN).

Usage (from the repository root):
    cargo build --release -p tfr --example dump
    python3 tfr/validation/validate.py            # writes tfr/validation/REPORT.md and figures/

Each check prints one line and becomes a row of the report; the script exits with status 1 if a check fails.
"""

from __future__ import annotations

import argparse
import importlib.metadata
import pathlib
import subprocess
import sys
import time
import warnings

import numpy as np

warnings.filterwarnings("ignore")
HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
DUMP = ROOT / "target" / "release" / "examples" / "dump"


# --------------------------------------------------------------------------------------------------------------
# plumbing


def dump(cmd: str, x: np.ndarray, *args) -> np.ndarray:
    """Runs the tfr dump example on x and returns its matrix (complex when the command outputs pairs)."""
    out = subprocess.run(
        [str(DUMP), cmd, *map(str, args)], input=np.asarray(x, "<f8").tobytes(), capture_output=True, check=True
    ).stdout
    a = np.frombuffer(out, "<f8")
    rows, cols = int(a[0]), int(a[1])
    return a[2:].reshape(rows, cols)


def cplx(m: np.ndarray) -> np.ndarray:
    return m[..., 0::2] + 1j * m[..., 1::2]


def rel(a, b) -> float:
    """max |a − b| / max |b|"""
    return float(np.max(np.abs(np.asarray(a) - np.asarray(b))) / np.max(np.abs(b)))


ROWS: list[dict] = []
FAILED: list[str] = []


def check(group: str, what: str, reference: str, value: float, tol: float | None, unit: str = "", note: str = ""):
    """One comparison; tol None: informative (a fact about a reference, not a test of tfr)."""
    ok = tol is None or bool(np.isfinite(value) and value <= tol)
    ROWS.append(
        {
            "group": group,
            "what": what,
            "ref": reference,
            "value": value,
            "tol": tol,
            "unit": unit,
            "ok": ok,
            "note": note,
        }
    )
    flag = "info" if tol is None else "ok  " if ok else "FAIL"
    bound = "" if tol is None else f"≤ {tol:.0e}"
    print(f"{flag} {group:<14} {what:<52} vs {reference:<32} {value:10.3g} {bound} {unit}")
    if not ok:
        FAILED.append(f"{group}: {what} vs {reference}")


def fmt(v: float) -> str:
    return f"{v:.2g}" if v != 0 else "0"


# --------------------------------------------------------------------------------------------------------------
# signals (normalized frequencies in cycles / sample)

RNG = np.random.default_rng(7)


def chirp(n, f0, f1, amp=1.0, phi=0.3):
    t = np.arange(n)
    return amp * np.cos(2 * np.pi * (f0 * t + (f1 - f0) * t**2 / (2 * n)) + phi)


def test_signal(n=4096):
    """A linear chirp 0.04 → 0.30, a tone at 0.38, an impulse at 3n/4 and white noise at −60 dB."""
    x = chirp(n, 0.04, 0.30) + 0.5 * np.cos(2 * np.pi * 0.38 * np.arange(n) + 0.7)
    x[3 * n // 4] += 4.0
    return x + 1e-3 * RNG.standard_normal(n)


def chirp_if(n, f0, f1):
    return lambda t: 2 * np.pi * (f0 + (f1 - f0) * t / n)  # rad / sample


# --------------------------------------------------------------------------------------------------------------
# windows from SciPy, derivatives computed independently of tfr's formulas


def windows(kind: str, L: int):
    """h, t·h, h′, t²·h, t·h′, h″ on m = −L/2 … L/2 − 1. Cosine windows: SciPy's periodic window, differentiated
    spectrally (exact for a trigonometric polynomial); Gaussian: SciPy's window and its analytic derivatives."""
    from scipy.signal import windows as sw

    m = np.arange(L) - L // 2
    if kind.startswith("gauss:"):
        alpha = float(kind[6:])
        s = L / (2 * alpha)
        h = sw.gaussian(L, s, sym=False)
        d = -m / s**2 * h
        d2 = (m**2 / s**4 - 1 / s**2) * h
    else:
        h = {"hann": sw.hann, "bh": sw.blackmanharris, "hamming": sw.hamming}[kind](L, sym=False)
        k = np.fft.fftfreq(L, 1 / L)
        H = np.fft.fft(np.fft.ifftshift(h))
        d = np.fft.fftshift(np.fft.ifft(2j * np.pi * k / L * H)).real
        d2 = np.fft.fftshift(np.fft.ifft(-((2 * np.pi * k / L) ** 2) * H)).real
    return {"h": h, "th": m * h, "dh": d, "t2h": m**2 * h, "tdh": m * d, "d2h": d2}, m


def dtft(x, t, omegas, w, m):
    """F(t, ω) = Σ_m x[t + m] w(m) e^{−iωm} for the given ω, zeros outside the signal (direct sum)."""
    idx = t + m
    seg = np.where((idx >= 0) & (idx < len(x)), x[np.clip(idx, 0, len(x) - 1)], 0.0)
    return np.exp(-1j * np.outer(omegas, m)) @ (seg * w)


# --------------------------------------------------------------------------------------------------------------
# STFT and spectrogram


def stft_checks(x):
    from scipy.signal import ShortTimeFFT

    L, nfft, hop = 256, 512, 64
    omegas = 2 * np.pi * np.arange(nfft // 2 + 1) / nfft
    for kind in ["hann", "bh", "gauss:6"]:
        ours = cplx(dump("stft", x, kind, L, nfft, hop)).reshape(-1, nfft // 2 + 1, 6)
        w, m = windows(kind, L)
        frames = range(0, len(x), hop * 7)  # a sample of frames, edges included
        worst = 0.0
        for j, name in enumerate(["h", "th", "dh", "t2h", "tdh", "d2h"]):
            ref = np.array([dtft(x, t, omegas, w[name], m) for t in frames])
            worst = max(worst, rel(ours[::7, :, j], ref))
        check("STFT", f"F_h, F_Th, F_Dh, F_T²h, F_TDh, F_D²h ({kind})", "NumPy direct sum", worst, 1e-10)
    w, _ = windows("hann", L)
    sft = ShortTimeFFT(w["h"], hop=hop, fs=1, mfft=nfft)
    ref = sft.stft(x, p0=0, p1=(len(x) + hop - 1) // hop).T
    ours = cplx(dump("stft", x, "hann", L, nfft, hop)).reshape(-1, nfft // 2 + 1, 6)[:, :, 0]
    check("STFT", "F_h (hann)", "scipy ShortTimeFFT", rel(ours, ref), 1e-12)
    spec = dump("reassign", x, "hann", L, nfft, hop, -1).reshape(-1, nfft // 2 + 1, 3)[:, :, 0]
    ref = np.abs(ref) ** 2 * 4 / w["h"].sum() ** 2
    check(
        "Spectrogram",
        "|F|², sinusoid of amplitude A reads A²",
        "scipy ShortTimeFFT",
        rel(spec, ref),
        1e-12,
        note="scaled by 4/(Σh)²",
    )


# --------------------------------------------------------------------------------------------------------------
# reassignment: references from finite differences of the STFT phase


COSINES = {"hann": [0.5, 0.5], "bh": [0.35875, 0.48829, 0.14128, 0.01168], "hamming": [0.54, 0.46]}


def window_at(kind: str, m: np.ndarray, L: int) -> np.ndarray:
    """The window at any (fractional) centred position m: the cosine sum or the Gaussian (on integer m these are
    SciPy's windows, which `reassignment_checks` asserts)."""
    if kind.startswith("gauss:"):
        s = L / (2 * float(kind[6:]))
        return np.exp(-(m**2) / (2 * s**2))
    return sum(a * np.cos(2 * np.pi * k * m / L) for k, a in enumerate(COSINES[kind]))


def stft_at(x, t, omegas, kind, L, dt=0.0):
    """F(t + dt, ω) = Σ_m x[t + m] h(m − dt) e^{−iω(m − dt)}: the STFT with the window slid by a fraction of a
    sample, from the window formula alone."""
    m = np.arange(L) - L // 2
    idx = t + m
    seg = np.where((idx >= 0) & (idx < len(x)), x[np.clip(idx, 0, len(x) - 1)], 0.0)
    return np.exp(-1j * np.outer(omegas, m - dt)) @ (seg * window_at(kind, m - dt, L))


FIRST = {-2: 1, -1: -8, 1: 8, 2: -1}  # 5-point stencils, error O(h⁴)
SECOND = {-2: -1, -1: 16, 1: 16, 2: -1}  # (the centre term −30 multiplies Φ(0) − Φ(0) = 0)


def phase_derivatives(x, t, omegas, kind, L, ht=3e-3, hw=3e-4):
    """Φ_t, Φ_ω, Φ_tt, Φ_ωω, Φ_tω of the centred STFT by 5-point finite differences in t (window slid by
    fractions of a sample) and ω, from phase increments angle(F(t + i·ht, ω + j·hw) · conj F(t, ω)), small enough
    not to wrap. Uses neither h′ nor t·h: only the window formula and the signal. The first derivatives take 30
    times smaller steps (their round-off grows as 1/h, the second derivatives' as 1/h²)."""
    f0 = stft_at(x, t, omegas, kind, L)
    cache = {}

    def P(i, j, k=1.0):
        if (i, j, k) not in cache:
            cache[i, j, k] = np.angle(stft_at(x, t, omegas + j * hw * k, kind, L, i * ht * k) * np.conj(f0))
        return cache[i, j, k]

    phi_t = sum(c * P(i, 0, 1 / 30) for i, c in FIRST.items()) / (12 * ht / 30)
    phi_w = sum(c * P(0, j, 1 / 30) for j, c in FIRST.items()) / (12 * hw / 30)
    phi_tt = sum(c * P(i, 0) for i, c in SECOND.items()) / (12 * ht**2)
    phi_ww = sum(c * P(0, j) for j, c in SECOND.items()) / (12 * hw**2)
    phi_tw = sum(ci * cj * P(i, j) for i, ci in FIRST.items() for j, cj in FIRST.items()) / (144 * ht * hw)
    return abs(f0) ** 2, phi_t, phi_w, phi_tt, phi_ww, phi_tw


def lm_step(t, omegas, mu, phi_t, phi_w, phi_tt, phi_ww, phi_tw):
    """(t̃, ω̃) = (t, ω) − (∇R + μI)⁻¹ R with R = (t − t̂, ω − ω̂) = (Φ_ω, ω − Φ_t) and
    ∇R = [[Φ_tω, Φ_ωω], [−Φ_tt, 1 − Φ_tω]] (Auger, Chassande-Mottin & Flandrin 2012); μ < 0: classical."""
    if mu < 0:
        return t - phi_w, phi_t, np.ones_like(phi_t)
    rt, rw = phi_w, omegas - phi_t
    j11, j12, j21, j22 = phi_tw + mu, phi_ww, -phi_tt, 1 - phi_tw + mu
    det = j11 * j22 - j12 * j21
    return t - (j22 * rt - j12 * rw) / det, omegas - (-j21 * rt + j11 * rw) / det, det


def reassignment_checks(x):
    L, nfft, hop = 256, 512, 64
    bins = nfft // 2 + 1
    omegas = 2 * np.pi * np.arange(bins) / nfft
    frames = range(256, len(x) - 256, 320)
    w_ok = {}
    for kind in ["hann", "gauss:6"]:
        w, m = windows(kind, L)
        assert np.allclose(window_at(kind, m, L), w["h"], atol=1e-14), kind
        w_ok[kind] = (w, m)
    # 1. the formulas: positions from finite differences of the phase alone. Exact enough with the Gaussian
    #    (quadratic phase on a chirp); with Hann only the first derivatives (classical) are.
    for kind, mus in [("hann", [-1]), ("gauss:6", [-1, 0.5, 2.0])]:
        for mu in mus:
            ours = dump("reassign", x, kind, L, nfft, hop, mu).reshape(-1, bins, 3)
            et = ew = 0.0
            for t in frames:
                en, *d = phase_derivatives(x, t, omegas, kind, L)
                th, wh, _ = lm_step(t, omegas, mu, *d)
                keep = en > 1e-4 * en.max()  # −40 dB: where the phase is meaningful
                o = ours[t // hop]
                et = max(et, np.max(np.abs(o[keep, 1] - th[keep])))
                ew = max(ew, np.max(np.abs(o[keep, 2] - wh[keep])))
            name = "classical" if mu < 0 else f"Levenberg-Marquardt μ={mu:g}"
            note = "5-point differences of the STFT phase, window slid by fractions of a sample"
            check("Reassignment", f"ω̂ {name} ({kind})", "NumPy phase differences", ew, 1e-6, "rad/sample", note)
            check("Reassignment", f"t̂ {name} ({kind})", "NumPy phase differences", et, 1e-3, "sample", note)
    # 2. the implementation, any window: the same formulas from directly summed derived spectra
    for kind in ["hann", "gauss:6"]:
        w, m = w_ok[kind]
        for mu in [0.5, 2.0]:
            ours = dump("reassign", x, kind, L, nfft, hop, mu).reshape(-1, bins, 3)
            et = ew = 0.0
            for t in frames:
                s = {k: dtft(x, t, omegas, v, m) for k, v in w.items()}
                a, b = s["th"] / s["h"], s["dh"] / s["h"]
                c, d, e = s["t2h"] / s["h"], s["tdh"] / s["h"], s["d2h"] / s["h"]
                th, wh, _ = lm_step(
                    t, omegas, mu, omegas - b.imag, -a.real, (e - b * b).imag, -(c - a * a).imag, 1 + (d - a * b).real
                )
                keep = abs(s["h"]) ** 2 > 1e-4 * np.max(abs(s["h"]) ** 2)
                o = ours[t // hop]
                et = max(et, np.max(np.abs(o[keep, 1] - th[keep])))
                ew = max(ew, np.max(np.abs(o[keep, 2] - wh[keep])))
            name = f"Levenberg-Marquardt μ={mu:g}"
            note = "phase derivatives from directly summed spectra of SciPy's window and its spectral derivatives"
            check("Reassignment", f"ω̂ {name} ({kind})", "NumPy closed form", ew, 1e-7, "rad/sample", note)
            check("Reassignment", f"t̂ {name} ({kind})", "NumPy closed form", et, 1e-4, "sample", note)


def librosa_check(x):
    import librosa

    n, hop = 512, 64
    bins = n // 2 + 1
    kw = {
        "sr": 1.0,
        "n_fft": n,
        "hop_length": hop,
        "window": "hann",
        "center": True,
        "pad_mode": "constant",
        "ref_power": 0.0,
        "clip": False,
        "fill_nan": True,
    }
    freqs, times, _ = librosa.reassigned_spectrogram(x, **kw)
    ours = dump("reassign", x, "hann", n, n, hop, -1).reshape(-1, bins, 3)
    freqs, times = freqs[:, : len(ours)], times[:, : len(ours)]  # librosa adds a frame at t = len(x)
    en = ours[:, :, 0].T
    keep = (en > 1e-4 * en.max()) & np.isfinite(freqs) & np.isfinite(times)
    dw = np.abs(ours[:, :, 2].T * n / (2 * np.pi) - freqs * n)[keep]
    check(
        "Reassignment",
        "ω̂ classical (hann), 99th percentile",
        "librosa",
        float(np.percentile(dw, 99)),
        1e-3,
        "bin",
        note="librosa differentiates the window numerically (cyclic gradient)",
    )
    # librosa's time ramp for an even n_fft is arange(0.5 − n/2, n/2): it puts the centre of its (periodic)
    # window half a sample late, so its t̂ is 0.5 sample later than the definition's. Shown on an impulse:
    imp = np.zeros(4096)
    imp[1000] = 1.0
    _, t_imp, _ = librosa.reassigned_spectrogram(imp, **kw)
    t_ours = dump("reassign", imp, "hann", n, n, hop, -1).reshape(-1, bins, 3)[1000 // hop, :, 1]
    check(
        "Reassignment",
        "t̂ of an impulse at sample 1000 (hann)",
        "the impulse's time",
        float(np.max(np.abs(t_ours - 1000))),
        1e-9,
        "sample",
    )
    check(
        "Reassignment",
        "t̂ of an impulse at sample 1000 (hann)",
        "librosa (its time origin)",
        float(np.nanmax(np.abs(t_imp[:, 1000 // hop] - 1000.5))),
        1e-9,
        "sample",
        note="even n_fft: librosa reassigns an impulse at sample t₀ to t₀ + 0.5 (time ramp centred half a "
        "sample late); compared after removing this offset",
    )
    dt = np.abs(ours[:, :, 1].T - (times - 0.5))[keep]
    check(
        "Reassignment",
        "t̂ classical (hann), 99th percentile",
        "librosa (its time origin)",
        float(np.percentile(dt, 99)),
        1e-6,
        "sample",
    )


def tftb_reassigned_check():
    from tftb.processing import reassigned_spectrogram

    n, L = 256, 64
    x = chirp(n, 0.05, 0.40) + 1e-3 * RNG.standard_normal(n)
    w, _ = windows("hann", L)
    # tfr's periodic Hann is zero at m = −L/2: the TFTB's odd window is the rest of it
    tfr, _, hat = reassigned_spectrogram(
        x.astype(complex), time_samples=np.arange(1, n + 1), n_fbins=n, window=w["h"][1:]
    )
    ours = dump("reassign", x, "hann", L, n, 1, -1).reshape(n, n // 2 + 1, 3)
    inner = slice(L // 2, n - L // 2)  # the port truncates and renormalizes the window at the edges
    en, ref = ours[inner, :, 0], tfr[: n // 2 + 1, inner].T
    check(
        "Spectrogram",
        "|F|² (hann), up to the norm",
        "tftb reassigned_spectrogram",
        rel(ref * en.max() / ref.max(), en),
        1e-12,
        note="the TFTB normalizes by ‖h‖₂; the Python port wraps around at the first frames",
    )
    keep = en > 1e-3 * en.max()
    # the TFTB rounds each displacement to whole bins and frames; hat = bin + i·frame, bins shifted by one
    kk = np.round(ours[inner, :, 2] * n / (2 * np.pi)) - 1
    ii = np.round(ours[inner, :, 1])
    db = ((np.real(hat[: n // 2 + 1, inner]).T - kk + n / 2) % n - n / 2)[keep]
    di = (np.imag(hat[: n // 2 + 1, inner]).T - ii)[keep]
    check(
        "Reassignment",
        "reassigned frame (hann), cells off",
        "tftb reassigned_spectrogram",
        float(np.mean(di != 0)),
        0.0,
        "fraction",
    )
    check(
        "Reassignment",
        "reassigned bin (hann), cells off by more than one",
        "tftb reassigned_spectrogram",
        float(np.mean(np.abs(db) > 1)),
        0.0,
        "fraction",
        note=f"{100 * np.mean(db != 0):.1f} % of the cells one bin apart: the TFTB differentiates the window "
        "by finite differences and rounds; its bins are 1-based",
    )


# --------------------------------------------------------------------------------------------------------------
# synchrosqueezing of the STFT


def sst_checks(x):
    import ssqueezepy as sq

    L, nfft, hop = 256, 256, 1
    bins = nfft // 2 + 1
    xs = x[:1024]
    m = cplx(dump("sst", xs, "hann", L, nfft, hop))
    ours = m[:-1]
    w, mm = windows("hann", L)
    omegas = 2 * np.pi * np.arange(bins) / nfft
    ref = np.zeros_like(ours)
    for t in range(0, len(xs), 37):
        F = dtft(xs, t, omegas, w["h"], mm)
        Fd = dtft(xs, t, omegas, w["dh"], mm)
        for k in range(bins):
            if k in (0, bins - 1) or abs(F[k]) ** 2 < 1e-300:
                ref[t, k] += F[k]
                continue
            wh = omegas[k] - (Fd[k] / F[k]).imag
            ref[t, int(np.clip(np.round(wh * nfft / (2 * np.pi)), 1, bins - 2))] += F[k]
    rows = slice(0, len(xs), 37)
    check("Synchrosqueezing", "complex SST (hann)", "NumPy definition", rel(ours[rows], ref[rows]), 1e-9)
    inv = (ours[:, 0].real + ours[:, -1].real + 2 * ours[:, 1:-1].real.sum(1)) / (nfft * w["h"][L // 2])
    check("Synchrosqueezing", "Σ over frequency gives back x", "the signal", rel(inv, xs), 1e-10)

    Tx, *_ = sq.ssq_stft(xs, window=w["h"], n_fft=nfft, win_len=L, hop_len=1, padtype="zero")
    Tx = np.asarray(Tx)
    f_if = chirp_if(4096, 0.04, 0.30)
    t = np.arange(200, len(xs) - 200)
    k_true = f_if(t) * nfft / (2 * np.pi)
    ridge = lambda S: np.array(
        [np.argmax(np.abs(S[int(k) - 6 : int(k) + 7, i])) + int(k) - 6 for i, k in zip(t, k_true)]
    )
    r_ours, r_sq = ridge(np.abs(ours).T), ridge(np.abs(Tx))
    check(
        "Synchrosqueezing",
        "chirp ridge, max |Δ|",
        "ssqueezepy ssq_stft",
        float(np.max(np.abs(r_ours - r_sq))),
        1,
        "bin",
    )
    check(
        "Synchrosqueezing",
        "chirp ridge vs instantaneous frequency, max |Δ|",
        "analytic IF",
        float(np.max(np.abs(r_ours - k_true))),
        1.0,
        "bin",
    )


# --------------------------------------------------------------------------------------------------------------
# Morlet CWT and its synchrosqueezing


def morlet_td(x, t, wf, omega0, half, dt=0.0):
    """W(t) = 2 Σ_m x[t + m] conj ψ(m), ψ(m) = (ω_f / ω0) e^{iω_f m} e^{−(ω_f m / ω0)²/2} / √(2π): the time-domain
    definition whose Fourier transform is tfr's Ψ(ω / ω_f) = exp(−ω0² (ω/ω_f − 1)² / 2)."""
    m = np.arange(-half, half + 1)
    u = m - dt  # the wavelet slid by dt: W(t + dt)
    psi = (wf / omega0) * np.exp(1j * wf * u) * np.exp(-0.5 * (wf * u / omega0) ** 2) / np.sqrt(2 * np.pi)
    idx = t + m
    seg = np.where((idx >= 0) & (idx < len(x)), x[np.clip(idx, 0, len(x) - 1)], 0.0)
    return 2 * np.sum(seg * np.conj(psi))


def cwt_checks(x):
    import pywt
    import ssqueezepy as sq

    omega0, n, hop = 6.0, 1024, 32
    # rows from tfr's lowest (±4σ of the wavelet in the frame) to the highest whose band stays below π (above, the
    # sampled time-domain wavelet aliases while tfr's analytic wavelet stops at π: both right, not comparable)
    wf = np.geomspace(8 * omega0 / n, np.pi / (1 + 4.29 / omega0), 48)
    o = cplx(dump("cwt", x, omega0, n, hop, *wf)).reshape(-1, len(wf), 2)
    W, dW = o[:, :, 0], o[:, :, 1]
    frames = np.arange(n // 2, len(x) - n // 2, hop)  # frames whose window lies inside the signal
    ref = np.array([[morlet_td(x, t, f, omega0, n // 2) for f in wf] for t in frames])
    ours = W[frames // hop]
    check(
        "CWT",
        "Morlet W (ω0 = 6)",
        "NumPy time-domain wavelet",
        rel(ours, ref),
        2e-4,
        note="tfr sums Ψ over its band, where Ψ > 1e-4, on a frame of 1024 samples",
    )
    # instantaneous frequency of the coefficients, Im(∂ₜW / W), vs the 5-point derivative of the phase of W with
    # the time-domain wavelet slid by fractions of a sample
    sub = frames[::4]
    h = 1e-3
    w0 = ref[::4]
    d = sum(
        c * np.angle(np.array([[morlet_td(x, t, f, omega0, n // 2, i * h) for f in wf] for t in sub]) * np.conj(w0))
        for i, c in FIRST.items()
    ) / (12 * h)
    keep = np.abs(w0) > 0.1 * np.abs(ref).max()
    wh = (dW / W)[sub // hop].imag
    check(
        "SST-CWT",
        "ω̂ = Im(∂ₜW / W), |W| above −20 dB",
        "NumPy phase differences",
        float(np.max(np.abs(wh - d)[keep])),
        2e-4,
        "rad/sample",
        note="5-point differences of the phase of the time-domain wavelet transform; below −20 dB the "
        "1e-4 truncation of Ψ (above) dominates",
    )

    # PyWavelets: cmor B-C with B = 2, C = ω0 / 2π is the same Morlet (L2-normalized, convolution by integration)
    scales = omega0 / wf
    mother = pywt.ContinuousWavelet(f"cmor2.0-{omega0 / (2 * np.pi)}")
    mother.lower_bound, mother.upper_bound = -8, 8
    cw, _ = pywt.cwt(x, scales, mother, method="fft", precision=14)
    a = np.abs(cw.T[frames])
    a *= np.sum(a * np.abs(ref), 0) / np.sum(a * a, 0)  # one factor per scale (PyWavelets: L2, approximate)
    check(
        "CWT",
        "|W| (ω0 = 6), one scale factor per row",
        "PyWavelets cmor2-0.955",
        rel(a, np.abs(ref)),
        0.1,
        note="PyWavelets integrates the wavelet on a grid of 2¹⁴ points, then differences the result: "
        "agreement at the percent level",
    )

    Wx, _ = sq.cwt(x, ("morlet", {"mu": omega0}), scales=scales[::-1].copy(), l1_norm=True, padtype="zero")
    sw = np.abs(np.asarray(Wx))[::-1].T[frames]
    sw *= np.vdot(sw.ravel(), np.abs(ref).ravel()).real / np.vdot(sw.ravel(), sw.ravel()).real
    check("CWT", "|W| (ω0 = 6), one global scale factor", "ssqueezepy cwt morlet", rel(sw, np.abs(ref)), 2e-3)

    out = sq.ssq_cwt(
        x, ("morlet", {"mu": omega0}), scales=scales[::-1].copy(), padtype="zero", get_w=True, flipud=False
    )
    w_sq = np.asarray(out[-1])[::-1].T[frames] * 2 * np.pi  # cycles / sample → rad / sample
    keep = np.abs(ours) > 1e-2 * np.abs(ours).max()
    wh = (dW / W)[frames // hop].imag
    check(
        "SST-CWT",
        "ω̂ phase transform, 99th percentile",
        "ssqueezepy ssq_cwt (w)",
        float(np.percentile(np.abs(wh - w_sq)[keep], 99)),
        1e-3,
        "rad/sample",
    )

    wavelet_checks(x, sq)


def wavelet_checks(x, sq):
    """The other analytic wavelets (cwt.rs: Ψ(u) peaking at 1 at u = 1) against ssqueezepy's, at the same peak
    frequencies, one global scale factor: the generalized Morse wavelet (γ = 3, β = 20: P² = 60, MATLAB's
    default) and the Bump (μ = 5, σ = 0.6, MATLAB's)."""
    n, hop = 1024, 32
    cases = [
        # name, tfr's packed wavelet, Ψ(u), ssqueezepy's wavelet, its peak (rad) at scale 1
        ("Morse γ = 3, P² = 60", 1060.0, lambda u: np.where(u > 0, u ** 20 * np.exp(20 / 3 * (1 - u ** 3)), 0.0),
         ("gmw", {"gamma": 3, "beta": 20, "norm": "bandpass"}), (20 / 3) ** (1 / 3)),
        ("Bump μ = 5, σ = 0.6", 2000.6, lambda u: np.where(np.abs(5 * (u - 1) / 0.6) < 1,
         np.exp(1 - 1 / np.maximum(1e-300, 1 - (5 * (u - 1) / 0.6) ** 2)), 0.0),
         ("bump", {"mu": 5, "s": 0.6}), 5.0),
    ]
    frames = np.arange(n // 2, len(x) - n // 2, hop)
    for name, p, psi, wavelet, peak in cases:
        # its band (Ψ ≥ 1e-4) and reach R (the half-width of |ψ| holding all but 6.3e-5 of it, ψ the inverse
        # transform of Ψ: ±4σ for a Gaussian), as cwt.rs defines them, measured here on their own: the rows from
        # the lowest whose wavelet (±R / ω_f) fits in the frame to the highest whose band stays below π
        u = np.linspace(0, 64, 1 << 18, endpoint=False)
        v = psi(u)
        band = u[v >= 1e-4]
        a = np.abs(np.fft.ifft(v))[: len(u) // 2]
        held = np.cumsum(np.r_[a[0], 2 * a[1:]])
        reach = np.searchsorted(held, held[-1] * (1 - 6.3e-5)) * 2 * np.pi / 64
        wf = np.geomspace(2 * reach / n, np.pi / band.max(), 40)
        ours = np.abs(cplx(dump("cwt", x, p, n, hop, *wf)).reshape(-1, len(wf), 2)[frames // hop, :, 0])
        scales = peak / wf
        Wx, _ = sq.cwt(x, wavelet, scales=scales[::-1].copy(), l1_norm=True, padtype="zero")
        sw = np.abs(np.asarray(Wx))[::-1].T[frames]
        sw *= np.vdot(sw.ravel(), ours.ravel()).real / np.vdot(sw.ravel(), sw.ravel()).real
        check("CWT", f"|W| ({name}), one global scale factor", f"ssqueezepy cwt {wavelet[0]}", rel(sw, ours), 5e-4)


# --------------------------------------------------------------------------------------------------------------
# pseudo and smoothed pseudo Wigner-Ville


def wvd_definition(z, t, h, g):
    """Σ_u g(u) Σ_τ h(τ) z(t+u+τ) z*(t+u−τ) e^{−2iωτ}, ω_k = πk/L, from the analytic signal z of the whole
    signal; h on τ = −L/2 … L/2 − 1, g on u = −Lg/2 … Lg/2 − 1 (Σg = 1), h normalized by Σh as in tfr."""
    L = len(h)
    tau = np.arange(L) - L // 2
    u = np.arange(len(g)) - len(g) // 2
    r = np.zeros(L, complex)
    for gu, uu in zip(g, u):
        a, b = t + uu + tau, t + uu - tau
        ok = (a >= 0) & (a < len(z)) & (b >= 0) & (b < len(z))
        r[tau[ok] % L] += gu * h[ok] * z[a[ok]] * np.conj(z[b[ok]])
    return np.fft.fft(r).real / h.sum()


def tftb_spwv_fixed():
    """The TFTB port's smoothed_pseudo_wigner_ville with its lag loop corrected: the published loop computes the
    autocorrelation at lag τ − 1 and stores it at lag τ (`range(taumax)` where MATLAB has `1:taumax`)."""
    import inspect

    from tftb.processing import cohen

    src = inspect.getsource(cohen.smoothed_pseudo_wigner_ville)
    for old, new in [
        ("for tau in range(int(taumax)):", "for tau in range(1, int(taumax) + 1):"),
        ("tfr[1 + tau, icol] = fwindow[lh + tau + 1] * R", "tfr[tau, icol] = fwindow[lh + tau] * R"),
        (
            "tfr[freq_bins - tau - 1, icol] = fwindow[lh - tau + 1] * R",
            "tfr[freq_bins - tau, icol] = fwindow[lh - tau] * R",
        ),
    ]:
        assert old in src, old
        src = src.replace(old, new)
    scope = dict(vars(cohen))
    exec(src.replace("def smoothed_pseudo_wigner_ville", "def fixed"), scope)  # noqa: S102 (a patched copy of the port)
    return scope["fixed"]


def wvd_checks(x):
    from scipy.signal import hilbert
    from scipy.signal import windows as sw
    from tftb.processing import PseudoWignerVilleDistribution, smoothed_pseudo_wigner_ville

    xs = x[:1024]
    z = hilbert(xs)
    L, hop = 128, 16
    h = sw.hann(L, sym=False)
    h[0] = 0.0  # τ = −L/2 is not used
    frames = np.arange(256, 768, hop)
    fixed = tftb_spwv_fixed()
    for smooth in [0, 32]:
        g = sw.hann(smooth, sym=False) if smooth > 1 else np.ones(1)
        g = g / g.sum()
        ours = dump("wvd", xs, "hann", L, smooth, hop)[frames // hop]
        name = "pseudo WV" if smooth == 0 else f"smoothed pseudo WV (Lg = {smooth})"
        # tfr takes the analytic signal of each column's segment: the same, then the definition
        seg = (2 * (L + min(smooth, L)) - 1).bit_length()
        seg = 1 << seg
        exact = []
        for t in frames:
            idx = t - seg // 2 + np.arange(seg)
            zs = hilbert(np.where((idx >= 0) & (idx < len(xs)), xs[np.clip(idx, 0, len(xs) - 1)], 0.0))
            exact.append(wvd_definition(zs, seg // 2, h, g))
        check(
            "Wigner-Ville",
            name,
            "NumPy definition",
            rel(ours, np.array(exact)),
            1e-12,
            note="the definition on the analytic signal of each column's segment, as tfr computes it",
        )
        ref = np.array([wvd_definition(z, t, h, g) for t in frames])
        check(
            "Wigner-Ville",
            name,
            "NumPy definition, whole-signal z",
            rel(ours, ref),
            1e-2,
            note="the analytic signal of the whole signal instead of each segment's: the per-segment "
            "approximation tfr makes for viewing any range",
        )
        if smooth == 0:
            tf, *_ = PseudoWignerVilleDistribution(z, timestamps=np.arange(len(z)), n_fbins=L, fwindow=h[1:]).run()
            check(
                "Wigner-Ville",
                name,
                "tftb PseudoWignerVille",
                rel(tf.T[frames] / h.sum(), ref),
                1e-12,
                note="TFTB conventions: odd windows, h(0) = 1 (divided by Σh here)",
            )
        else:
            kw = {"timestamps": np.arange(1, len(z) + 1), "freq_bins": L, "twindow": g[1:], "fwindow": h[1:]}
            tf = smoothed_pseudo_wigner_ville(z, **kw)
            check(
                "Wigner-Ville",
                name + ", as published",
                "tftb smoothed_pseudo_wigner_ville",
                rel(tf.T[frames] / h.sum(), ref),
                None,
                note="off by one lag in its loop; a unit tone at 0.125 cycles/sample reads 0.72 one bin low",
            )
            tf = fixed(z, **kw)
            check("Wigner-Ville", name, "tftb SPWV, lag loop fixed", rel(tf.T[frames] / h.sum(), ref), 1e-12)

    cohen_checks(x)


def cohen_definition(z, t, h, kernel):
    """Σ_τ h(τ) [Σ_u G(u, τ) z(t+u+τ) z*(t+u−τ)] e^{−2iωτ}, ω_k = πk/L: the Cohen class in time-lag form with a
    kernel that depends on the lag, G(·, τ) on |u| ≤ L/2 − 1 normalized to sum 1 at each lag (no other cut)."""
    L = len(h)
    U = L // 2 - 1
    r = np.zeros(L, complex)
    for tau in range(-(L // 2 - 1), L // 2):
        u = np.arange(-U, U + 1)
        g = kernel(u, tau)
        g = g / g.sum()
        a, b = t + u + tau, t + u - tau
        r[tau % L] = h[tau + L // 2] * np.sum(g * z[a] * np.conj(z[b]))
    return np.fft.fft(r).real / h.sum()


def cohen_checks(x):
    """Choi-Williams and Born-Jordan (wvd.rs Kernel) against their definition, written here on its own: CW's kernel
    e^{−(θν)²/σ} in time-lag, e^{−σu²/(4ν²)} with ν = 2τ; Born-Jordan's uniform over the cone |u| ≤ |τ|."""
    from scipy.signal import hilbert
    from scipy.signal import windows as sw

    xs = x[:1024]
    L, hop = 128, 16
    h = sw.hann(L, sym=False)
    h[0] = 0.0
    frames = np.arange(256, 768, hop)
    seg = 4 * L  # wvd.rs segment_len(L, L)
    kernels = [
        ("Choi-Williams σ = 1", "cw:1", lambda u, tau: np.exp(-(u**2) / (16 * tau**2)) if tau else (u == 0) * 1.0),
        ("Choi-Williams σ = 0.1", "cw:0.1", lambda u, tau: np.exp(-0.1 * u**2 / (16 * tau**2)) if tau else (u == 0) * 1.0),
        ("Born-Jordan", "bj", lambda u, tau: (np.abs(u) <= abs(tau)) * 1.0),
    ]
    for name, code, kernel in kernels:
        ours = dump("wvd", xs, "hann", L, code, hop)[frames // hop]
        exact = []
        for t in frames:
            idx = t - seg // 2 + np.arange(seg)
            zs = hilbert(np.where((idx >= 0) & (idx < len(xs)), xs[np.clip(idx, 0, len(xs) - 1)], 0.0))
            exact.append(cohen_definition(zs, seg // 2, h, kernel))
        check(
            "Cohen class",
            name,
            "NumPy definition",
            rel(ours, np.array(exact)),
            1e-5,
            note="the definition on each column's analytic segment; tfr cuts CW's Gaussian below 1e-6 of its peak",
        )


# --------------------------------------------------------------------------------------------------------------
# empirical mode decomposition


def emd_signals(n=4096):
    t = np.arange(n)
    rng = np.random.default_rng(11)
    am = 1 + 0.5 * np.cos(2 * np.pi * 0.002 * t)
    return {
        "two tones + trend": np.cos(2 * np.pi * 0.11 * t) + 0.7 * np.cos(2 * np.pi * 0.013 * t) + 1e-4 * t,
        "chirp + slow tone": chirp(n, 0.02, 0.17) + 0.5 * np.sin(2 * np.pi * 0.004 * t),
        "AM-FM": am * np.cos(2 * np.pi * 0.05 * t + 3 * np.sin(2 * np.pi * 0.003 * t)),
        "white noise": rng.standard_normal(n),
        # 16-bit-like steps: plateaus everywhere, extrema at their middles
        "quantized chirp": np.round(40 * (chirp(n, 0.002, 0.052) + 0.3 * np.cos(2 * np.pi * 0.21 * t))) / 40,
    }


def pyemd(**kw):
    """PyEMD's EMD set as tfr: simple extrema, not-a-knot cubic envelopes, 2 mirrored extrema, no amplitude
    thresholds (they are absolute, so they depend on the signal's scale)."""
    from PyEMD import EMD

    e = EMD(spline_kind="cubic", extrema_detection="simple", nbsym=2, **kw)
    e.range_thr, e.total_power_thr, e.MAX_ITERATION = -1.0, -1.0, 10**6
    return e


def rilling_emd(x, sd=0.05, sd2=0.5, tol=0.05, max_iter=2000):
    """The loop of Rilling et al.'s emd.m in NumPy, the envelopes from PyEMD: before each sifting, stop when
    |mean| / amplitude < sd except on a fraction tol of the samples, and < sd2 everywhere; a sifting that leaves
    fewer than 3 extrema makes the rest a trend (PyEMD's rule, which tfr follows)."""
    e = pyemd()
    t = np.arange(len(x), dtype=float)

    def mean_amp(h):
        ext = e.find_extrema(t, h)
        if len(ext[0]) + len(ext[2]) < 3:
            return None
        hi, lo, _, _ = e.extract_max_min_spline(t, h, ext)
        return (hi + lo) / 2, np.abs(hi - lo) / 2

    imfs, r = [], x.copy()
    while (ma := mean_amp(r)) is not None:
        h, k = r.copy(), 0
        while ma is not None:
            m, a = ma
            with np.errstate(divide="ignore", invalid="ignore"):
                sx = np.where(a > 0, np.abs(m) / a, np.where(m == 0, 0.0, np.inf))
            if not (np.mean(sx > sd) > tol or np.any(sx > sd2)) or k >= max_iter:
                break
            h, k = h - m, k + 1
            ma = mean_amp(h)
        if ma is None:
            break
        imfs.append(h)
        r = r - h
    return np.vstack(imfs + [r])


def shaped(ours, ref):
    return rel(ours, ref) if ours.shape == ref.shape else np.inf


def emd_checks():
    import scipy.signal
    from PyEMD import CEEMDAN

    for name, x in emd_signals().items():
        for stop, label, kw in [("fixe:10", "10 siftings", {"FIXE": 10}), ("snum:4", "S-number 4", {"FIXE_H": 4})]:
            ref = pyemd(**kw).emd(x)
            ours = dump("emd", x, stop, 2)
            check("EMD", f"IMFs + residue, {label}: {name} ({len(ref)} modes)", "PyEMD EMD", shaped(ours, ref), 1e-12)
        ref = rilling_emd(x)
        ours = dump("emd", x, "rilling", 2)
        check(
            "EMD",
            f"IMFs + residue, Rilling's criterion: {name} ({len(ref)} modes)",
            "emd.m loop, PyEMD envelopes",
            shaped(ours, ref),
            1e-12,
        )
        check("EMD", f"Σ modes − x: {name}", "the signal", rel(ours.sum(0), x), 1e-13)

    # noise-assisted: the same noises on both sides
    n, trials = 2048, 20
    rng = np.random.default_rng(5)
    x = emd_signals(n)["chirp + slow tone"] + 0.3 * rng.standard_normal(n)
    noises = rng.standard_normal((trials, n))
    c = CEEMDAN(trials=trials, epsilon=0.2, parallel=False)
    c.EMD = pyemd(FIXE=10)
    c.range_thr, c.total_power_thr = -1.0, -1.0
    c.generate_noise = lambda scale, size: noises * scale
    ref = c.ceemdan(x)
    ours = dump("ceemdan", np.concatenate([x, noises.ravel()]), "fixe:10", trials, 0.2)
    check(
        "CEEMDAN",
        f"modes + residue, ε = 0.2, 20 trials ({len(ref)} modes)",
        "PyEMD CEEMDAN, same noises",
        shaped(ours, ref),
        1e-12,
    )
    check("CEEMDAN", "Σ modes − x", "the signal", rel(ours.sum(0), x), 1e-13)

    scaled = noises * 0.2 * np.std(x)
    count = int(np.log2(n)) - 1
    acc = np.zeros((count, n))
    for w in scaled:  # PyEMD's EEMD divides each mode by the trials that reached it; tfr by all of them
        e = pyemd(FIXE=10)
        e.emd(x + w, max_imf=count)
        imfs, res = e.get_imfs_and_residue()
        rows = list(imfs) + ([res] if len(imfs) < count else [])
        for i, r in enumerate(rows[:count]):
            acc[i] += r
    acc /= trials
    ref = np.vstack([acc, x - acc.sum(0)])
    ours = dump("eemd", np.concatenate([x, scaled.ravel()]), "fixe:10", trials)
    check(
        "EEMD",
        f"modes + residue, ε = 0.2, 20 trials ({count} modes)",
        "mean of PyEMD EMDs, same noises",
        shaped(ours, ref),
        1e-12,
    )

    # Hilbert
    for m in (2048, 1500):
        y, size = x[:m], 1 << (m - 1).bit_length()
        z = cplx(dump("hilbert", y))[0]
        check(
            "Hilbert",
            f"analytic signal, {m} samples",
            f"scipy.signal.hilbert(x, {size})",
            rel(z, scipy.signal.hilbert(y, size)[:m]),
            1e-13,
        )
    y = chirp(4096, 0.05, 0.45)  # past a quarter of the rate: the phase's steps must not fold
    amp, omega = dump("inst", y)
    z = scipy.signal.hilbert(y)
    ref_w = np.gradient(np.unwrap(np.angle(z)))
    check("Hilbert", "instantaneous amplitude |z|", "abs(scipy.signal.hilbert)", rel(amp, np.abs(z)), 1e-13)
    check(
        "Hilbert",
        "instantaneous frequency (mean of the phase steps)",
        "np.gradient(np.unwrap(angle))",
        float(np.max(np.abs(omega[1:-1] - ref_w[1:-1]))),
        1e-12,
        "rad/sample",
    )
    true_w = chirp_if(4096, 0.05, 0.45)(np.arange(4096))
    check(
        "Hilbert",
        "instantaneous frequency of a chirp 0.05 → 0.45, 512 samples in",
        "the chirp's law",
        float(np.max(np.abs(omega[512:-512] - true_w[512:-512]))),
        2e-3,
        "rad/sample",
    )


def emd_figure(path):
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    y = emd_signals(2048)["chirp + slow tone"]
    ref = pyemd(FIXE=10).emd(y)
    ours = dump("emd", y, "fixe:10", 2)
    k = len(ours)
    fig, ax = plt.subplots(k + 1, 1, figsize=(10, 1.1 * (k + 1)), sharex=True)
    ax[0].plot(y, lw=0.6, color="k")
    ax[0].set_ylabel("x", rotation=0, ha="right")
    for i in range(k):
        ax[i + 1].plot(ref[i], lw=2.2, color="#f2b880", label="PyEMD")
        ax[i + 1].plot(ours[i], lw=0.6, color="#3060c0", label="tfr")
        ax[i + 1].set_ylabel("res." if i == k - 1 else f"IMF {i + 1}", rotation=0, ha="right")
    ax[1].legend(loc="upper right", fontsize=7, ncol=2)
    fig.suptitle("EMD of a chirp + a slow tone, 10 siftings: tfr over PyEMD", fontsize=10)
    fig.tight_layout()
    fig.savefig(path, dpi=110)
    plt.close(fig)


# --------------------------------------------------------------------------------------------------------------
# linear algebra and subspace methods: NumPy's LAPACK, and textbook NumPy forms of MUSIC, root-MUSIC, TLS-ESPRIT


def matrix_in(a: np.ndarray) -> np.ndarray:
    return np.ascontiguousarray(a, "<f8").ravel()


def match(ours: np.ndarray, ref: np.ndarray) -> float:
    """max over the reference values of the distance to the nearest of ours (sets compared, order ignored)"""
    return float(max(np.min(np.abs(ours - r)) for r in ref) / max(1.0, np.max(np.abs(ref))))


def tones(n, lines, sigma, seed=1):
    t = np.arange(n)
    x = sum(a * np.exp(-al * t) * np.cos(w * t + ph) for w, al, a, ph in lines)
    return x + sigma * np.random.default_rng(seed).standard_normal(n)


def covariance_ref(x, m, fb=True):
    k = len(x) - m + 1
    d = np.lib.stride_tricks.sliding_window_view(x, m)[:k]
    r = d.T @ d / k
    return (r + r[::-1, ::-1]) / 2 if fb else r


def criterion_ref(w, k_snap, which):
    m = len(w)
    out = []
    for k in range(m):
        tail = np.maximum(w[k:], w[0] * 1e-15)
        ll = 0.5 * k_snap * len(tail) * np.log(np.mean(tail) / np.exp(np.mean(np.log(tail))))
        nu = k * (2 * m - k + 1) / 2
        out.append(2 * ll + 2 * nu if which == "aic" else ll + 0.5 * nu * np.log(k_snap))
    return np.array(out)


def subspace_checks():
    import spectrum

    rng = np.random.default_rng(3)

    def quality(m, w, v):
        """residual max|Av − λv| / (n max|A|) and orthogonality max|VᵀV − I|"""
        n = len(w)
        res = float(np.max(np.abs(m @ v - v * w)) / (n * np.max(np.abs(m))))
        return res, float(np.max(np.abs(v.T @ v - np.eye(n))))

    def with_spectrum(lam):
        q = np.linalg.qr(rng.standard_normal((len(lam), len(lam))))[0]
        m = (q * lam) @ q.T
        return (m + m.T) / 2

    mats = {}
    for n in (30, 64, 128, 200):
        a = rng.standard_normal((n, n))
        mats[f"random {n} × {n}"] = a + a.T
    mats["three values × 40 (clusters)"] = with_spectrum(np.repeat([1.0, 2.0, -3.0], 40))
    mats["6 lines + a noise cluster, 96"] = with_spectrum(
        np.r_[10.0 * np.arange(1, 7), 1e-6 * (1 + 1e-9 * np.arange(90))]
    )
    mats["graded 1 … 1e-12, 60"] = with_spectrum(10.0 ** (-np.arange(60) / 5))
    g = rng.standard_normal((90, 90))
    mats["random 90 × 90, entries ~1e-150"] = 1e-150 * (g + g.T)
    for name, a in mats.items():
        n = len(a)
        ours = dump("eigh", matrix_in(a), n)
        w, v = np.linalg.eigh(a)
        scale = np.max(np.abs(w))
        check(
            "linalg",
            f"symmetric eigenvalues: {name}",
            "numpy.linalg.eigh (LAPACK)",
            float(np.max(np.abs(ours[0] - w[::-1])) / scale),
            1e-13,
        )
        r_ours, o_ours = quality(a, ours[0], ours[1:].T)
        r_ref, o_ref = quality(a, w, v)
        check("linalg", f"residual, ours (LAPACK {r_ref:.1e}): {name}", "|Av − λv| / (n max|A|)", r_ours, 1e-14)
        check("linalg", f"orthogonality, ours (LAPACK {o_ref:.1e}): {name}", "|VᵀV − I|", o_ours, 1e-13)
    g = rng.standard_normal((25, 25))
    ours = cplx(dump("eigvals", matrix_in(g), 25))[0]
    check(
        "linalg",
        "eigenvalues of a general 25 × 25 matrix",
        "numpy.linalg.eigvals (LAPACK)",
        match(ours, np.linalg.eigvals(g)),
        1e-12,
    )
    c = rng.standard_normal(21)
    check(
        "linalg", "roots of a degree-20 polynomial", "numpy.roots", match(cplx(dump("roots", c))[0], np.roots(c)), 1e-10
    )
    h = rng.standard_normal((20, 20))
    check("linalg", "inverse, 20 × 20", "numpy.linalg.inv", rel(dump("inv", matrix_in(h), 20), np.linalg.inv(h)), 1e-12)

    lines = [(0.80, 0.0, 1.0, 0.3), (0.83, 0.0, 0.7, -1.0), (2.0, 0.0, 0.5, 2.0)]
    x = tones(256, lines, 0.05)
    m, r, nfft = 40, 6, 4096
    for fb in (1, 0):
        check(
            "subspace",
            f"covariance, m = {m}" + (", forward-backward" if fb else ""),
            "sliding windows, NumPy",
            rel(dump("cov", x, m, fb), covariance_ref(x, m, bool(fb))),
            1e-13,
        )
    w = np.linalg.eigvalsh(covariance_ref(x, m))[::-1]
    for which in ("mdl", "aic"):
        ours = dump("crit", x, m, which)[0]
        check(
            "subspace",
            f"{which.upper()} of each dimension (real data)",
            "Wax & Kailath, NumPy",
            rel(ours, criterion_ref(w, len(x) - m + 1, which)),
            1e-12,
        )
    k_ours = int(np.argmin(dump("crit", x, m, "mdl")[0]))
    k_spec = int(np.argmin(spectrum.mdl_eigen(w, len(x) - m + 1))) + 1
    check(
        "subspace",
        f"MDL dimension: {k_ours} (3 tones → 6)",
        f"spectrum.mdl_eigen (complex form): {k_spec}",
        float(k_ours != 6),
        0.0,
    )

    ours = dump("music", x, m, r, nfft)[0]
    vv = np.linalg.eigh(covariance_ref(x, m))[1][:, : m - r]
    om = 2 * np.pi * np.arange(nfft // 2 + 1) / nfft
    steer = np.exp(1j * np.outer(np.arange(m), om))
    ref = m / np.sum(np.abs(vv.T @ steer) ** 2, axis=0)
    # tfr sums the projector's diagonals then takes one FFT: a little cancellation at the sharpest peaks
    check(
        "subspace",
        "MUSIC pseudospectrum, m = 40, r = 6",
        "steering vectors, NumPy eigh",
        rel(ours, ref),
        1e-9,
        note="one FFT of the noise projector's diagonal sums",
    )
    xm = spectrum.corrmtx(x, m - 1, "modified")
    en = np.linalg.svd(xm)[2].conj().T[:, r:]
    ref2 = m / np.sum(np.abs(np.fft.fft(en, nfft, axis=0)) ** 2, axis=1)[: nfft // 2 + 1]
    check("subspace", "MUSIC pseudospectrum, same", "spectrum's modified covariance (corrmtx)", rel(ours, ref2), 1e-9)
    psd = spectrum.eigen(x, m - 1, NSIG=r, method="music", NFFT=nfft)[0]
    kk = np.arange(nfft // 2 + 1)
    theirs = psd[(nfft // 2 - kk) % nfft]
    peaks = lambda p: np.sort(scipy_peaks(p)[:3])
    check(
        "subspace",
        "MUSIC peaks (bins)",
        "spectrum.eigen(method='music')",
        float(np.max(np.abs(peaks(ours) - peaks(theirs)))),
        1.0,
        "bin",
    )

    en = np.linalg.eigh(covariance_ref(x, m))[1][:, : m - r]
    cm = en @ en.T
    coef = np.array([np.trace(cm, offset=l) for l in range(m - 1, -m, -1)])
    z = np.roots(coef)
    z = z[np.abs(z) < 1]
    z = z[np.argsort(1 - np.abs(z))][:r]
    z = np.sort(np.angle(z[(np.angle(z) > 1e-9)]))
    ours = dump("rootmusic", x, m, r)
    check("subspace", "root-MUSIC frequencies", "numpy.roots of the diagonal sums", rel(ours[:, 0], z), 1e-10)
    check(
        "subspace",
        "root-MUSIC error vs the true lines",
        "0.80, 0.83, 2.0 rad",
        float(np.max(np.abs(ours[:, 0] - [0.8, 0.83, 2.0]))),
        None,
        "rad",
    )

    for fb, sig, name in [
        (1, x, "3 tones"),
        (0, tones(400, [(1.1, 0.004, 1.0, 0.0), (0.4, 0.0, 0.8, 1.0)], 1e-3), "damped + steady"),
    ]:
        rr = 6 if fb else 4
        mm = 40 if fb else 30
        ours = dump("esprit", sig, mm, rr, fb)
        us = np.linalg.eigh(covariance_ref(sig, mm, bool(fb)))[1][:, -rr:]
        vt = np.linalg.svd(np.hstack([us[:-1], us[1:]]))[2].T
        psi = -vt[:rr, rr:] @ np.linalg.inv(vt[rr:, rr:])
        ev = np.linalg.eigvals(psi)
        ev = ev[np.angle(ev) > 1e-9]
        ev = ev[np.argsort(np.angle(ev))]
        check("subspace", f"TLS-ESPRIT frequencies: {name}", "SVD form, NumPy", rel(ours[:, 0], np.angle(ev)), 1e-10)
        check(
            "subspace",
            f"TLS-ESPRIT dampings: {name}",
            "SVD form, NumPy",
            float(np.max(np.abs(ours[:, 1] + np.log(np.abs(ev))))),
            1e-10,
            "Np",
        )
        t = np.arange(len(sig))
        cols = np.column_stack([f(w * t) * np.exp(-al * t) for w, al in ours[:, :2] for f in (np.cos, np.sin)])
        coef = np.linalg.lstsq(cols, sig, rcond=None)[0]
        check(
            "subspace",
            f"amplitudes: {name}",
            "numpy.linalg.lstsq",
            rel(ours[:, 2], np.hypot(coef[0::2], coef[1::2])),
            1e-10,
        )


def scipy_peaks(p):
    import scipy.signal

    k, _ = scipy.signal.find_peaks(p)
    return k[np.argsort(p[k])[::-1]]


# --------------------------------------------------------------------------------------------------------------
# pYIN: librosa's, the same frames, priors, transitions and pruned Viterbi


def pitch_signals(sr=22050):
    n = 2 * sr
    t = np.arange(n) / sr
    rng = np.random.default_rng(2)
    # steady 220 Hz, vibrato at 330 Hz, a glide down; a silence; light noise
    f = np.where(t < 0.6, 220.0, np.where(t < 1.2, 330 * (1 + 0.01 * np.sin(2 * np.pi * 6 * t)), 180 * 2 ** (t - 1.2)))
    ph = 2 * np.pi * np.cumsum(f) / sr
    melody = sum(np.sin(h * ph) / h for h in range(1, 6)) * 0.3
    melody[int(0.9 * sr) : int(1.0 * sr)] = 0
    melody += 0.01 * rng.standard_normal(n)
    # a low voice-like source (glottal pulses through two formants) in more noise
    f2 = 110 * 2 ** (0.5 * np.sin(2 * np.pi * 0.7 * t))
    pulses = np.sin(2 * np.pi * np.cumsum(f2) / sr) ** 15
    import scipy.signal

    b, a = scipy.signal.iirpeak(700 / (sr / 2), 5)
    voice = scipy.signal.lfilter(b, a, pulses) + 0.05 * rng.standard_normal(n)
    return {"melody (steady, vibrato, glide, gap)": melody, "voice-like, 110 Hz ± half an octave, noisy": voice}


def pitch_checks():
    import librosa

    sr = 22050
    for name, x in pitch_signals(sr).items():
        for frame in (2048, 1024):
            hop = frame // 4
            f0, v, vp = librosa.pyin(x, fmin=65.0, fmax=2000.0, sr=sr, frame_length=frame, hop_length=hop)
            ours = dump("pyin", x, sr, 65.0, 2000.0, frame, hop)
            same_nan = np.array_equal(np.isnan(ours[0]), np.isnan(f0))
            f0d = float(np.nanmax(np.abs(ours[0] - f0) / f0)) if same_nan else np.inf
            check("pYIN", f"F0 path, frame {frame}: {name}", "librosa.pyin", f0d, 1e-12)
            check(
                "pYIN",
                f"voiced flags, frame {frame}: {name}",
                "librosa.pyin",
                float(np.sum((ours[1] > 0) != v)),
                0.0,
                "frames",
            )
            check(
                "pYIN",
                f"voiced probability, frame {frame}: {name}",
                "librosa.pyin",
                float(np.max(np.abs(ours[2] - vp))),
                1e-12,
            )


# --------------------------------------------------------------------------------------------------------------
# report


def figure(path):
    """tfr next to a reference for three methods, on the chirp and the tone (no noise), and their difference."""
    import matplotlib

    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    import ssqueezepy as sq
    from scipy.signal import ShortTimeFFT, hilbert

    n, L, hop = 3072, 128, 4
    t = np.arange(n)
    x = chirp(n, 0.02, 0.32) + 0.5 * np.cos(2 * np.pi * 0.38 * t + 0.7)
    cols = np.arange(1024, 2048, hop)  # the middle third: no method sees the signal's ends
    w, _ = windows("hann", L)
    # spectrogram vs SciPy
    sp = dump("reassign", x, "hann", L, 2 * L, hop, -1).reshape(-1, L + 1, 3)[cols // hop, :, 0].T
    sft = ShortTimeFFT(w["h"], hop=hop, fs=1, mfft=2 * L)
    sp_ref = (np.abs(sft.stft(x, p0=0, p1=n // hop)) ** 2 * 4 / w["h"].sum() ** 2)[:, cols // hop]
    # smoothed pseudo Wigner-Ville vs the TFTB (lag loop fixed)
    g = np.hanning(33)[1:-1]
    h = w["h"].copy()
    wv = dump("wvd", x, "hann", L, 32, hop)[cols // hop].T
    ts = cols + 1  # the TFTB's times are 1-based
    tf = tftb_spwv_fixed()(hilbert(x), timestamps=ts, freq_bins=L, twindow=g, fwindow=h[1:])
    wv_ref = tf / h.sum()
    # scalogram vs ssqueezepy (L1-normalized Morlet, same scales)
    omega0 = 6.0
    wf = np.geomspace(8 * omega0 / 1024, np.pi / (1 + 4.29 / omega0), 160)
    sc = np.abs(cplx(dump("cwt", x, omega0, 1024, hop, *wf)).reshape(-1, len(wf), 2)[cols // hop, :, 0].T) ** 2
    wx, _ = sq.cwt(x, ("morlet", {"mu": omega0}), scales=(omega0 / wf)[::-1].copy(), l1_norm=True, padtype="zero")
    sc_ref = np.abs(np.asarray(wx))[::-1][:, cols] ** 2
    sc_ref *= (np.sum(sc * sc_ref, 1) / np.sum(sc_ref**2, 1))[:, None]  # ssqueezepy's numerical L1 norm, per row

    def db(a, top):
        return 10 * np.log10(np.maximum(a, 1e-30) / top)

    panels = [
        ("spectrogram", sp, sp_ref, "SciPy ShortTimeFFT", np.arange(L + 1) / (2 * L)),
        (
            "smoothed pseudo WV",
            np.maximum(wv, 0),
            np.maximum(wv_ref, 0),
            "TFTB, lag loop fixed",
            np.arange(L) / (2 * L),
        ),
        ("Morlet scalogram", sc, sc_ref, "ssqueezepy", wf / (2 * np.pi)),
    ]
    fig, ax = plt.subplots(3, 3, figsize=(13, 9), constrained_layout=True, sharex=True, sharey=True)
    for j, (name, ours, ref, refname, freqs) in enumerate(panels):
        top = ref.max()
        kw = {"shading": "nearest", "rasterized": True}
        ax[0, j].pcolormesh(cols, freqs, db(ours, top), cmap="magma", vmin=-50, vmax=0, **kw)
        ax[0, j].set_title(f"tfr — {name}")
        ax[1, j].pcolormesh(cols, freqs, db(ref, top), cmap="magma", vmin=-50, vmax=0, **kw)
        ax[1, j].set_title(refname)
        im = ax[2, j].pcolormesh(cols, freqs, db(np.abs(ours - ref), top), cmap="viridis", vmin=-160, vmax=-40, **kw)
        ax[2, j].set_title(f"|difference|, max {db(np.abs(ours - ref).max(), top):.0f} dB")
        ax[2, j].set_xlabel("sample")
    for i in range(3):
        ax[i, 0].set_ylabel("cycles / sample")
    fig.colorbar(im, ax=ax[2, :], shrink=0.8, label="dB re. the reference's peak")
    fig.savefig(path, dpi=100)


def report(path: pathlib.Path, versions: dict, seconds: float):
    lines = [
        "# tfr — cross-validation against Python",
        "",
        "Generated by `tfr/validation/validate.py` (do not edit by hand). Each row compares tfr's output with an",
        "independent NumPy implementation of the definition or with an established package, on the same signal.",
        "",
        "Signal (unless stated): 4096 samples, a linear chirp 0.04 → 0.30 cycles/sample, a tone at 0.38 (amplitude",
        "0.5), an impulse at sample 3072 and white noise at −60 dB. Errors are `max |a − b| / max |b|` unless a unit",
        "is given; reassignment errors are taken where the spectrogram is above −40 dB (elsewhere the phase is",
        "noise).",
        "",
        "| Method | Quantity | Reference | Error | Tolerance | |",
        "|---|---|---|---|---|---|",
    ]
    cell = lambda v: str(v).replace("|", "\\|")
    for r in ROWS:
        unit = f" {r['unit']}" if r["unit"] else ""
        r = {**r, "what": cell(r["what"]), "ref": cell(r["ref"])}
        lines.append(
            f"| {r['group']} | {r['what']} | {r['ref']} | {fmt(r['value'])}{unit} | "
            f"{'—' if r['tol'] is None else fmt(r['tol'])} | {'ℹ️' if r['tol'] is None else '✅' if r['ok'] else '❌'} |"
        )
    lines += [
        "",
        "## Findings",
        "",
        "- **tfr (fixed)**: two real spectra share one complex FFT; F_Dh was paired with F_T²h, about L²/4 times",
        "  larger, and lost six digits to its rounding (6.7e-11 relative error instead of 1e-14, visible in ω̂ at",
        "  low-energy bins). Each window is now scaled by a power of two before packing.",
        "- **librosa** (`reassigned_spectrogram`, even `n_fft`): its time ramp `arange(0.5 − n/2, n/2)` centres",
        "  the periodic window half a sample late, so an impulse at t₀ is reassigned to t₀ + 0.5.",
        "- **TFTB, Python port** (`smoothed_pseudo_wigner_ville`): the lag loop `range(taumax)` stores the",
        "  autocorrelation of lag τ − 1 at lag τ; a unit tone on bin 16 reads 0.72 on bin 15. With the loop",
        "  corrected (three lines, see `tftb_spwv_fixed`) it equals the definition to 2e-16. The port's",
        "  `reassigned_spectrogram` also reads `signal[-1]` (the last sample) in its first frames.",
        "- **Levenberg-Marquardt at μ = 0**: on a chirp or a tone, the points of the ridge are all fixed points of",
        "  the reassignment, so ∇R is singular there and the full Newton step is determined only across the",
        "  ridge. The comparisons use μ > 0, where the step is well posed (tfr's tests cover μ = 0 on a chirp).",
    ]
    lines += [
        "",
        "## Side by side",
        "",
        "![tfr and the references](figures/tfr_vs_references.png)",
        "",
        "A chirp and a tone, middle third of 3072 samples. Bottom row: |tfr − reference| of the displayed",
        "quantity, in dB of the reference's peak. Spectrogram: rounding only. Smoothed pseudo Wigner-Ville: the",
        "TFTB takes the analytic signal of the whole signal, tfr that of each column's segment (any range can be",
        "drawn without the rest); with the same analytic signal the two agree to 2e-16 (table). Scalogram: the",
        "line near 0.22 cycles/sample is the tone at 0.38, whose Ψ there is below 1e-4: tfr leaves it out of the",
        "row's band (an amplitude error under −80 dB, −45 dB once squared and beaten against the chirp).",
    ]
    lines += ["", "## Notes on the references", ""]
    notes = sorted({(r["ref"], r["note"]) for r in ROWS if r["note"]})
    lines += [f"- **{ref}**: {note}." for ref, note in notes]
    lines += [
        "",
        "## Conventions aligned for the comparison",
        "",
        "- STFT: F(t, ω) = Σₘ x[t + m] h(m) e^{−iωm}, phase referred to the frame centre — SciPy's `ShortTimeFFT`",
        "  uses the same convention (`phase_shift = 0`); librosa's `center=True` frames too.",
        "- Windows: tfr's Hann is the periodic one, `scipy.signal.windows.hann(L, sym=False)`; its first sample is",
        "  0, so for the TFTB (odd windows) the same window is passed without it.",
        "- Reassignment, first reference: only the STFT and the window formula. The phase derivatives come from",
        "  5-point differences of the phase, in ω and in t (the window slid by fractions of a sample), then",
        "  t̂ = t − Φ_ω, ω̂ = Φ_t, and (t̃, ω̃) = (t, ω) − (∇R + μI)⁻¹R with ∇R = [[Φ_tω, Φ_ωω], [−Φ_tt, 1 − Φ_tω]].",
        "  Second differences are accurate enough with the Gaussian window (smooth phase), not with Hann away from",
        "  the components: Levenberg-Marquardt with Hann is checked against the closed form instead (second",
        "  reference: the paper's formulas on directly summed spectra of SciPy's window and its derivatives).",
        "- Morlet: tfr's Ψ(ω / ω_f) = exp(−ω0² (ω/ω_f − 1)² / 2) is, in time, ψ(m) = (ω_f/ω0) e^{iω_f m}",
        "  e^{−(ω_f m/ω0)²/2} / √(2π), i.e. scale s = ω0 / ω_f: PyWavelets `cmor2.0-(ω0/2π)` and ssqueezepy",
        "  `('morlet', {'mu': ω0})` at the same scales, normalizations removed by one global factor.",
        "- EMD: PyEMD with `extrema_detection='simple'`, `spline_kind='cubic'` (not-a-knot), `nbsym=2`, as tfr and",
        "  Rilling et al.'s emd.m; its `range_thr` and `total_power_thr` (absolute amplitudes) switched off. PyEMD has",
        "  no Rilling criterion: its sifting loop is redone in NumPy (`rilling_emd`) around PyEMD's envelopes.",
        "  CEEMDAN: PyEMD's `generate_noise` returns the noises given to tfr. EEMD: PyEMD divides mode k by the",
        "  trials that reached k modes, tfr by all trials (so that each trial adds up to x + its noise); the",
        "  reference is the mean of PyEMD EMDs with tfr's convention.",
        "- Hilbert: the FFT over the next power of two, zero-padded: `scipy.signal.hilbert(x, N)` truncated.",
        "- Wigner-Ville: lag window h normalized by Σh (a sinusoid of amplitude A reads A²), ω_k = πk / L; the TFTB",
        "  normalizes h(0) = 1, so its output is divided by Σh.",
        "",
        "## Packages",
        "",
        "| Package | Version |",
        "|---|---|",
    ]
    lines += [f"| {k} | {v} |" for k, v in versions.items()]
    tests = [r for r in ROWS if r["tol"] is not None]
    summary = (
        f"{len(tests)} checks, {sum(r['ok'] for r in tests)} passed ({len(ROWS) - len(tests)} informative "
        f"rows), in {seconds:.0f} s."
    )
    lines += ["", summary, ""]
    path.write_text("\n".join(lines))


def tftb_compat():
    """The TFTB's Python port predates SciPy 1.13; give it back the names it imports."""
    import scipy.integrate
    import scipy.signal
    import scipy.signal.windows

    if not hasattr(scipy.integrate, "trapz"):
        scipy.integrate.trapz = np.trapezoid
    for name in ["hamming", "hanning", "hann", "gaussian", "kaiser", "boxcar", "triang", "bartlett", "blackman"]:
        if not hasattr(scipy.signal, name):
            setattr(scipy.signal, name, getattr(scipy.signal.windows, "hann" if name == "hanning" else name))


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--report", type=pathlib.Path, default=HERE / "REPORT.md")
    args = p.parse_args()
    if not DUMP.exists():
        sys.exit(f"{DUMP} not found: cargo build --release -p tfr --example dump")
    tftb_compat()
    import librosa
    import PyEMD
    import pywt
    import scipy
    import ssqueezepy
    import tftb

    versions = {
        "numpy": np.__version__,
        "scipy": scipy.__version__,
        "librosa": librosa.__version__,
        "ssqueezepy": ssqueezepy.__version__,
        "PyWavelets": pywt.__version__,
        "tftb": getattr(tftb, "__version__", "0.1"),
        "PyEMD (EMD-signal)": PyEMD.__version__,
        "spectrum": importlib.metadata.version("spectrum"),
    }
    start = time.time()
    x = test_signal()
    stft_checks(x)
    reassignment_checks(x)
    librosa_check(x)
    tftb_reassigned_check()
    sst_checks(x)
    cwt_checks(x)
    wvd_checks(x)
    emd_checks()
    subspace_checks()
    pitch_checks()
    (HERE / "figures").mkdir(exist_ok=True)
    figure(HERE / "figures" / "tfr_vs_references.png")
    emd_figure(HERE / "figures" / "emd_vs_pyemd.png")
    report(args.report, versions, time.time() - start)
    tests = sum(r["tol"] is not None for r in ROWS)
    print(f"\n{tests - len(FAILED)}/{tests} checks passed; report: {args.report}")
    sys.exit(1 if FAILED else 0)


if __name__ == "__main__":
    main()
