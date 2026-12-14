# tfr — time-frequency representations in Rust

A dependency-free Rust library of time-frequency analysis for real signals, written to run the same natively, in
the browser (WebAssembly, about 20 KB gzipped with the viewer's ABI) and, later, from Python. Computed in `f64`.

| Module      | What it gives                                                                                 |
|-------------|-----------------------------------------------------------------------------------------------|
| `stft`      | STFT in the window-centred convention, with the derived spectra (t·h, h′, t²·h, t·h′, h″)      |
| `window`    | Hann, Hamming, Blackman-Harris, Gaussian, rectangular, with analytic derivatives               |
| `reassign`  | spectrogram, classical reassignment, Levenberg-Marquardt reassignment (damping μ)              |
| `sst`       | synchrosqueezed STFT and its exact inverse                                                     |
| `cwt`       | continuous wavelet transform (Morlet, Morse, Bump, Paul, Mexican hat) and its synchrosqueezing |
| `wvd`       | pseudo and smoothed pseudo Wigner-Ville distributions (analytic signal, lag and time windows)  |
| `emd`       | empirical mode decomposition (EMD, EEMD, CEEMDAN), analytic signal, Hilbert-Huang spectrum      |
| `pitch`     | F0 by pYIN (librosa's, to the bit) and the notes it holds                                         |
| `beat`      | tempo and beats: onset strength, tempo by autocorrelation, beats by dynamic programming          |
| `multipitch`| several notes at once (a piano, a guitar): a sparse harmonic model of the spectrogram, stiff strings |
| `subspace`  | high-resolution lines: MUSIC pseudospectrum, root-MUSIC, TLS-ESPRIT, the order by MDL / AIC; a sound's lines band by band |
| `linalg`    | small dense linear algebra: symmetric eigen-decomposition, eigenvalues, polynomial roots, LU, QR |
| `cost`      | the pre-diagnosis: estimated operations of a tile, before computing it                         |
| `tile`, `grid` | any method on a screen-sized grid (linear, log or mel axis), for viewers                   |
| `signals`   | test signals with known structure (`fmlin`, `fmsin`, `fmconst`, `amgauss`, `impulse`, `noise`) |
| `measures`  | Rényi entropy (concentration)                                                                  |

```rust
use tfr::{signals, stft::Stft, window::Window, reassign::{reassigned_spectrogram, Reassign}};
let x = signals::fmlin(4096, 0.05, 0.4, 1.0);            // linear chirp, normalized frequencies
let mut s = Stft::new(Window::Hann, 256, 512);            // window length, FFT size
let rs = reassigned_spectrogram(&mut s, &x, 16, Reassign::LevenbergMarquardt { mu: 0.5 });
```

## Conventions

- Times in samples, frequencies in rad / sample (ω = 2πf / rate).
- STFT: F(t, ω) = Σₘ x[t + m] h(m) e^{−iωm}, the phase referred to the frame centre.
- Spectrogram values normalized so that a sinusoid of amplitude A reads A²; tiles so that a full-scale sinusoid
  reads 1.0 (0 dBFS) whatever the method.

## Methods and their references

- **Reassignment** (Kodera, Gendrin & de Villedary 1976; Auger & Flandrin, *IEEE Trans. SP* 43(5), 1995):
  t̂ = t + Re(F_Th / F_h), ω̂ = ω − Im(F_Dh / F_h). On a tile, a value sent further in time than half the window is
  dropped (the ratio is unbounded near a zero of the spectrogram): a column then depends only on its neighbours
  within half a window.
- **Levenberg-Marquardt reassignment** (Auger, Chassande-Mottin & Flandrin, *ICASSP* 2012): (t̃, ω̃) = (t, ω) −
  (∇R + μI)⁻¹ R, from the second derivatives of the STFT phase (eqs. 8, 16–19 of the paper), rewritten for the
  centred convention. μ = 0 is a full Newton step, large μ leaves the spectrogram unchanged.
- **Synchrosqueezing** (Daubechies, Lu & Wu 2011; Oberlin, Meignen & Perrier 2014): complex values moved in
  frequency to ω̂; summing a column gives back the signal.
- **CWT** with analytic wavelets, per frame in the frequency domain, each Ψ(u) peaking at 1 at the row's
  frequency (L¹: a sinusoid of amplitude A reads |W| = A whatever the wavelet): Morlet (ω0; its Gaussian computed
  by recurrence, two multiplications per bin), generalized Morse (Olhede & Walden 2002; γ = 3, P² = βγ, 60 by
  default as MATLAB's `cwt`), Paul (Morse γ = 1), the analytic Mexican hat (Morse γ = 2, β = 2) and the Bump
  (μ = 5, σ = 0.6, MATLAB's); the others than Morlet tabulated over their band (16 384 points, linear
  interpolation, ~1e-8). The frame must hold the wavelet: its reach R (the half-width of |ψ| holding all but
  6.3e-5 of it, ±4σ for Morlet's Gaussian, measured on ψ for the others) gives the lowest frequency 2R·rate /
  (2π·N); rows below are left empty. `Wavelet::unpack` reads a wavelet packed in one number (kind × 1000 + its
  setting). Synchrosqueezed CWT: ω̂ = Im(∂ₜW / W), each W moved to the row of ω̂, divided by the wavelets' sum
  there. Morse and Bump checked against ssqueezepy (`gmw`, `bump`) to 1e-4.
- **The Cohen class** in time-lag form on the analytic signal (FFT): lag window h (L samples), ω_k = πk / L, and a
  kernel G(u, τ) normalized at every lag (a sinusoid of amplitude A reads A²): pseudo Wigner-Ville (G = δ),
  smoothed pseudo Wigner-Ville (G = g(u), Lg samples, the same at every lag), Choi-Williams (e^{−σu²/(4ν²)},
  ν = 2τ: its kernel e^{−(θν)²/σ}) and Born-Jordan (uniform over |u| ≤ |τ|), these two cut at |u| < L/2 (and
  CW's Gaussian below 1e-6). Choi-Williams and Born-Jordan attenuate the interference between components
  separated in time and frequency, not between components present at the same time (spread thin over
  frequency instead). Signed: interference terms oscillate around zero; tiles show the positive part. Checked
  against their definition (NumPy) and the TFTB port.
- **Empirical mode decomposition** (Huang et al., *Proc. R. Soc. A* 454, 1998), sifted as Rilling, Flandrin &
  Gonçalves's `emd.m` (*IEEE-EURASIP NSIP* 2003): extrema on the samples (a plateau's at its middle), envelopes by
  not-a-knot cubic splines (natural through 3 knots), 2 extrema mirrored at each end; stops by their criterion
  (|mean| / amplitude < 0.05 on 95 % of the samples, < 0.5 everywhere), a fixed number of siftings, or Huang's
  S-number. A sifting that leaves fewer than 3 extrema makes the rest the residue (PyEMD's rule). **EEMD** (Wu &
  Huang 2009): the modes of x + noise averaged over the trials, a trial with fewer modes putting its residue in
  the next one. **CEEMDAN**, improved (Colominas, Schlotthauer & Torres, *Biomed. Signal Process. Control* 14,
  2014): mode k from the local means of the residue plus ε·std·E_k(noise), E_k the k-th EMD mode of each noise
  (its residue last), normalized by the std of its first. Noises seeded, or given (`ceemdan_with`, `eemd_with`).
- **Demodulation of one component**, x(n) ≈ a(n) cos φ(n) (`demod`): by the analytic signal (Gabor, *J. IEE* 93,
  1946; Ville 1948), a = |z| and ω the phase's step, optionally of a band only (`band_analytic`: a raised-cosine
  band on the spectrum, its edges a tenth of its width); or by the Teager-Kaiser energy operator, Ψ[x](n) =
  x(n)² − x(n−1)·x(n+1) (Kaiser, *ICASSP* 1990), and the energy separation algorithm DESA-1 (Maragos, Kaiser &
  Quatieri, *IEEE Trans. Signal Process.* 41(10), 1993): local (five samples), exact for a sinusoid, undefined
  where Ψ ≤ 0 (given as NaN).
- **Hilbert-Huang spectrum**: each mode's analytic signal by FFT (over the next power of two, zero-padded), its
  amplitude |z| and frequency, the mean of the phase's steps before and after each sample (unambiguous up to
  Nyquist); |z|² put in the cell of (t, ω), averaged per column (a sinusoid of amplitude A reads A²).
- **Subspace methods** (Stoica & Moses, *Spectral Analysis of Signals*, 2005, ch. 4): the m × m covariance of a
  segment from its n − m + 1 snapshots (computed by sliding, O(nm)), forward-backward averaged or not; its
  eigen-decomposition; the signal subspace's dimension r given or by MDL / AIC on the eigenvalues (Wax & Kailath
  1985, real-data form: (K/2)(m − k) ln(a/g), ν = k(2m − k + 1)/2). **MUSIC** (Schmidt 1986): m / ‖Eₙᵀa(ω)‖²,
  evaluated from the diagonal sums of the noise projector I − EₛEₛᵀ (one FFT for a uniform grid, Clenshaw's
  recurrence at any ω). **root-MUSIC** (Barabell 1983): the roots of the same sums' polynomial, the r nearest the
  unit circle inside it. **TLS-ESPRIT** (Roy & Kailath 1989): Ψ = −V₁₂V₂₂⁻¹ from the eigenvectors of
  [Us₁ Us₂]ᵀ[Us₁ Us₂]; frequencies and dampings from Ψ's eigenvalues (without forward-backward averaging, which
  puts every root on the unit circle). Amplitudes and phases by least squares (Householder QR). In tiles: the
  pseudospectrum drawn from the noise's level to the strongest line's; the lines as points of energy A².
  **`banded`**, for a segment sampled far above the spacing of its lines (a sound: Laroche, JASA 94, 1993, who
  decimates subbands for the same reason): x, its ends tapered over a sixteenth, is transformed once (N, a power of
  two); each of the 2d bands, N/(4d) bins wide, gives a real signal d times shorter, the inverse transform of
  N/(2d) bins around it (the band and half a band on each side; the first and last lean on 0 and π) — x's lines
  moved down by the first bin taken, white noise left white; the model is made on its middle three quarters and
  the lines of the band itself are kept, ω = ω_band / d + the shift, α = α_band / d, one on a border once. With
  MDL or AIC the eigenvalues are floored 100 dB under the segment's power, and a line is kept when it stands over
  the highest point white noise of the band's variance gives (σ √(4 (ln(n/2) + 7) / n)) and under twice the
  band's peak. Tested on partials 110 Hz apart at 44.1 kHz (0.05 Hz, 1 %: wrong by tens of hertz on the whole
  band), a hum's harmonics beside a note, lines on the borders and at both ends of the spectrum, decays, noise
  alone (no line), a tone 10 dB under the noise; not in `validation/` (no reference implementation to compare
  with: its parts are the validated ones).
- **pYIN** (`pitch`; Mauch & Dixon, ICASSP 2014; YIN: de Cheveigné & Kawahara, JASA 2002), as librosa's `pyin`
  (ISC): frames centred on t·hop, librosa's difference function 2(r(0) − r(τ)) − Σ_{j<τ} y², d′ = d / its running
  mean; troughs weighted by a Beta(2, 18) prior over 100 thresholds and a Boltzmann(2) prior over their rank;
  parabolic refinement; observations on 0.1-semitone bins × voiced / unvoiced; a triangular local transition
  (35.92 octaves/s), 1 % voicing switches, Viterbi with transitions under 1e-4 pruned. Same F0 path, voicing and
  probabilities as librosa (1e-15), twice as fast. `notes`: voiced runs cut where the rounded semitone changes for
  at least n frames (vibrato and scoops stay in the note), named from their median pitch. `tuning`: how far the
  path is from A4 = 440 Hz (the circular mean of its voiced frames' place between two semitones; 4 cents on a
  melody 45 cents sharp with vibrato); `notes_at` cuts the notes on the grid of any A4, so a voice tuned between
  two semitones of 440 Hz keeps its notes whole.
- **Several notes at once** (`multipitch`): the notes of a harmonic or nearly harmonic instrument where they
  sound together. The spectrogram (Hann frames of about 93 ms, magnitudes pooled in bands 0.15 ERB wide) is fitted
  by a sum of notes, V(f, t) ≈ Σ_p h_p(t) w_p(f), each w_p a comb of partials at k f_p √(1 + B_p k²) (a stiff
  string: Fletcher, JASA 1964) under an envelope set at a few partials and interpolated (Vincent, Bertin & Badeau,
  IEEE TASLP 2010), plus a few smooth bumps for what has no partials. Minimized: the β-divergence (β = 1/2) plus
  λ Σ √h, which prefers few notes, by multiplicative updates (Févotte & Idier, Neural Computation 2011). Two
  fits: every note of the range, harmonic; then the notes heard, each at its own (f_p, B_p) (`stiffness`: the
  comb that collects most of the note's spectrum, in frames four times as long). The notes looked for are the keys
  of the equal-tempered scale from an A4 that is given (`Multipitch::a4`: 415, 442…) or the instrument's own:
  `tuning` gives its distance from 440 Hz (within a quarter tone), then the middle of the notes as fitted, each
  counted as loud as it is; a note more than 20 cents from that grid is fitted again near it. A note starts where its h_p passes a floor under the loudest note around it, its
  start read where the bands of its partials rise most; it must lead a third of its spectrum, else it is another
  note's partial. Tested on struck strings (`signals::string`): the notes of a chord and their starts (25 ms),
  the tuning (3 cents), an A4 given (415 Hz), B (25 %), an octave, a key struck twice, the same notes 40 dB quieter, silence, noise.
  Measured by `examples/multipitch.rs` on notes that are known (found: the same key within 50 ms): precision
  0.82 and recall 0.90 on struck strings, 0.88 and 0.94 on a sampled piano; it may take a soft note an octave or
  a twelfth over a loud one for its partial. Not in `validation/` (no reference implementation of this method).
- **Tempo and beats** (`beat`; Ellis, J. New Music Research 36, 2007), with librosa's `beat_track` choices (ISC):
  `onset_strength` (a Slaney mel bank of 128 bands over a periodic-Hann STFT, frames centred on t·hop; power in dB
  floored 80 dB under the peak; the rise from the frame before, half-wave rectified, its median over the bands;
  shifted by 1 + frame / (2 hop) frames so that it peaks where a sound starts), `tempo` (each 8 s window's
  autocorrelation, normalized, averaged; ln(1 + 10⁶·) plus a log-normal prior at 120 BPM, one octave wide, under
  320 BPM), `beats` (the onsets of unit deviation, smoothed by a Gaussian a 32nd of the period wide; the score
  C(t) = O(t) + max_τ {C(τ) − 100 (ln((t − τ) / period))²} over τ from half a period to two periods back; read back
  from the last maximum reaching half the median of the maxima; weak beats at both ends dropped). Tested on click
  tracks of known tempo; not yet in `validation/` against librosa.
- **Linear algebra** (`linalg`): symmetric matrices by Householder tridiagonalization (upper triangle, reflectors
  applied to the eigenvectors at the end, four rows at a time), then divide and conquer on the tridiagonal: Cuppen's
  split into halves down to 24 × 24 blocks solved by implicit QL, rank-one merges with LAPACK's deflation rules
  (small components of z, rotations between close eigenvalues), each secular root found from its nearest pole by
  a guarded Newton iteration, z recomputed from the roots (Gu and Eisenstat's Löwner formula) so the eigenvectors
  stay orthogonal without extra precision, and the products by a blocked matrix kernel. Written from the papers
  (Cuppen 1981, Gu and Eisenstat 1995) and the structure of LAPACK's dstedc, no code taken. Against
  `numpy.linalg.eigh` (OpenBLAS, one thread): eigenvalues to 1e-15, residuals and orthogonality of the same order
  as LAPACK's on random, clustered (three values × 40), MUSIC-like (six lines over a 1e-6 noise cluster) and
  graded (1 … 1e-12) matrices; 0.4 ms at 64, 2 ms at 128, 12 ms at 256 (LAPACK 0.3, 1.6, 6.6). For any matrix,
  Parlett-Reinsch balancing, Hessenberg reduction and Francis' double-shift QR (so polynomial roots from the
  companion matrix, as `numpy.roots`), after EISPACK as JAMA (NIST, public domain) writes it; LU with partial
  pivoting, least squares by Householder QR.

## Pre-diagnosis of the cost (`cost::estimate`)

Each method's work is counted before computing (FFTs at 5 N log₂ N, per-bin and per-row work, the Wigner-Ville
time smoothing). The viewer converts it to milliseconds with a speed measured **per method** on the machine (a
micro-benchmark of a few columns the first time, then the tiles actually drawn), and, over its budget, reduces the
number of columns or declines with the estimated time. Measured in Chrome for a 4 s, 1202-column view: every method
except the smoothed WV fits 350 ms; a SPWV with a 16384 lag window and 4096 smoothing is declined (≈ 200 s).

Written from the papers; no code from the TFTB (GPL) or other toolboxes.

## Cross-validation against Python ([`validation/REPORT.md`](validation/REPORT.md))

`just tfr-validate` runs every method on the same signals as NumPy implementations of the definitions (direct
sums; reassignment from finite differences of the STFT phase alone; the time-domain wavelet; the Wigner-Ville
sums) and as SciPy, librosa, ssqueezepy, PyWavelets, the TFTB's Python port, PyEMD, NumPy's LAPACK and the
`spectrum` package: 103 checks, from 1e-16 (STFT, synchrosqueezing, Wigner-Ville, every EMD mode, EEMD and CEEMDAN
with the same noises, eigenvalues, ESPRIT, root-MUSIC) to 1e-7 rad/sample
(Levenberg-Marquardt against second differences of the phase). It found one precision bug in tfr (fixed, with a regression test) and three in the references, listed
in the report.

`just tfr-bench` times tfr against the same references, one thread each ([`validation/BENCH.md`](validation/BENCH.md)):
the decompositions run 3 to 6 times faster than PyEMD (natively; 2 to 4 as WebAssembly), pYIN 2 to 3 times faster
than librosa's (numba), MUSIC 10 to 18 times faster than NumPy or `spectrum` (one FFT of the projector's diagonal
sums), root-MUSIC and ESPRIT 1 to 3 times; the FFT-bound methods as fast as librosa and ssqueezepy (within ±30 %,
the machine's noise), the Wigner-Ville 3 to 5 times faster than the TFTB port. LAPACK (OpenBLAS) stays ahead on a
lone 128 × 128 eigen-decomposition (2.4 times): `linalg` is sized for the subspace methods, where the covariance
dominates. The FFT (`fft.rs`): radix 2² with the first two stages fused, each stage's
twiddles contiguous, the bit reversal tile by tile past 4096 points, a real FFT at half size, and plans cached per
thread.

## How it is checked (`cargo test -p tfr`)

| Property                                                                  | Tolerance            |
|---------------------------------------------------------------------------|----------------------|
| FFT = DFT, inverse, two-real packing                                      | 1e-10 … 1e-12        |
| Analytic window derivatives = finite differences                          | 1e-7 (h′)            |
| Sinusoid: ω̂ = ω₀ in the main lobe (Hann, Blackman-Harris, Gaussian α=6)   | 1e-5 rad/sample      |
| Impulse: t̂ = t₀ for every frame and bin                                    | 1e-9 sample          |
| Linear chirp, Gaussian: classical and LM (μ = 0) points on the IF line     | 1e-4 rad/sample      |
| LM with μ → ∞: no displacement                                             | 1e-3 sample, 1e-6    |
| Reassignment keeps the energy, lowers the Rényi entropy                   | 0.1 %, −0.5 bit      |
| Synchrosqueezing: exact inverse                                           | 1e-10                |
| Two spectra in one FFT: the small one keeps its digits (F_Dh next to F_T²h) | 1e-13 relative        |
| Recurrent Morlet Gaussian = direct formula                                | 1e-10 relative       |
| CWT of a sinusoid: \|W\| = A, ω̂ = ω₀ (also from a neighbouring scale)   | 1e-3, 1e-5           |
| Pseudo WV: sinusoid reads A²; linear chirp on its IF line                 | 0.01, half a bin     |
| Smoothed WV: interference between two tones > 50 % → < 5 % of the auto-term | —                 |
| Tiles: full-scale sinusoid reads 1.0 with all 11 methods                  | 12 % (scalogram rows)|
| Eigenpairs reconstruct A; eigenvalues' sum and product = trace, det       | 1e-12, 1e-9          |
| Polynomial roots (known, unit circle at degree 40, zero roots)            | 1e-12                |
| Three tones (two 0.03 rad apart, 256 samples): MDL finds 3, root-MUSIC and ESPRIT place them | 2e-3 rad |
| ESPRIT: a damped line's damping, amplitudes by least squares              | 1e-5, 1e-3           |
| Cost model: linear in columns, methods ordered                            | —                    |

Known limits, also tested: a window that does not vanish at its ends biases the reassignment — Hamming (0.08 at its
ends) by ≈ 0.4 bin, a Gaussian cut at 3σ by ≈ 4e-4 rad/sample. `Window::suits_reassignment()` says which windows
are exact (Gaussian needs α ≥ 5). On a pure sinusoid the LM step at μ = 0 is singular in time (any point of the
line is on the ridge).

Display limit: a signed distribution (Wigner-Ville) shown on a log axis changes texture where rows go from
narrower to wider than a frequency step; to refine.

## Next

Second-order synchrosqueezing, reassigned scalogram
and SPWV, constant-Q, Choi-Williams and other Cohen-class kernels, zeros of the spectrogram, ridge extraction and
mode reconstruction; Python bindings (PyO3).

MIT licence.
