//! # tfr — time-frequency representations in Rust
//!
//! A dependency-free library of time-frequency analysis for real signals, meant to run the same everywhere:
//! natively, in the browser (WebAssembly) and from Python. Everything is computed in `f64`.
//!
//! | Module      | What it gives                                                                               |
//! |-------------|---------------------------------------------------------------------------------------------|
//! | [`stft`]    | the STFT in the window-centred convention, with the derived windows ([`window`])            |
//! | [`reassign`]| spectrogram, classical and Levenberg-Marquardt reassignment                                 |
//! | [`sst`]     | synchrosqueezed STFT and its exact inverse                                                  |
//! | [`cwt`]     | continuous wavelet transform (Morlet, Morse, Bump, Paul, Mexican hat), its synchrosqueezing |
//! | [`wvd`]     | pseudo and smoothed pseudo Wigner-Ville distributions                                       |
//! | [`emd`]     | empirical mode decomposition (EMD, EEMD, CEEMDAN) and the Hilbert spectrum of its modes     |
//! | [`demod`]   | instantaneous amplitude and frequency of one component: analytic signal, Teager-Kaiser (DESA-1) |
//! | [`pitch`]   | F0 by pYIN (probabilistic YIN, Viterbi-smoothed) and the notes it holds                       |
//! | [`multipitch`]| several notes at once (a piano, a guitar): a harmonic non-negative model, the strings' inharmonicity fitted |
//! | [`beat`]    | tempo and beats: onset strength, tempo by autocorrelation, beats by dynamic programming      |
//! | [`subspace`]| high-resolution lines: MUSIC pseudospectrum, root-MUSIC, ESPRIT, the order by MDL / AIC   |
//! | [`tile`]    | any of them on a screen-sized [`grid`], for viewers; [`cost`] predicts the work beforehand  |
//! | [`linalg`]  | small dense linear algebra: symmetric and general eigenvalues, polynomial roots, LU, least squares |
//! | [`signals`] | test signals with known structure; [`measures`]: Rényi entropy                              |
//!
//! Conventions: times in samples, frequencies in rad / sample (ω = 2πf / rate); spectrogram values normalized so
//! that a sinusoid of amplitude A reads A².
//!
//! ```
//! use tfr::{reassign::{reassigned_spectrogram, Reassign}, signals, Stft, Window};
//! let x = signals::fmlin(4096, 0.05, 0.4, 1.0); // a linear chirp
//! let mut s = Stft::new(Window::Hann, 256, 512);
//! let rs = reassigned_spectrogram(&mut s, &x, 16, Reassign::LevenbergMarquardt { mu: 0.5 });
//! assert_eq!(rs.freqs.len(), 257);
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod beat;
pub mod complex;
pub mod cost;
pub mod cwt;
pub mod demod;
pub mod emd;
pub mod fft;
pub mod grid;
pub mod linalg;
pub mod measures;
pub mod multipitch;
pub mod pitch;
pub mod reassign;
pub mod signals;
pub mod sst;
pub mod stft;
pub mod subspace;
pub mod tile;
pub mod window;
pub mod wvd;

pub use complex::C64;
pub use grid::{FreqAxis, Grid, Scale};
pub use stft::{Frame, Need, Stft, Tfr};
pub use tile::{render, Method, Spec};
pub use window::{Window, WindowSet};
