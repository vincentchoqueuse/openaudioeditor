# tfr — speed against the Python references

Written by `bench.py`. Median times in ms, one thread on each side; ×: how many times faster tfr runs
natively. The WASM column is analysis.wasm in Node, what the editor runs (f32 in, f64 inside).

Machine: x86_64, 2 cores, Linux-6.18.44-fc-v1252-x86_64-with-glibc2.39. Python 3.13.18,
NumPy 2.5.3, SciPy 1.18.1, PyEMD 1.10.16, librosa 1.0.1,
ssqueezepy 0.6.6, spectrum 0.10.0, Node v22.23.5.

| | Computation | Reference | ref. ms | tfr ms | tfr WASM ms | × | |
|---|---|---|---:|---:|---:|---:|---|
| EMD | EMD, 10 siftings, 1 s at 48 kHz: chirp + 100 Hz + noise | PyEMD EMD | 214.6 | 57.8 | 69.7 | 3.7 | same modes |
| EMD | EMD, S-number 4, 1 s at 48 kHz: chirp + 100 Hz + noise | PyEMD EMD | 1558.3 | 567.2 | 709.0 | 2.7 | same modes |
| EMD | EMD, 10 siftings, 1 s at 48 kHz: white noise | PyEMD EMD | 272.8 | 80.2 | 101.4 | 3.4 | same modes |
| EMD | EMD, S-number 4, 1 s at 48 kHz: white noise | PyEMD EMD | 1521.3 | 549.1 | 694.8 | 2.8 | same modes |
| CEEMDAN | 20 trials, ε = 0.2, 10 siftings, 8192 samples | PyEMD CEEMDAN | 2132.6 | 462.4 | 601.5 | 4.6 | same modes |
| EEMD | 20 trials, ε = 0.2, 10 siftings, 8192 samples | PyEMD EEMD | 868.2 | 199.8 | 245.2 | 4.3 | same work |
| Hilbert | analytic signal, 48000 samples (FFT 65536) | scipy.signal.hilbert | 1.9 | 2.9 |  | 0.7 | same |
| Reassign | reassigned spectrogram, 48000 samples, 1024 / 256 | librosa | 5.1 | 6.3 |  | 0.8 | same |
| SST | synchrosqueezed STFT, 8192 samples, 256, hop 1 | ssqueezepy ssq_stft | 54.6 | 49.9 |  | 1.1 | tfr also inverts |
| Wigner-Ville | pseudo WV, 1024 samples, lag 128, every sample | tftb (Python port) | 19.2 | 4.9 |  | 3.9 | same grid |
| pYIN | 10 s at 22050 Hz, C2–2 kHz, frame 2048 | librosa.pyin | 301.7 | 169.1 | 186.3 | 1.8 | same path |
| pYIN | 10 s at 22050 Hz, C2–2 kHz, frame 1024 | librosa.pyin | 428.0 | 185.4 | 220.0 | 2.3 | same path |
| MUSIC | pseudospectrum, m = 32, 16384 samples, 8192 bins | NumPy (LAPACK eigh, FFT) | 5.7 | 0.6 |  | 10.0 | same |
| MUSIC | pseudospectrum, m = 32, 16384 samples, 8192 bins | spectrum.eigen | 10.5 | 0.6 |  | 18.5 | same subspace |
| root-MUSIC | m = 32, 16384 samples (degree 62) | NumPy (eigh, numpy.roots) | 4.2 | 1.5 |  | 2.7 | same lines |
| ESPRIT | TLS + amplitudes, m = 32, 16384 samples | NumPy (eigh, SVD, lstsq) | 5.7 | 3.0 |  | 1.9 | same lines |
| MUSIC | pseudospectrum, m = 64, 16384 samples, 8192 bins | NumPy (LAPACK eigh, FFT) | 11.5 | 1.2 |  | 9.9 | same |
| MUSIC | pseudospectrum, m = 64, 16384 samples, 8192 bins | spectrum.eigen | 14.4 | 1.2 |  | 12.4 | same subspace |
| root-MUSIC | m = 64, 16384 samples (degree 126) | NumPy (eigh, numpy.roots) | 13.3 | 8.8 |  | 1.5 | same lines |
| ESPRIT | TLS + amplitudes, m = 64, 16384 samples | NumPy (eigh, SVD, lstsq) | 9.9 | 3.8 |  | 2.6 | same lines |
| linalg | symmetric eigenvectors, 64 × 64 | numpy.linalg.eigh (LAPACK) | 0.3 | 0.4 |  | 0.9 | same |
| linalg | symmetric eigenvectors, 128 × 128 | numpy.linalg.eigh (LAPACK) | 1.6 | 2.0 |  | 0.8 | same |
| linalg | symmetric eigenvectors, 256 × 256 | numpy.linalg.eigh (LAPACK) | 6.6 | 12.0 |  | 0.6 | same |
| linalg | eigenvalues, general 64 × 64 | numpy.linalg.eigvals (LAPACK) | 0.8 | 1.1 |  | 0.7 | same |
| linalg | roots, degree 126 | numpy.roots | 9.5 | 8.3 |  | 1.1 | same |

- EMD: PyEMD set as in validate.py (simple extrema, not-a-knot cubic splines, 2 mirrored extrema): the
  same computation, checked mode by mode ("same modes"). EEMD: PyEMD draws its own noises, the same
  number of decompositions.
- Each side computes what the other does, or more on tfr's side: its reassignment dump also writes the
  reassigned positions, its synchrosqueezing also inverts.
- pYIN: the same path as librosa (validate.py checks it to 1e-15); librosa's Viterbi is compiled by numba.
- Subspace methods: the NumPy forms of validate.py (LAPACK eigh / SVD / eigvals, numpy.roots) and the
  `spectrum` package. tfr's MUSIC evaluates its pseudospectrum from one FFT of the noise projector's diagonal
  sums instead of one per noise eigenvector.
- Dense linear algebra: tfr's own small solvers (EISPACK's algorithms) against LAPACK with OpenBLAS; they are
  written for the subspace methods' sizes (m ≤ 128), where the time goes to the covariance.
