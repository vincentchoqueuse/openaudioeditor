//! The pre-diagnosis: how much work a tile will take, before it is computed.
//!
//! The estimate counts operations from the structure of each method: FFTs at 5 N log₂ N, per-bin and per-row
//! work, the Wigner-Ville time smoothing. The per-bin weights are relative, not exact flop counts: a viewer turns
//! the estimate into milliseconds with a speed it measures on the machine, per method, then reduces the number of
//! columns, or declines, when a tile would exceed its budget.

use crate::cwt;
use crate::grid::Grid;
use crate::tile::{Method, Spec};
use crate::wvd::Wvd;

/// Operations of a complex FFT of n points.
pub fn fft(n: usize) -> f64 {
    let n = n.max(2) as f64;
    5.0 * n * n.log2()
}

/// Estimated operations of [`crate::tile::render`] for `spec` on `grid`.
pub fn estimate(spec: &Spec, grid: &Grid) -> f64 {
    let (cols, rows) = (grid.cols as f64, grid.rows as f64);
    let len = spec.len;
    let bins = (len / 2 + 1) as f64;
    let rows_map = rows * 4.0 + bins; // to_rows / row lookups
    let per_col = match spec.method {
        Method::Spectrogram => fft(len) + 4.0 * len as f64 + bins * 3.0 + rows_map,
        Method::Reassigned => 2.0 * fft(len) + 8.0 * len as f64 + bins * 40.0,
        Method::LevenbergMarquardt { .. } => 3.0 * fft(len) + 12.0 * len as f64 + bins * 130.0,
        Method::Synchrosqueezed => fft(len) + 6.0 * len as f64 + bins * 30.0 + rows * 3.0,
        Method::Scalogram { wavelet: m } | Method::SynchrosqueezedCwt { wavelet: m } => {
            let visits: f64 = (0..grid.rows)
                .map(|r| cwt::bins_for(len, &m, grid.centre_omega(r)))
                .sum();
            let squeeze = matches!(spec.method, Method::SynchrosqueezedCwt { .. });
            fft(len) + 4.0 * len as f64 + visits * 10.0 + rows * if squeeze { 40.0 } else { 4.0 }
        }
        Method::PseudoWignerVille | Method::SmoothedPseudoWignerVille { .. } => {
            let smooth = match spec.method {
                Method::SmoothedPseudoWignerVille { smooth } => smooth.min(len).max(1),
                _ => 1,
            };
            let seg = Wvd::segment_len(len, if smooth > 1 { smooth } else { 0 });
            2.0 * fft(seg) + fft(len) + len as f64 * smooth as f64 * 8.0 + rows_map
        }
        // the kernels that spread with the lag: about L/2 terms per lag on average (Born-Jordan: |τ|, so L/4)
        Method::ChoiWilliams { .. } | Method::BornJordan => {
            let seg = Wvd::segment_len(len, len);
            let terms = if matches!(spec.method, Method::BornJordan) {
                len as f64 / 4.0
            } else {
                len as f64 / 2.0
            };
            2.0 * fft(seg) + fft(len) + len as f64 * terms * 8.0 + rows_map
        }
        Method::Music { m, .. } | Method::RootMusic { m, .. } | Method::Esprit { m, .. } => {
            let m = crate::tile::subspace_m(m, len);
            let mf = m as f64;
            // covariance (sliding) and the symmetric eigen-decomposition (≈ 9 m³ with the vectors)
            let base = 2.0 * len as f64 * mf + 3.0 * mf * mf + 9.0 * mf * mf * mf;
            let r = mf / 2.0; // a guess: the order is known only once computed
            base + match spec.method {
                Method::Music { .. } => {
                    r * mf * mf + rows * crate::tile::MUSIC_POINTS as f64 * mf * 4.0
                }
                // roots of a degree 2m − 2 polynomial (≈ 10 n³ for the Hessenberg QR), amplitudes by least squares
                Method::RootMusic { .. } => {
                    10.0 * (2.0 * mf).powi(3) + r * mf * mf + len as f64 * r * r * 4.0
                }
                _ => {
                    9.0 * (2.0 * r).powi(3)
                        + 2.0 * mf * r * r * 4.0
                        + 10.0 * r.powi(3)
                        + len as f64 * r * r * 4.0
                }
            }
        }
    };
    let setup = match spec.method {
        Method::SynchrosqueezedCwt { .. } => rows * rows * 20.0, // the wavelets' sums per row
        _ => 0.0,
    };
    cols * per_col + setup
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{FreqAxis, Scale};
    use crate::window::Window;

    fn grid(cols: usize) -> Grid {
        Grid {
            t0: 0.0,
            t1: 48000.0,
            cols,
            rows: 400,
            rate: 48000.0,
            axis: FreqAxis {
                scale: Scale::Log,
                fmin: 50.0,
                fmax: 24000.0,
            },
        }
    }

    #[test]
    fn scales_with_columns_and_orders_the_methods() {
        let s = |m: Method, len: usize| Spec {
            method: m,
            window: Window::Hann,
            len,
        };
        let e = |m: Method, len: usize, cols: usize| estimate(&s(m, len), &grid(cols));
        // linear in the number of columns
        let (a, b) = (
            e(Method::Reassigned, 2048, 100),
            e(Method::Reassigned, 2048, 200),
        );
        assert!((b / a - 2.0).abs() < 1e-9);
        // the spectrogram is the cheapest; Levenberg-Marquardt costs more than classical reassignment;
        // smoothing the Wigner-Ville over 256 samples costs far more than the pseudo one
        let sp = e(Method::Spectrogram, 2048, 1000);
        assert!(e(Method::Reassigned, 2048, 1000) > sp);
        assert!(
            e(Method::LevenbergMarquardt { mu: 0.5 }, 2048, 1000)
                > e(Method::Reassigned, 2048, 1000)
        );
        assert!(
            e(
                Method::SmoothedPseudoWignerVille { smooth: 256 },
                2048,
                1000
            ) > 5.0 * e(Method::PseudoWignerVille, 2048, 1000)
        );
        // a longer frame makes the scalogram costlier
        assert!(
            e(
                Method::Scalogram {
                    wavelet: cwt::Wavelet::morlet(6.0)
                },
                8192,
                1000
            ) > e(
                Method::Scalogram {
                    wavelet: cwt::Wavelet::morlet(6.0)
                },
                2048,
                1000
            )
        );
    }
}
