# Third-party notices

OpenAudioEditor is under the MIT licence (`LICENSE`). It has no third-party runtime dependency in Rust; the web app's
build tools (Svelte, Vite) and its code editor (CodeMirror 6, with its JSON and JavaScript languages, loaded only
with the editor) are MIT. Some algorithms were ported from permissively licensed projects; those parts keep
their original licence and notices, listed here. The full texts are in `LICENSES/`.

## PyEMD — Apache License 2.0

Copyright Dawid Laszuk and the PyEMD contributors, <https://github.com/laszukdawid/PyEMD>.

`tfr/src/emd.rs` follows PyEMD's `EMD.py`, `EEMD.py` and `CEEMDAN.py` (v1.10.16) for the extrema detection, the
mirrored boundary conditions (after Rilling, Flandrin & Gonçalves's `emd.m`), the stopping rules and the CEEMDAN
loop. Changes: rewritten in Rust; Rilling et al.'s stopping criterion added; the EEMD average divides by all trials.
Licence: `LICENSES/Apache-2.0.txt`.

## SciPy — BSD 3-Clause

Copyright (c) 2001-2002 Enthought, Inc. 2003, SciPy Developers. All rights reserved.

`engine/src/dsp/design/` follows `scipy.signal`'s filter design (`_filter_design.py`, `_fir_filter_design.py`,
`_signaltools.py`, v1.18.1) for the analog prototypes (Butterworth, Chebyshev I and II, elliptic, Bessel), the
frequency transformations, the bilinear transform, the minimum-order formulas, the pairing of poles and zeros into
second-order sections, the windowed and least-squares FIR designs and the zero-phase filtering; and
`scipy.optimize.fminbound` for the band-stop order. Changes: rewritten in Rust. The Parks-McClellan design is written
from the algorithm (Parks & McClellan 1972; McClellan, Parks & Rabiner 1973), not from SciPy's C code. Licence:
`LICENSES/BSD-3-Clause-SciPy.txt`.

## librosa — ISC License

Copyright (c) 2013--2026, librosa development team, <https://github.com/librosa/librosa>.

`tfr/src/pitch.rs` follows librosa's `pyin` (`librosa/core/pitch.py`, v1.0.1) and the helpers it calls
(`autocorrelate`, `localmin`, `sequence.transition_local`, `transition_loop`, `viterbi`) for the difference function,
the candidates and their probabilities, the transition matrix and the pruned Viterbi decoding, so that both give the
same F0 path. Changes: rewritten in Rust; the Beta and Boltzmann priors computed in closed form (scipy.stats in
librosa); the notes segmentation is ours. Licence: `LICENSES/ISC-librosa.txt`.

## JAMA — public domain

`tfr/src/linalg.rs` follows the EISPACK routines tql2, orthes and hqr2 as JAMA (the Java matrix package of NIST
and MathWorks, 1998, released to the public domain) writes them, for the small blocks of the symmetric
eigen-decomposition and the eigenvalues of a general matrix. Changes: rewritten in Rust, QL on eigenvector rows,
eigenvalues only for the general case, balancing added, iteration caps. The tridiagonalization and the divide and
conquer are ours, written from the published algorithms. No licence applies; credited for the record.

## matplotlib colormaps — CC0

`web/ui/src/lib/colormap.js` interpolates nine anchor colours each of magma and viridis (Nathaniel Smith, Stéfan
van der Walt and Eric Firing, for matplotlib), released under CC0. No licence applies; credited for the record.

## Example sounds

No audio file is included. The sounds the page offers (Synthetic data) are computed in the browser from the
formulas of `web/ui/src/lib/generator.js` (MIT, as the rest).

## Not used

The Time-Frequency Toolbox (TFTB, GPL) and its Python port serve as references in `tfr/validation/` only, run on
the developer's machine; no code is taken from them. The same holds for librosa, ssqueezepy and PyWavelets,
which are validation references only, as is the `spectrum` package (BSD) for MUSIC.
