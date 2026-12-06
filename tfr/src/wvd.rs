//! The Cohen class in its time-lag form (Flandrin 1999; Hlawatsch & Boudreaux-Bartels 1992; Cohen 1995),
//! computed one time t at a time on the analytic signal z:
//! C(t, ω) = Σ_τ h(τ) [Σ_u G(u, τ) z(t + u + τ) z*(t + u − τ)] e^{−2iωτ}
//! h: a lag window of L samples (frequency smoothing: the "pseudo"), G the kernel, Σ_u G(u, τ) = 1 at every lag:
//! - pseudo Wigner-Ville: G = δ(u);
//! - smoothed pseudo Wigner-Ville: G = g(u), a time-smoothing window of Lg samples, the same at every lag;
//! - Choi-Williams (1989): its kernel e^{−(θν)²/σ} in time-lag, a Gaussian in u of spread growing with the lag
//!   ν = 2τ: G ∝ e^{−σ u² / (4ν²)} (σ large: towards Wigner-Ville; small: less interference, more smoothing);
//! - Born-Jordan (Cohen 1966; Jeong & Williams 1992): uniform over the cone |u| ≤ |ν|/2 = |τ|.
//!
//! The kernels that spread with the lag are cut at |u| < L/2 (they are normalized after). The FFT
//! over τ (L points) gives ω_k = πk / L, k = 0 … L−1, covering 0 … π. Real-valued (r(−τ) = r(τ)*), but not
//! positive: the interference terms between components oscillate around zero — that is what the smoothing g
//! attenuates. Normalized by Σh so that a sinusoid of amplitude A reads A² at its frequency.
//!
//! The analytic signal is computed by FFT over the whole segment (negative frequencies removed), so the segment
//! must reach beyond the lags used: `segment_len`.

use crate::complex::C64;
use crate::fft::Fft;
use crate::window::Window;

/// The kernel of a Cohen-class distribution, in time-lag form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kernel {
    /// The same time smoothing at every lag: Lg samples of Hann (0 or 1: none, the pseudo Wigner-Ville).
    Smoothed(usize),
    /// Choi-Williams, of parameter σ > 0.
    ChoiWilliams(f64),
    /// Born-Jordan.
    BornJordan,
}

/// A Cohen-class analyser: lag window, kernel and FFTs.
#[derive(Clone, Debug)]
pub struct Wvd {
    /// Lag window length L (power of two).
    pub len: usize,
    /// Time-smoothing length Lg (0 or 1: pseudo Wigner-Ville); for the kernels that spread with the lag, L.
    pub smooth: usize,
    h: Vec<f64>,
    /// The kernel at each lag |τ| = 0 … L/2 − 1: (u of its first value, its values), Σ = 1; one entry when it
    /// does not depend on the lag.
    g: Vec<(isize, Vec<f64>)>,
    hsum: f64,
    fft: std::rc::Rc<Fft>,
    seg_fft: std::rc::Rc<Fft>,
    seg: usize,
}

impl Wvd {
    /// Segment length a column needs: room for the lags (L) and the smoothing (Lg), doubled for the analytic
    /// signal's edges, as a power of two.
    pub fn segment_len(len: usize, smooth: usize) -> usize {
        (2 * (len + smooth.min(len))).next_power_of_two()
    }

    /// The (smoothed) pseudo Wigner-Ville: `len` (power of two ≥ 8): lag window; `smooth` ≤ len: time smoothing
    /// (Hann); `kind`: lag window shape.
    pub fn new(kind: Window, len: usize, smooth: usize) -> Self {
        Self::cohen(kind, len, Kernel::Smoothed(smooth))
    }

    /// A Cohen-class distribution of kernel `kernel`, lag window `kind` of `len` samples (power of two ≥ 8).
    pub fn cohen(kind: Window, len: usize, kernel: Kernel) -> Self {
        assert!(
            len.is_power_of_two() && len >= 8,
            "lag window length must be a power of two ≥ 8"
        );
        // lag window on τ = −L/2 … L/2 − 1, centred at τ = 0
        let h: Vec<f64> = (0..len)
            .map(|i| kind.eval(i as f64 - (len / 2) as f64, len).0)
            .collect();
        let normalized = |v: Vec<f64>| {
            let s: f64 = v.iter().sum();
            v.into_iter().map(|x| x / s).collect::<Vec<f64>>()
        };
        // the kernels that spread with the lag: u within ±(L/2 − 1), cut where the kernel is below 1e-6 of its peak
        let reach = (len / 2 - 1) as isize;
        let per_lag = |w: &dyn Fn(isize, isize) -> f64, extent: &dyn Fn(isize) -> isize| {
            (0..len as isize / 2)
                .map(|tau| {
                    let e = extent(tau).min(reach);
                    (-e, normalized((-e..=e).map(|u| w(u, tau)).collect()))
                })
                .collect::<Vec<_>>()
        };
        let (smooth, g) = match kernel {
            Kernel::Smoothed(lg) => {
                let lg = lg.min(len);
                let g = if lg > 1 {
                    let raw = (0..lg)
                        .map(|i| Window::Hann.eval(i as f64 - (lg / 2) as f64, lg).0)
                        .collect();
                    (-((lg / 2) as isize), normalized(raw))
                } else {
                    (0, vec![1.0])
                };
                (lg, vec![g])
            }
            Kernel::ChoiWilliams(sigma) => {
                let sigma = sigma.max(1e-3);
                // e^{−σ u² / (4ν²)}, ν = 2τ: below 1e-6 past |u| = 2ν √(ln 1e6 / σ)
                let w = move |u: isize, tau: isize| {
                    if tau == 0 {
                        f64::from(u == 0)
                    } else {
                        (-sigma * (u * u) as f64 / (16.0 * (tau * tau) as f64)).exp()
                    }
                };
                let extent =
                    move |tau: isize| (4.0 * tau as f64 * (13.82 / sigma).sqrt()).ceil() as isize;
                (len, per_lag(&w, &extent))
            }
            Kernel::BornJordan => (len, per_lag(&|_, _| 1.0, &|tau| tau)),
        };
        let seg = Self::segment_len(len, smooth);
        Wvd {
            len,
            smooth,
            hsum: h.iter().sum(),
            h,
            g,
            fft: Fft::cached(len),
            seg_fft: Fft::cached(seg),
            seg,
        }
    }

    /// The segment length its columns need (see [`Wvd::segment_len`]).
    pub fn seg(&self) -> usize {
        self.seg
    }

    /// The analytic signal of a real segment (negative frequencies removed, positive doubled).
    pub fn analytic(&self, x: &[f64]) -> Vec<C64> {
        let n = self.seg;
        let mut z: Vec<C64> = x.iter().take(n).map(|&v| C64::new(v, 0.0)).collect();
        z.resize(n, C64::ZERO);
        self.seg_fft.forward(&mut z);
        for (k, v) in z.iter_mut().enumerate() {
            if k > 0 && k < n / 2 {
                *v = v.scale(2.0);
            } else if k > n / 2 {
                *v = C64::ZERO;
            }
        }
        self.seg_fft.inverse(&mut z);
        z
    }

    /// The distribution at the centre of the segment `x` (length `seg()`, centred at seg/2): L values, ω_k = πk/L.
    pub fn column(&self, x: &[f64]) -> Vec<f64> {
        let z = self.analytic(x);
        let c = (self.seg / 2) as isize;
        let l = self.len as isize;
        let mut r = vec![C64::ZERO; self.len];
        for tau in -(l / 2 - 1)..(l / 2) {
            let h = self.h[(tau + l / 2) as usize];
            if h == 0.0 {
                continue;
            }
            let (u0, g) = &self.g[(tau.unsigned_abs()).min(self.g.len() - 1)];
            let mut acc = C64::ZERO;
            for (j, &gv) in g.iter().enumerate() {
                let u = j as isize + u0;
                let a = z[(c + u + tau) as usize];
                let b = z[(c + u - tau) as usize];
                acc += (a * b.conj()).scale(gv);
            }
            r[tau.rem_euclid(l) as usize] = acc.scale(h / self.hsum);
        }
        self.fft.forward(&mut r);
        r.iter().map(|v| v.re).collect()
    }

    /// ω of value k of a column (rad / sample).
    pub fn omega(&self, k: usize) -> f64 {
        core::f64::consts::PI * k as f64 / self.len as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals;
    use core::f64::consts::PI;

    fn column_at(w: &Wvd, x: &[f64], t: usize) -> Vec<f64> {
        let s = w.seg();
        let seg: Vec<f64> = (0..s)
            .map(|i| x.get((t + i).wrapping_sub(s / 2)).copied().unwrap_or(0.0))
            .collect();
        w.column(&seg)
    }

    #[test]
    fn sinusoid_reads_its_power_at_its_frequency() {
        let w = Wvd::new(Window::Hann, 512, 0);
        let k0 = 100; // ω = πk/L: a sinusoid on the grid
        let f = 0.5 * k0 as f64 / 512.0;
        let x = signals::fmconst(8000, f, 0.7);
        let c = column_at(&w, &x, 4000);
        let peak = (0..c.len()).max_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap();
        assert_eq!(peak, k0);
        assert!((c[k0] - 0.49).abs() < 0.01, "{}", c[k0]);
    }

    #[test]
    fn every_kernel_reads_a_sinusoid_at_its_power() {
        let k0 = 100;
        let f = 0.5 * k0 as f64 / 512.0;
        let x = signals::fmconst(8000, f, 0.7);
        for kernel in [
            Kernel::ChoiWilliams(1.0),
            Kernel::ChoiWilliams(10.0),
            Kernel::BornJordan,
        ] {
            let w = Wvd::cohen(Window::Hann, 512, kernel);
            let c = column_at(&w, &x, 4000);
            let peak = (0..c.len()).max_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap();
            assert_eq!(peak, k0, "{kernel:?}");
            assert!((c[k0] - 0.49).abs() < 0.01, "{kernel:?}: {}", c[k0]);
        }
    }

    #[test]
    fn kernels_are_normalized_and_spread_with_the_lag() {
        let w = Wvd::cohen(Window::Hann, 256, Kernel::BornJordan);
        assert_eq!(w.g.len(), 128);
        for (tau, (u0, g)) in w.g.iter().enumerate() {
            assert_eq!(*u0, -(tau as isize).min(127)); // the cone |u| ≤ |τ|
            assert!((g.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        }
        let cw = Wvd::cohen(Window::Hann, 256, Kernel::ChoiWilliams(1.0));
        let spread = |t: usize| {
            let (u0, g) = &cw.g[t];
            g.iter()
                .enumerate()
                .map(|(j, v)| v * ((j as isize + u0) as f64).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        // a Gaussian of σ_u = √8 |τ| / √σ, until the cut at L/2
        assert!(
            (spread(4) / (8f64.sqrt() * 4.0) - 1.0).abs() < 0.02,
            "{}",
            spread(4)
        );
        assert!(spread(20) > spread(10) && spread(10) > spread(5));
        assert_eq!(cw.g[0].1, vec![1.0]);
    }

    #[test]
    fn linear_chirp_is_perfectly_concentrated() {
        // the WV of a linear chirp is a line on its instantaneous frequency
        let n = 16384;
        let (f0, f1) = (0.05, 0.3);
        let x = signals::fmlin(n, f0, f1, 1.0);
        let w = Wvd::new(Window::Hann, 1024, 0);
        for t in [4000usize, 8000, 12000] {
            let c = column_at(&w, &x, t);
            let peak = (0..c.len()).max_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap();
            let want = 2.0 * PI * (f0 + (f1 - f0) * t as f64 / (n - 1) as f64);
            assert!(
                (w.omega(peak) - want).abs() <= PI / 1024.0,
                "t {t}: ω {} want {want}",
                w.omega(peak)
            );
        }
    }

    #[test]
    fn smoothing_attenuates_the_interference_terms() {
        // two tones at f1 and f2: the WV puts an oscillating interference term midway; time smoothing kills it
        let n = 16384;
        let (f1, f2) = (0.1, 0.2);
        let x: Vec<f64> = signals::fmconst(n, f1, 1.0)
            .iter()
            .zip(signals::fmconst(n, f2, 1.0))
            .map(|(a, b)| a + b)
            .collect();
        let mid = |w: &Wvd| {
            // largest |value| near the midpoint frequency over a few times (the term oscillates in time)
            let k = (0.5 * (f1 + f2) * 2.0 * w.len as f64).round() as usize;
            (0..8)
                .map(|i| column_at(w, &x, 6000 + 13 * i)[k].abs())
                .fold(0.0, f64::max)
        };
        let auto = |w: &Wvd| column_at(w, &x, 6000)[(f1 * 2.0 * w.len as f64).round() as usize];
        let pwv = Wvd::new(Window::Hann, 512, 0);
        let spwv = Wvd::new(Window::Hann, 512, 256);
        assert!(
            mid(&pwv) > 0.5 * auto(&pwv),
            "the pseudo WV shows the interference ({} vs {})",
            mid(&pwv),
            auto(&pwv)
        );
        assert!(
            mid(&spwv) < 0.05 * auto(&spwv),
            "the smoothed one removes it ({} vs {})",
            mid(&spwv),
            auto(&spwv)
        );
        // the Cohen kernels that spread with the lag attenuate it too, keeping the tones
        for kernel in [Kernel::ChoiWilliams(1.0), Kernel::BornJordan] {
            let w = Wvd::cohen(Window::Hann, 512, kernel);
            assert!(
                mid(&w) < 0.2 * auto(&w) && auto(&w) > 0.8,
                "{kernel:?}: interference {} vs tone {}",
                mid(&w),
                auto(&w)
            );
        }
    }
}
