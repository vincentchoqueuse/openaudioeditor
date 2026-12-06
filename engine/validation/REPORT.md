# The filter designer against scipy.signal

Written by `filters.py`. Each row: the largest difference over its cases (relative to the reference's
largest value, unless a unit is given) and its tolerance.

SciPy 1.18.1, NumPy 2.5.3, Python 3.13.18.

| | Group | Check | Reference | Difference | Tolerance |
|---|---|---|---|---:|---:|
| ok | IIR | butter: zeros, poles, gain (28 designs) | scipy.signal butter | 1.48e-15  | 1e-09  |
| ok | IIR | butter: second-order sections (pairing 'nearest') | scipy.signal.zpk2sos | 5.1e-16  | 1e-09  |
| ok | IIR | butter: b, a | scipy.signal.zpk2tf | 2.67e-15  | 1e-09  |
| ok | IIR | butter: frequency response, max |ΔH| | scipy.signal.sosfreqz | 1.5e-14  | 1e-09  |
| ok | IIR | cheby1: zeros, poles, gain (28 designs) | scipy.signal cheby1 | 3.11e-15  | 1e-09  |
| ok | IIR | cheby1: second-order sections (pairing 'nearest') | scipy.signal.zpk2sos | 3.44e-15  | 1e-09  |
| ok | IIR | cheby1: b, a | scipy.signal.zpk2tf | 1.21e-14  | 1e-09  |
| ok | IIR | cheby1: frequency response, max |ΔH| | scipy.signal.sosfreqz | 5.85e-13  | 1e-09  |
| ok | IIR | cheby2: zeros, poles, gain (28 designs) | scipy.signal cheby2 | 1.41e-15  | 1e-09  |
| ok | IIR | cheby2: second-order sections (pairing 'nearest') | scipy.signal.zpk2sos | 1.23e-15  | 1e-09  |
| ok | IIR | cheby2: b, a | scipy.signal.zpk2tf | 8.44e-14  | 1e-09  |
| ok | IIR | cheby2: frequency response, max |ΔH| | scipy.signal.sosfreqz | 5.92e-14  | 1e-09  |
| ok | IIR | ellip: zeros, poles, gain (28 designs) | scipy.signal ellip | 3.22e-13  | 1e-09  |
| ok | IIR | ellip: second-order sections (pairing 'nearest') | scipy.signal.zpk2sos | 1.36e-13  | 1e-09  |
| ok | IIR | ellip: b, a | scipy.signal.zpk2tf | 4.54e-13  | 1e-09  |
| ok | IIR | ellip: frequency response, max |ΔH| | scipy.signal.sosfreqz | 3.91e-10  | 1e-09  |
| ok | IIR | bessel: zeros, poles, gain (28 designs) | scipy.signal bessel | 4.75e-11  | 1e-07  |
| ok | IIR | bessel: second-order sections (pairing 'nearest') | scipy.signal.zpk2sos | 7.19e-12  | 1e-07  |
| ok | IIR | bessel: b, a | scipy.signal.zpk2tf | 7.63e-11  | 1e-07  |
| ok | IIR | bessel: frequency response, max |ΔH| | scipy.signal.sosfreqz | 2.96e-11  | 1e-07  |
| ok | Order | butter: minimum order (18 templates) | scipy.signal.buttord | 0  | 0  |
| ok | Order | butter: critical frequencies (low, high, band-pass) | scipy.signal.buttord | 0  | 1e-12  |
| ok | Order | butter: critical frequencies (band-stop, fminbound to 1e-5) | scipy.signal.buttord | 0  | 1e-06  |
| ok | Order | cheby1: minimum order (18 templates) | scipy.signal.cheb1ord | 0  | 0  |
| ok | Order | cheby1: critical frequencies (low, high, band-pass) | scipy.signal.cheb1ord | 0  | 1e-12  |
| ok | Order | cheby1: critical frequencies (band-stop, fminbound to 1e-5) | scipy.signal.cheb1ord | 5.81e-08  | 1e-06  |
| ok | Order | cheby2: minimum order (18 templates) | scipy.signal.cheb2ord | 0  | 0  |
| ok | Order | cheby2: critical frequencies (low, high, band-pass) | scipy.signal.cheb2ord | 3.8e-16  | 1e-12  |
| ok | Order | cheby2: critical frequencies (band-stop, fminbound to 1e-5) | scipy.signal.cheb2ord | 7.76e-08  | 1e-06  |
| ok | Order | ellip: minimum order (18 templates) | scipy.signal.ellipord | 0  | 0  |
| ok | Order | ellip: critical frequencies (low, high, band-pass) | scipy.signal.ellipord | 0  | 1e-12  |
| ok | Order | ellip: critical frequencies (band-stop, fminbound to 1e-5) | scipy.signal.ellipord | 4.05e-08  | 1e-06  |
| ok | FIR | kaiserord: length and β | scipy.signal.kaiserord | 0  | 1e-12  |
| ok | FIR | firwin, Kaiser window (low, high, band-pass, band-stop) | scipy.signal.firwin | 1.25e-15  | 1e-12  |
| ok | FIR | firls, least squares (4 designs, up to 201 taps) | scipy.signal.firls | 1.51e-13  | 1e-08  |
| ok | FIR | remez, Parks-McClellan (4 designs): taps | scipy.signal.remez | 6.61e-05  | 0.001  |
| ok | FIR | remez: weighted peak error over SciPy's, − 1 | scipy.signal.remez | 0.000692  | 0.001  |
| ok | Filtering | sosfilt (3 order-16 band-passes) | scipy.signal.sosfilt | 0  | 1e-12  |
| ok | Filtering | sosfiltfilt, odd padding, steady-state start | scipy.signal.sosfiltfilt | 5.09e-15  | 1e-11  |
| ok | Template | Butterworth, minimum order (28/22/44/40): passband loss | scipy.signal.(sos)freqz | 1 dB | 1 dB |
| ok | Template | Butterworth: stopband level over −50 dB | scipy.signal.(sos)freqz | 0 dB | 1e-06 dB |
| ok | Template | Chebyshev I, minimum order (10/9/18/18): passband loss | scipy.signal.(sos)freqz | 1 dB | 1 dB |
| ok | Template | Chebyshev I: stopband level over −50 dB | scipy.signal.(sos)freqz | 0 dB | 1e-06 dB |
| ok | Template | Chebyshev II, minimum order (10/9/18/18): passband loss | scipy.signal.(sos)freqz | 1 dB | 1 dB |
| ok | Template | Chebyshev II: stopband level over −50 dB | scipy.signal.(sos)freqz | 0 dB | 1e-06 dB |
| ok | Template | elliptic, minimum order (6/6/12/12): passband loss | scipy.signal.(sos)freqz | 1 dB | 1 dB |
| ok | Template | elliptic: stopband level over −50 dB | scipy.signal.(sos)freqz | 9.95e-14 dB | 1e-06 dB |
| ok | Template | Kaiser, minimum order (142/146/180/164): passband loss | scipy.signal.(sos)freqz | 0.0241 dB | 1 dB |
| ok | Template | Kaiser: stopband level over −50 dB | scipy.signal.(sos)freqz | 0 dB | 1e-06 dB |
| ok | Template | least squares, minimum order (140/138/136/136): passband loss | scipy.signal.(sos)freqz | 0.127 dB | 1 dB |
| ok | Template | least squares: stopband level over −50 dB | scipy.signal.(sos)freqz | 0 dB | 1e-06 dB |
| ok | Template | equiripple, minimum order (88/84/94/98): passband loss | scipy.signal.(sos)freqz | 0.514 dB | 1 dB |
| ok | Template | equiripple: stopband level over −50 dB | scipy.signal.(sos)freqz | 0 dB | 1e-06 dB |

53/53 checks passed.

- Bessel: normalized to −3 dB at its edges (SciPy's `norm='mag'`); SciPy finds that point with a secant
  method at 1.5e-8, as tfr does, so its rows allow 1e-7.
- Parks-McClellan: written from the algorithm, not from SciPy's C code; both converge on the minimax
  solution of their grid (16 points per degree of freedom), the weighted peak errors within 0.1 % (tfr's
  lower on 3 of the 4 designs). SciPy runs with maxiter=100: at its default 25, it leaves the three-band
  design unconverged (24 times tfr's error).
- Template: each method's minimum order, checked on 16384 points of the response.
