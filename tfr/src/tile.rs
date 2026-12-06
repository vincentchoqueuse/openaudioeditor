//! What a viewer draws: one time-frequency representation of a visible range, on a screen-sized [`Grid`].
//!
//! The caller cuts one segment of [`Spec::segment_len`] samples per column, centred on `centres[c]` (in samples),
//! and [`render`] turns them into energies per cell, normalized so that a full-scale sinusoid reads 1.0 (0 dBFS)
//! whatever the method. [`crate::cost::estimate`] predicts the work beforehand.

use crate::complex::C64;
use crate::cwt::{self, Shape, Wavelet};
use crate::grid::Grid;
use crate::reassign::{position, spectrogram_scale, Reassign};
use crate::stft::{Need, Stft};
use crate::subspace::{self, Order};
use crate::window::Window;
use crate::wvd::{Kernel, Wvd};
use core::f64::consts::PI;

/// A time-frequency representation and its parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    /// |STFT|²: each row takes the max of the bins it covers, or interpolates when narrower than a bin.
    Spectrogram,
    /// Each bin's energy moved to the cell of its reassigned (t̂, ω̂), divided by the window's ENBW.
    Reassigned,
    /// As `Reassigned`, with the Levenberg-Marquardt step of damping μ.
    LevenbergMarquardt {
        /// Damping μ ≥ 0.
        mu: f64,
    },
    /// Each bin's complex value added into the row of its ω̂, in its own column.
    Synchrosqueezed,
    /// |W|² of the CWT at each row's centre frequency (the wavelet's peak there).
    Scalogram {
        /// The analytic wavelet.
        wavelet: Wavelet,
    },
    /// Each row's W moved to the row of its ω̂, divided by the wavelets' sum there.
    SynchrosqueezedCwt {
        /// The analytic wavelet.
        wavelet: Wavelet,
    },
    /// Pseudo Wigner-Ville; negative values (interference) shown as 0.
    PseudoWignerVille,
    /// Choi-Williams: the Cohen class of kernel e^{−(θν)²/σ} (the lag window as the pseudo Wigner-Ville's).
    ChoiWilliams {
        /// σ > 0: large, towards Wigner-Ville; small, less interference, more smoothing.
        sigma: f64,
    },
    /// Born-Jordan: the Cohen class of kernel uniform over the cone |u| ≤ |τ|.
    BornJordan,
    /// Smoothed pseudo Wigner-Ville.
    SmoothedPseudoWignerVille {
        /// Time smoothing, in samples.
        smooth: usize,
    },
    /// The MUSIC pseudospectrum P of each column's segment (no window), shown between the model's levels: P's
    /// floor (1) at the noise's, 4σ²/m (σ²: the mean of the noise eigenvalues; what white noise reads in an
    /// m-sample rectangular window), its peak at the strongest line's, 4((λ₁ + λ₂)/2 − σ²)/m (A² for a sinusoid
    /// of amplitude A), and in between linear in dB. Not an energy distribution.
    Music {
        /// Size of the covariance matrix.
        m: usize,
        /// The signal subspace's dimension.
        order: Order,
    },
    /// The lines root-MUSIC finds in each column's segment, each at its frequency with its energy A² (amplitude by
    /// least squares on the segment).
    RootMusic {
        /// Size of the covariance matrix.
        m: usize,
        /// The signal subspace's dimension.
        order: Order,
    },
    /// The lines TLS-ESPRIT finds in each column's segment, as `RootMusic`; the amplitude at the segment's centre
    /// (a damped line decays across it).
    Esprit {
        /// Size of the covariance matrix.
        m: usize,
        /// The signal subspace's dimension.
        order: Order,
    },
}

impl Method {
    /// Whether the method moves values with the window's derivatives (exact only with windows that
    /// [`Window::suits_reassignment`]).
    pub fn reassigns(&self) -> bool {
        matches!(
            self,
            Method::Reassigned | Method::LevenbergMarquardt { .. } | Method::Synchrosqueezed
        )
    }
}

/// A tile's method, window shape and analysis length.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// The representation.
    pub method: Method,
    /// The window shape (STFT window, Wigner-Ville lag window; unused by the CWT).
    pub window: Window,
    /// The analysis length, a power of two: STFT window, CWT frame or Wigner-Ville lag window.
    pub len: usize,
}

impl Spec {
    /// Samples each column's segment must hold.
    pub fn segment_len(&self) -> usize {
        match self.method {
            Method::PseudoWignerVille => Wvd::segment_len(self.len, 0),
            Method::SmoothedPseudoWignerVille { smooth } => Wvd::segment_len(self.len, smooth),
            Method::ChoiWilliams { .. } | Method::BornJordan => {
                Wvd::segment_len(self.len, self.len)
            }
            _ => self.len,
        }
    }
}

/// Energies of the grid's cells (`rows * cols`, row 0 = top), from `frames` (`cols` segments of
/// [`Spec::segment_len`] samples, one after the other) centred at `centres`.
///
/// # Panics
/// If `frames` or `centres` are too short for the grid.
pub fn render(frames: &[f64], centres: &[f64], grid: &Grid, spec: &Spec) -> Vec<f64> {
    let seg = spec.segment_len();
    assert!(
        frames.len() >= grid.cols * seg && centres.len() >= grid.cols,
        "frames or centres too short"
    );
    let columns = Columns {
        frames,
        seg,
        len: spec.len,
    };
    let mut out = vec![0.0; grid.rows * grid.cols];
    match spec.method {
        Method::Spectrogram => spectrogram(&columns, grid, spec.window, &mut out),
        Method::Reassigned => reassigned(
            &columns,
            centres,
            grid,
            spec.window,
            Reassign::Classical,
            &mut out,
        ),
        Method::LevenbergMarquardt { mu } => reassigned(
            &columns,
            centres,
            grid,
            spec.window,
            Reassign::LevenbergMarquardt { mu },
            &mut out,
        ),
        Method::Synchrosqueezed => synchrosqueezed(&columns, grid, spec.window, &mut out),
        Method::Scalogram { wavelet } => wavelets(&columns, grid, wavelet, false, &mut out),
        Method::SynchrosqueezedCwt { wavelet } => wavelets(&columns, grid, wavelet, true, &mut out),
        Method::PseudoWignerVille => {
            wigner_ville(&columns, grid, spec.window, Kernel::Smoothed(0), &mut out)
        }
        Method::ChoiWilliams { sigma } => wigner_ville(
            &columns,
            grid,
            spec.window,
            Kernel::ChoiWilliams(sigma),
            &mut out,
        ),
        Method::BornJordan => {
            wigner_ville(&columns, grid, spec.window, Kernel::BornJordan, &mut out)
        }
        Method::SmoothedPseudoWignerVille { smooth } => wigner_ville(
            &columns,
            grid,
            spec.window,
            Kernel::Smoothed(smooth),
            &mut out,
        ),
        Method::Music { m, order } => music(&columns, grid, m, order, &mut out),
        Method::RootMusic { m, order } => lines(&columns, grid, m, order, false, &mut out),
        Method::Esprit { m, order } => lines(&columns, grid, m, order, true, &mut out),
    }
    out
}

/// The covariance size a segment of `len` samples allows for a requested m: at least 4, at most len / 2.
pub fn subspace_m(m: usize, len: usize) -> usize {
    m.clamp(4, (len / 2).max(4))
}

/// Points the pseudospectrum is evaluated at in each row (its max shown): its peaks are sharp.
pub const MUSIC_POINTS: usize = 5;

fn music(cols: &Columns, grid: &Grid, m: usize, order: Order, out: &mut [f64]) {
    let m = subspace_m(m, cols.len);
    let to_omega = 2.0 * PI / grid.rate;
    // each row's evaluation points (rad / sample), the same for every column
    let points: Vec<Vec<f64>> = (0..grid.rows)
        .map(|r| {
            let (lo, hi) = grid.band(r);
            (0..MUSIC_POINTS)
                .map(|i| (lo + (hi - lo) * (i as f64 + 0.5) / MUSIC_POINTS as f64) * to_omega)
                .collect()
        })
        .collect();
    let mut col = vec![0.0; grid.rows];
    for c in 0..grid.cols {
        let x = cols.window(c);
        if x.iter().all(|v| v.abs() < 1e-10) {
            continue; // silence: nothing to find
        }
        let md = subspace::model(x, m, order, true);
        let d = md.noise_sums();
        for (v, pts) in col.iter_mut().zip(&points) {
            *v = pts.iter().map(|&w| md.pseudo_at(&d, w)).fold(0.0, f64::max);
        }
        let lam = &md.eig.values;
        let sigma2 = (lam[md.r..].iter().sum::<f64>() / (m - md.r) as f64).max(1e-30);
        // a sinusoid's pair of eigenvalues straddle m·A²/4: their mean
        let pair = (lam[0] + lam[1.min(m - 1)]) / 2.0;
        let (floor, line) = (
            4.0 * sigma2 / m as f64,
            4.0 * (pair - sigma2).max(sigma2) / m as f64,
        );
        let top = col.iter().cloned().fold(1.0, f64::max).ln();
        for (r, v) in col.iter().enumerate() {
            let t = if top > 0.0 {
                (v.max(1.0).ln() / top).min(1.0)
            } else {
                0.0
            };
            out[r * grid.cols + c] = floor * (line / floor).powf(t);
        }
    }
}

fn lines(cols: &Columns, grid: &Grid, m: usize, order: Order, esprit: bool, out: &mut [f64]) {
    let m = subspace_m(m, cols.len);
    for c in 0..grid.cols {
        let x = cols.window(c);
        if x.iter().all(|v| v.abs() < 1e-10) {
            continue;
        }
        // ESPRIT reads the damping only without the forward-backward averaging
        let md = subspace::model(x, m, order, !esprit);
        let found: Vec<(f64, f64)> = if esprit {
            md.esprit()
        } else {
            md.root_music().into_iter().map(|(w, _)| (w, 0.0)).collect()
        };
        let half = x.len() as f64 / 2.0;
        for l in subspace::amplitudes(x, &found) {
            let a = l.amplitude * (-l.damping * half).exp();
            if let (true, Some(r)) = (a.is_finite(), grid.row(l.omega)) {
                let cell = &mut out[r * grid.cols + c];
                *cell = cell.max(a * a);
            }
        }
    }
}

/// The columns' segments.
struct Columns<'a> {
    frames: &'a [f64],
    seg: usize,
    len: usize,
}

impl Columns<'_> {
    /// The whole segment of column c.
    fn segment(&self, c: usize) -> &[f64] {
        &self.frames[c * self.seg..(c + 1) * self.seg]
    }
    /// Its central `len` samples: the analysis window.
    fn window(&self, c: usize) -> &[f64] {
        let start = c * self.seg + (self.seg - self.len) / 2;
        &self.frames[start..start + self.len]
    }
}

fn spectrogram(cols: &Columns, grid: &Grid, window: Window, out: &mut [f64]) {
    let mut stft = Stft::new(window, cols.len, cols.len);
    let scale = spectrogram_scale(&stft);
    let step = 2.0 * PI / cols.len as f64;
    for c in 0..grid.cols {
        let e: Vec<f64> = stft
            .frame(cols.window(c), Need::Plain)
            .h
            .iter()
            .map(|v| v.norm_sqr() * scale)
            .collect();
        to_rows(&e, step, grid, out, c, false);
    }
}

fn reassigned(
    cols: &Columns,
    centres: &[f64],
    grid: &Grid,
    window: Window,
    how: Reassign,
    out: &mut [f64],
) {
    let mut stft = Stft::new(window, cols.len, cols.len);
    let norm = spectrogram_scale(&stft) / stft.win.enbw(stft.nfft);
    // A value sent further than the window reaches (half its length) is dropped: the ratio X_th / X_h is unbounded
    // near a zero of the spectrogram, where it scatters specks of almost no energy anywhere. It also makes a column
    // depend only on its neighbours within half a window, so a tile can be computed in parts.
    let reach = cols.len as f64 / 2.0;
    for (c, &tc) in centres.iter().enumerate().take(grid.cols) {
        let f = stft.frame(cols.window(c), how.need());
        for k in 0..stft.bins() {
            let en = f.h[k].norm_sqr() * norm;
            if en < 1e-16 {
                continue;
            }
            let Some((dt, w)) = position(&f, k, stft.omega(k), how) else {
                continue;
            };
            if dt.abs() > reach {
                continue;
            }
            if let (Some(cc), Some(r)) = (grid.col(tc + dt), grid.row(w)) {
                out[r * grid.cols + cc] += en;
            }
        }
    }
}

fn synchrosqueezed(cols: &Columns, grid: &Grid, window: Window, out: &mut [f64]) {
    let mut stft = Stft::new(window, cols.len, cols.len);
    // a sinusoid's bins sum to nfft·h(0)·A/2
    let k_amp = 2.0 / (stft.nfft as f64 * stft.win.h[stft.win.centre]);
    let mut acc = vec![C64::ZERO; grid.rows];
    for c in 0..grid.cols {
        let f = stft.frame(cols.window(c), Need::Freq);
        acc.fill(C64::ZERO);
        for k in 1..stft.bins() - 1 {
            let v = f.h[k];
            if v.norm_sqr() < 1e-300 {
                continue;
            }
            let w = stft.omega(k) - (f.dh[k] / v).im;
            if let Some(r) = (0.0..=PI).contains(&w).then(|| grid.row(w)).flatten() {
                acc[r] += v.scale(k_amp);
            }
        }
        for (r, v) in acc.iter().enumerate() {
            out[r * grid.cols + c] = v.norm_sqr();
        }
    }
}

fn wavelets(cols: &Columns, grid: &Grid, m: Wavelet, squeeze: bool, out: &mut [f64]) {
    let len = cols.len;
    let mut stft = Stft::new(Window::Rect, len, len);
    let wf: Vec<f64> = (0..grid.rows).map(|r| grid.centre_omega(r)).collect();
    // rows whose wavelet does not fit in the frame stay empty (it would wrap around)
    let lowest = m.min_omega(len);
    // synchrosqueezing: the sum of all rows' wavelets at each row's frequency (what a sinusoid's W add up to)
    let shape = Shape::new(m);
    let norm: Vec<f64> = if squeeze {
        wf.iter()
            .map(|&w| wf.iter().map(|&q| shape.psi(w, q)).sum::<f64>().max(1e-12))
            .collect()
    } else {
        Vec::new()
    };
    let mut acc = vec![C64::ZERO; grid.rows];
    for c in 0..grid.cols {
        let x = stft.frame(cols.window(c), Need::Plain).h;
        acc.fill(C64::ZERO);
        for (r, &w_r) in wf.iter().enumerate() {
            if w_r < lowest {
                continue;
            }
            let (w, dw) = cwt::coefficient(&x, len, &shape, w_r);
            if !squeeze {
                out[r * grid.cols + c] = w.norm_sqr();
            } else if let Some(rr) = cwt::omega_hat(w, dw).and_then(|wh| grid.row(wh)) {
                acc[rr] += w;
            }
        }
        if squeeze {
            for (r, (v, n)) in acc.iter().zip(&norm).enumerate() {
                out[r * grid.cols + c] = v.scale(1.0 / n).norm_sqr();
            }
        }
    }
}

fn wigner_ville(cols: &Columns, grid: &Grid, window: Window, kernel: Kernel, out: &mut [f64]) {
    let w = Wvd::cohen(window, cols.len, kernel);
    let step = PI / cols.len as f64;
    for c in 0..grid.cols {
        to_rows(&w.column(cols.segment(c)), step, grid, out, c, true);
    }
}

/// Row values from a column sampled every `step` rad/sample: the max of the values a row covers, and for a row
/// narrower than a step a linear interpolation (`signed` false: energies, smooth) or the max of the two values
/// around it (`signed` true: the Wigner-Ville's oscillating interference terms would make an abrupt boundary
/// where the max gives way to the interpolation). Negative results are shown as 0.
fn to_rows(v: &[f64], step: f64, grid: &Grid, out: &mut [f64], col: usize, signed: bool) {
    let last = (v.len() - 1) as f64;
    let hz = grid.rate / (2.0 * PI);
    for r in 0..grid.rows {
        let (lo, hi) = grid.band(r);
        let (lo, hi) = (lo / hz / step, hi / hz / step);
        let (k0, k1) = (lo.ceil().max(0.0) as usize, hi.floor().min(last) as usize);
        let val = if hi - lo >= 1.0 && k1 >= k0 {
            v[k0..=k1].iter().fold(f64::NEG_INFINITY, |m, &x| m.max(x))
        } else {
            let k = ((lo + hi) / 2.0).clamp(0.0, last);
            let i = (k.floor() as usize).min(v.len() - 2);
            if signed {
                v[i].max(v[i + 1])
            } else {
                let fr = k - i as f64;
                v[i] * (1.0 - fr) + v[i + 1] * fr
            }
        };
        out[r * grid.cols + col] = val.max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{FreqAxis, Scale};
    use crate::signals;

    fn tile_of(x: &[f64], method: Method, scale: Scale) -> (Vec<f64>, Grid) {
        let spec = Spec {
            method,
            window: Window::Hann,
            len: 1024,
        };
        let (cols, rows) = (32, 200);
        let grid = Grid {
            t0: 0.0,
            t1: x.len() as f64,
            cols,
            rows,
            rate: 48000.0,
            axis: FreqAxis {
                scale,
                fmin: 50.0,
                fmax: 24000.0,
            },
        };
        let seg = spec.segment_len();
        let centres: Vec<f64> = (0..cols)
            .map(|c| ((c as f64 + 0.5) * x.len() as f64 / cols as f64).floor())
            .collect();
        let mut frames = vec![0.0; cols * seg];
        for (c, &t) in centres.iter().enumerate() {
            for j in 0..seg {
                let i = t as isize + j as isize - (seg / 2) as isize;
                frames[c * seg + j] = usize::try_from(i)
                    .ok()
                    .and_then(|i| x.get(i))
                    .copied()
                    .unwrap_or(0.0);
            }
        }
        (render(&frames, &centres, &grid, &spec), grid)
    }

    // every method once (a function: the wavelets are measured when made)
    fn all() -> [Method; 13] {
        [
            Method::Spectrogram,
            Method::Reassigned,
            Method::LevenbergMarquardt { mu: 0.5 },
            Method::Synchrosqueezed,
            Method::Scalogram {
                wavelet: Wavelet::morlet(6.0),
            },
            Method::SynchrosqueezedCwt {
                wavelet: Wavelet::morlet(6.0),
            },
            Method::PseudoWignerVille,
            Method::SmoothedPseudoWignerVille { smooth: 256 },
            Method::ChoiWilliams { sigma: 1.0 },
            Method::BornJordan,
            Method::Music {
                m: 32,
                order: Order::Mdl,
            },
            Method::RootMusic {
                m: 32,
                order: Order::Mdl,
            },
            Method::Esprit {
                m: 32,
                order: Order::Aic,
            },
        ]
    }

    #[test]
    fn full_scale_sine_reads_one_with_every_method() {
        // on a bin (22 × 48000 / 1024 Hz), so that the spectrogram has no scalloping loss
        let f0 = 22.0 * 48000.0 / 1024.0;
        let x = signals::fmconst(48000, f0 / 48000.0, 1.0);
        for method in all() {
            let (t, g) = tile_of(&x, method, Scale::Linear);
            let c = g.cols / 2;
            let column: Vec<f64> = (0..g.rows).map(|r| t[r * g.cols + c]).collect();
            let at = (0..g.rows)
                .max_by(|&a, &b| column[a].total_cmp(&column[b]))
                .unwrap();
            let want = g.row(2.0 * PI * f0 / 48000.0).unwrap();
            // the scalogram's rows sample a Gaussian in frequency: within a row of the peak, ≥ −0.5 dB
            assert!(
                (column[at] - 1.0).abs() < 0.12,
                "{method:?}: peak {}",
                column[at]
            );
            assert!(at.abs_diff(want) <= 1, "{method:?}: row {at}, want {want}");
        }
    }

    #[test]
    fn sharper_than_the_spectrogram() {
        let x = signals::fmlin(48000, 0.01, 0.3, 1.0);
        let h = |m: Method| crate::measures::renyi(&tile_of(&x, m, Scale::Linear).0, 3.0);
        let sp = h(Method::Spectrogram);
        for m in [
            Method::Reassigned,
            Method::Synchrosqueezed,
            Method::PseudoWignerVille,
        ] {
            assert!(h(m) < sp - 0.3, "{m:?}: Rényi {} vs spectrogram {sp}", h(m));
        }
        // with every wavelet
        for w in [
            Wavelet::morlet(6.0),
            Wavelet::unpack(1000.0),
            Wavelet::unpack(2000.0),
            Wavelet::paul(4.0),
            Wavelet::mexican_hat(),
        ] {
            let sc = h(Method::Scalogram { wavelet: w });
            let sq = h(Method::SynchrosqueezedCwt { wavelet: w });
            assert!(
                sq < sc - 0.5,
                "synchrosqueezing must sharpen the scalogram ({:?}: {sq} vs {sc})",
                w.kind
            );
        }
    }
}
