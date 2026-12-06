//! Continuous wavelet transform with analytic wavelets (Morlet, generalized Morse, Bump, Paul, Mexican hat), and
//! its synchrosqueezing.
//!
//! Computed one frame at a time, in the frequency domain: X(ω_k) is the FFT of the (rectangular) frame centred at
//! t, and for a row of centre frequency ω_f (rad / sample)
//! W(t, ω_f) = (2 / N) Σ_k X(ω_k) Ψ(ω_k / ω_f)
//! where Ψ(u) is the wavelet in frequency, its peak at u = 1 and worth 1 there: a sinusoid of amplitude A reads
//! |W| = A at its own frequency, whatever the wavelet (L¹ normalization: what an audio scalogram should show).
//! - Morlet: Ψ(u) = exp(−ω0² (u − 1)² / 2), the analytic Morlet ψ̂(sω) = exp(−(sω − ω0)² / 2) at s = ω0 / ω_f.
//! - Generalized Morse (Olhede & Walden 2002; Lilly & Olhede): ψ̂(ω) ∝ ω^β exp(−ω^γ), peak at (β/γ)^(1/γ), so
//!   Ψ(u) = u^β exp((β/γ)(1 − u^γ)). γ = 3 and P² = βγ = 60 is MATLAB's `cwt` default; γ = 1 is the Paul
//!   wavelet of order β, γ = 2 and β = 2 the analytic Mexican hat (the second derivative of a Gaussian).
//! - Bump (MATLAB's): ψ̂(sω) = exp(1 − 1 / (1 − ((sω − μ)/σ)²)) inside μ ± σ, 0 outside; Ψ(u) at v = μ(u − 1)/σ.
//!
//! In time, the wavelet reaches ±R / ω_f samples, R holding all of |ψ| but 6.3e-5 of it (Morlet: R = 4ω0, ±4σ of
//! its Gaussian; the others: measured on ψ, the inverse transform of Ψ): the frame must hold it inside N/2, which
//! sets the lowest frequency a frame of N samples can analyse, [`Wavelet::min_omega`].
//!
//! Synchrosqueezing (Daubechies, Lu & Wu 2011): ω̂ = Im(∂_t W / W), with ∂_t W = (2/N) Σ (iω_k) X Ψ; each W is moved
//! to the row of ω̂ (complex sum), then divided by the sum of the wavelets there, so a sinusoid still reads A.

use crate::complex::C64;
use crate::fft::Fft;

/// The shape of an analytic wavelet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The Morlet wavelet.
    Morlet {
        /// Centre frequency of the mother wavelet (rad); 6 is the classic choice. Larger: finer in frequency,
        /// coarser in time (about ω0 / 2π cycles under the wavelet's σ).
        omega0: f64,
    },
    /// A generalized Morse wavelet.
    Morse {
        /// Symmetry; 3 is the most symmetric (and MATLAB's default).
        gamma: f64,
        /// Decay; larger is longer in time, finer in frequency (P² = βγ, the time-bandwidth product).
        beta: f64,
    },
    /// The Bump wavelet: compact in frequency.
    Bump {
        /// Its centre (MATLAB's default 5).
        mu: f64,
        /// Its half-width (MATLAB's default 0.6).
        sigma: f64,
    },
}

/// An analytic wavelet, with where it matters in frequency and how long it lasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wavelet {
    /// Its shape.
    pub kind: Kind,
    /// Ψ above 1e-4 for u within lo … hi.
    lo: f64,
    hi: f64,
    /// The reach R: at ω_f, the wavelet holds within ±R / ω_f samples (all but 6.3e-5 of |ψ|).
    reach: f64,
}

/// Ψ below this is left out (the band of the bins summed).
const FLOOR: f64 = 1e-4;

impl Kind {
    /// Ψ(u), u = ω / ω_f: 1 at its peak u = 1.
    fn psi(&self, u: f64) -> f64 {
        match *self {
            Kind::Morlet { omega0 } => (-0.5 * (omega0 * (u - 1.0)).powi(2)).exp(),
            Kind::Morse { gamma, beta } => {
                if u <= 0.0 {
                    0.0
                } else {
                    (beta * u.ln() + beta / gamma * (1.0 - u.powf(gamma))).exp()
                }
            }
            Kind::Bump { mu, sigma } => {
                let v = mu * (u - 1.0) / sigma;
                if v.abs() >= 1.0 {
                    0.0
                } else {
                    (1.0 - 1.0 / (1.0 - v * v)).exp()
                }
            }
        }
    }
}

impl Wavelet {
    /// The analytic Morlet wavelet, ω0 clamped to 2 … 40.
    pub fn morlet(omega0: f64) -> Self {
        let omega0 = omega0.clamp(2.0, 40.0);
        let half = 4.29 / omega0; // exp(−4.29² / 2) ≈ 1e-4
        Wavelet {
            kind: Kind::Morlet { omega0 },
            lo: 1.0 - half,
            hi: 1.0 + half,
            reach: 4.0 * omega0,
        }
    }

    /// A generalized Morse wavelet: γ clamped to 1 … 6, β to 1 … 200.
    pub fn morse(gamma: f64, beta: f64) -> Self {
        Self::measured(Kind::Morse {
            gamma: gamma.clamp(1.0, 6.0),
            beta: beta.clamp(1.0, 200.0),
        })
    }

    /// The Paul wavelet of order m (1 … 40): the Morse wavelet with γ = 1, β = m.
    pub fn paul(m: f64) -> Self {
        Self::morse(1.0, m.clamp(1.0, 40.0))
    }

    /// The analytic Mexican hat: the Morse wavelet with γ = 2, β = 2.
    pub fn mexican_hat() -> Self {
        Self::morse(2.0, 2.0)
    }

    /// A Bump wavelet: μ clamped to 3 … 6, σ to 0.1 … 1.2.
    pub fn bump(mu: f64, sigma: f64) -> Self {
        Self::measured(Kind::Bump {
            mu: mu.clamp(3.0, 6.0),
            sigma: sigma.clamp(0.1, 1.2),
        })
    }

    /// Its band and reach, measured: the band where Ψ ≥ 1e-4 (bisection on each side of the peak, Ψ being
    /// unimodal); the reach on ψ(τ) = (1/2π) ∫ Ψ(u) e^{iuτ} du (ω_f = 1), sampled by an inverse FFT of Ψ over
    /// its band: the half-width that holds all of |ψ| but 6.3e-5 (as ±4σ does a Gaussian's; |ψ| is even, Ψ real).
    fn measured(kind: Kind) -> Self {
        let edge = |mut a: f64, mut b: f64| {
            // Ψ(a) < FLOOR ≤ Ψ(b) or the reverse: 60 halvings
            let below = kind.psi(a) < FLOOR;
            for _ in 0..60 {
                let m = 0.5 * (a + b);
                if (kind.psi(m) < FLOOR) == below {
                    a = m;
                } else {
                    b = m;
                }
            }
            0.5 * (a + b)
        };
        let lo = if kind.psi(1e-9) >= FLOOR {
            1e-9
        } else {
            edge(1e-9, 1.0)
        };
        let mut top = 2.0;
        while kind.psi(top) >= FLOOR && top < 1e6 {
            top *= 2.0;
        }
        let hi = edge(top, 1.0);
        Wavelet {
            kind,
            lo,
            hi,
            reach: Self::reach_of(kind, hi),
        }
    }

    fn reach_of(kind: Kind, hi: f64) -> f64 {
        // Ψ on u = k·du, k < n, its band in the first eighth: ψ at τ = 2πj / (n·du), up to ±π / du
        let n = 1 << 14;
        let du = 8.0 * hi / n as f64;
        let mut x: Vec<C64> = (0..n)
            .map(|k| C64::new(kind.psi(k as f64 * du), 0.0))
            .collect();
        Fft::cached(n).inverse(&mut x);
        let a: Vec<f64> = x.iter().map(|v| v.abs()).collect(); // |ψ(τ_j)|, j and n − j the same
        let total: f64 = a[0] + 2.0 * a[1..n / 2].iter().sum::<f64>();
        let mut held = a[0];
        let mut j = 1;
        while j < n / 2 && held < total * (1.0 - 6.3e-5) {
            held += 2.0 * a[j];
            j += 1;
        }
        j as f64 * 2.0 * core::f64::consts::PI / (n as f64 * du)
    }

    /// The wavelet of a packed parameter: `p` = kind × 1000 + its setting (0: the default), kind 0 Morlet (ω0,
    /// 6), 1 Morse with γ = 3 (time-bandwidth P² = 3β, 60), 2 Bump with μ = 5 (σ, 0.6), 3 Paul (order, 4),
    /// 4 Mexican hat. A bare ω0 (p < 1000) is Morlet's.
    pub fn unpack(p: f64) -> Self {
        let kind = (p.max(0.0) / 1000.0).floor();
        let v = p - kind * 1000.0;
        let or = |d: f64| if v > 0.0 { v } else { d };
        match kind as u32 {
            1 => Self::morse(3.0, or(60.0) / 3.0),
            2 => Self::bump(5.0, or(0.6)),
            3 => Self::paul(or(4.0)),
            4 => Self::mexican_hat(),
            _ => Self::morlet(or(6.0)),
        }
    }

    /// The wavelet at scale ω_f, in frequency: Ψ(ω / ω_f).
    pub fn psi(&self, omega: f64, wf: f64) -> f64 {
        self.kind.psi(omega / wf)
    }

    /// The frequencies where Ψ matters for row ω_f: (low, high).
    pub fn band(&self, wf: f64) -> (f64, f64) {
        ((wf * self.lo).max(0.0), wf * self.hi)
    }

    /// The reach R: at ω_f the wavelet holds within ±R / ω_f samples (4ω0 for Morlet).
    pub fn reach(&self) -> f64 {
        self.reach
    }

    /// The lowest ω_f whose wavelet (±R / ω_f) fits in a frame of `len` samples.
    pub fn min_omega(&self, len: usize) -> f64 {
        2.0 * self.reach / len as f64
    }
}

/// A wavelet ready for the transform: its Ψ tabulated over its band (`TABLE` points from lo to hi), read by linear
/// interpolation, so that each bin costs a multiply-add whatever the wavelet (to ~1e-8 of Ψ's peak; Morlet keeps its
/// exact recurrence and needs no table). Made once per tile.
pub struct Shape {
    wavelet: Wavelet,
    table: Vec<f64>,
    /// Table points per unit of u.
    per_u: f64,
}

const TABLE: usize = 1 << 14;

impl Shape {
    /// The wavelet, tabulated (unless it is Morlet's).
    pub fn new(wavelet: Wavelet) -> Self {
        if let Kind::Morlet { .. } = wavelet.kind {
            return Shape {
                wavelet,
                table: Vec::new(),
                per_u: 0.0,
            };
        }
        let per_u = (TABLE - 1) as f64 / (wavelet.hi - wavelet.lo);
        let table = (0..TABLE)
            .map(|i| wavelet.kind.psi(wavelet.lo + i as f64 / per_u))
            .collect();
        Shape {
            wavelet,
            table,
            per_u,
        }
    }

    /// The wavelet.
    pub fn wavelet(&self) -> &Wavelet {
        &self.wavelet
    }

    /// Ψ(ω / ω_f), from the table (0 outside the band).
    pub fn psi(&self, omega: f64, wf: f64) -> f64 {
        if self.table.is_empty() {
            return self.wavelet.psi(omega, wf);
        }
        let x = (omega / wf - self.wavelet.lo) * self.per_u;
        if !(0.0..(TABLE - 1) as f64).contains(&x) {
            return 0.0;
        }
        let i = x as usize;
        let f = x - i as f64;
        self.table[i] + f * (self.table[i + 1] - self.table[i])
    }
}

/// W and ∂_t W at the frame centre for row ω_f, from the frame spectrum `x` (bins 0 … n/2 of an n-point FFT of a
/// real frame, centred phase).
pub fn coefficient(x: &[C64], n: usize, shape: &Shape, wf: f64) -> (C64, C64) {
    let m = shape.wavelet();
    let step = 2.0 * core::f64::consts::PI / n as f64;
    let (lo, hi) = m.band(wf);
    let k0 = ((lo / step).floor() as usize).max(1);
    let k1 = ((hi / step).ceil() as usize).min(n / 2);
    let (mut w, mut dw) = (C64::ZERO, C64::ZERO);
    if k0 > k1 {
        return (w, dw);
    }
    let mut add = |k: usize, g: f64| {
        let om = k as f64 * step;
        let v = x[k].scale(g);
        w += v;
        dw += C64::new(-v.im * om, v.re * om); // i ω v
    };
    if let Kind::Morlet { omega0 } = m.kind {
        // Ψ is a Gaussian in k: exp(−α (k − kc)²) with kc = ω_f / step and α = ω0² step² / (2 ω_f²). Computed by
        // recurrence (g(k+1) = g(k)·r(k), r(k+1) = r(k)·q): two multiplications per bin instead of an exp.
        let kc = wf / step;
        let alpha = 0.5 * (omega0 * step / wf).powi(2);
        let d0 = k0 as f64 - kc;
        let mut g = (-alpha * d0 * d0).exp();
        let mut r = (-alpha * (2.0 * d0 + 1.0)).exp();
        let q = (-2.0 * alpha).exp();
        for k in k0..=k1 {
            add(k, g);
            g *= r;
            r *= q;
        }
    } else {
        for k in k0..=k1 {
            add(k, shape.psi(k as f64 * step, wf));
        }
    }
    let s = 2.0 / n as f64;
    (w.scale(s), dw.scale(s))
}

/// Number of frequency bins `coefficient` visits for row ω_f (for the cost model).
pub fn bins_for(n: usize, m: &Wavelet, wf: f64) -> f64 {
    let (lo, hi) = m.band(wf);
    ((hi - lo) * n as f64 / (2.0 * core::f64::consts::PI)).min(n as f64 / 2.0) + 1.0
}

/// The instantaneous frequency estimate of a coefficient: Im(∂_t W / W).
pub fn omega_hat(w: C64, dw: C64) -> Option<f64> {
    if w.norm_sqr() < 1e-300 {
        return None;
    }
    Some((dw / w).im)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals;
    use crate::stft::{Need, Stft};
    use crate::window::Window;
    use core::f64::consts::PI;

    fn spectrum(x: &[f64], t: isize, n: usize) -> Vec<C64> {
        let mut s = Stft::new(Window::Rect, n, n);
        s.frame_at(x, t, Need::Plain).h
    }

    #[test]
    fn sinusoid_reads_its_amplitude_and_frequency() {
        let f = 0.0731;
        let w0 = 2.0 * PI * f;
        let x = signals::fmconst(20000, f, 0.6);
        let m = Wavelet::morlet(6.0);
        let n = 4096;
        assert!(w0 > m.min_omega(n));
        let xs = spectrum(&x, 10000, n);
        let (w, dw) = coefficient(&xs, n, &Shape::new(m), w0);
        assert!((w.abs() - 0.6).abs() < 1e-3, "|W| = {}", w.abs());
        assert!((omega_hat(w, dw).unwrap() - w0).abs() < 1e-6);
        // off its frequency the estimate still points at it (what synchrosqueezing relies on)
        let (w2, dw2) = coefficient(&xs, n, &Shape::new(m), w0 * 1.08);
        assert!((omega_hat(w2, dw2).unwrap() - w0).abs() < 1e-5);
        // and the scalogram peaks at its frequency
        let row = |wf: f64| coefficient(&xs, n, &Shape::new(m), wf).0.abs();
        assert!(row(w0) > row(w0 * 0.97) && row(w0) > row(w0 * 1.03));
    }

    #[test]
    #[allow(clippy::needless_range_loop)] // the direct formula, written as in the paper
    fn recurrence_matches_the_direct_wavelet() {
        let n = 8192;
        let x = spectrum(&signals::noise(20000, 3), 10000, n);
        let m = Wavelet::morlet(9.0);
        for wf in [0.02, 0.3, 1.7, 3.0] {
            let (w, dw) = coefficient(&x, n, &Shape::new(m), wf);
            let step = 2.0 * PI / n as f64;
            let (lo, hi) = m.band(wf);
            let (mut w2, mut dw2) = (C64::ZERO, C64::ZERO);
            for k in
                ((lo / step).floor() as usize).max(1)..=((hi / step).ceil() as usize).min(n / 2)
            {
                let om = k as f64 * step;
                let v = x[k].scale(m.psi(om, wf) * 2.0 / n as f64);
                w2 += v;
                dw2 += C64::new(-v.im * om, v.re * om);
            }
            assert!(
                (w - w2).abs() <= 1e-10 * w2.abs().max(1e-12)
                    && (dw - dw2).abs() <= 1e-10 * dw2.abs().max(1e-12),
                "ω_f {wf}"
            );
        }
    }

    // the wavelets besides Morlet, as the UI offers them
    fn others() -> [Wavelet; 4] {
        [
            Wavelet::unpack(1000.0),
            Wavelet::unpack(2000.0),
            Wavelet::unpack(3000.0),
            Wavelet::unpack(4000.0),
        ]
    }

    #[test]
    fn every_wavelet_reads_a_sinusoid_at_its_amplitude_and_frequency() {
        let f = 0.0731;
        let w0 = 2.0 * PI * f;
        let x = signals::fmconst(40000, f, 0.6);
        let n = 8192;
        let xs = spectrum(&x, 20000, n);
        for m in others() {
            assert!(w0 > m.min_omega(n), "{:?}", m.kind);
            let (w, dw) = coefficient(&xs, n, &Shape::new(m), w0);
            assert!(
                (w.abs() - 0.6).abs() < 2e-3,
                "{:?}: |W| = {}",
                m.kind,
                w.abs()
            );
            assert!(
                (omega_hat(w, dw).unwrap() - w0).abs() < 1e-5,
                "{:?}",
                m.kind
            );
            // off its frequency, the estimate still points at it; the scalogram peaks there
            let (w2, dw2) = coefficient(&xs, n, &Shape::new(m), w0 * 1.05);
            assert!(
                (omega_hat(w2, dw2).unwrap() - w0).abs() < 1e-4,
                "{:?}",
                m.kind
            );
            let row = |wf: f64| coefficient(&xs, n, &Shape::new(m), wf).0.abs();
            assert!(
                row(w0) > row(w0 * 0.97) && row(w0) > row(w0 * 1.03),
                "{:?}",
                m.kind
            );
        }
    }

    #[test]
    fn the_table_is_the_wavelet() {
        for m in others() {
            let t = Shape::new(m);
            let (lo, hi) = m.band(1.0);
            let worst = (0..10_000)
                .map(|i| lo + (hi - lo) * i as f64 / 10_000.0)
                .fold(0.0f64, |w, u| w.max((t.psi(u, 1.0) - m.psi(u, 1.0)).abs()));
            assert!(worst < 1e-6, "{:?}: {worst}", m.kind);
        }
    }

    #[test]
    fn packed_wavelets_and_their_shapes() {
        assert_eq!(Wavelet::unpack(0.0), Wavelet::morlet(6.0));
        assert_eq!(Wavelet::unpack(9.0), Wavelet::morlet(9.0));
        assert_eq!(
            Wavelet::unpack(1000.0).kind,
            Kind::Morse {
                gamma: 3.0,
                beta: 20.0
            }
        );
        assert_eq!(
            Wavelet::unpack(1090.0).kind,
            Kind::Morse {
                gamma: 3.0,
                beta: 30.0
            }
        );
        assert_eq!(
            Wavelet::unpack(2000.0).kind,
            Kind::Bump {
                mu: 5.0,
                sigma: 0.6
            }
        );
        assert_eq!(
            Wavelet::unpack(3002.0).kind,
            Kind::Morse {
                gamma: 1.0,
                beta: 2.0
            }
        );
        assert_eq!(
            Wavelet::unpack(4000.0).kind,
            Kind::Morse {
                gamma: 2.0,
                beta: 2.0
            }
        );
        for m in others() {
            // the peak at u = 1, worth 1
            assert!((m.kind.psi(1.0) - 1.0).abs() < 1e-12);
            assert!(m.kind.psi(0.995) < 1.0 && m.kind.psi(1.005) < 1.0);
            // the band's edges at the floor
            let (lo, hi) = m.band(1.0);
            assert!(lo < 1.0 && hi > 1.0);
            assert!((m.kind.psi(hi) - FLOOR).abs() < 1e-9, "{:?}", m.kind);
            if lo > 1e-9 {
                assert!((m.kind.psi(lo) - FLOOR).abs() < 1e-9, "{:?}", m.kind);
            }
        }
        // the Bump's band is inside its support, 1 ± σ/μ
        let (lo, hi) = Wavelet::bump(5.0, 0.6).band(1.0);
        assert!(lo > 1.0 - 0.12 && hi < 1.0 + 0.12);
    }

    #[test]
    fn measured_reach_is_morlets_four_sigma() {
        // measured on ψ, Morlet's reach is ±4σ of its Gaussian, 4ω0 (what it is given exactly; from ω0 ≈ 5 on, where
        // Ψ is nil at 0 Hz: below, the analytic cut there gives ψ a long tail)
        for omega0 in [6.0, 9.0, 12.0] {
            let r = Wavelet::measured(Kind::Morlet { omega0 }).reach();
            assert!((r / (4.0 * omega0) - 1.0).abs() < 0.03, "ω0 {omega0}: {r}");
            // τ sampled every 2π / 8hi
        }
        // longer Morse wavelets reach further; the Bump, compact in frequency, further than its spread suggests
        let r60 = Wavelet::unpack(1060.0).reach();
        assert!(Wavelet::unpack(1120.0).reach() > r60 && r60 > Wavelet::unpack(1030.0).reach());
        assert!(Wavelet::bump(5.0, 0.6).reach() > Wavelet::unpack(1060.0).reach());
    }

    #[test]
    fn longer_wavelets_need_longer_frames() {
        let m = Wavelet::morlet(6.0);
        assert!((m.min_omega(4096) - 48.0 / 4096.0).abs() < 1e-15);
        // at 48 kHz, a 4096-sample frame reaches down to ≈ 90 Hz
        let hz = m.min_omega(4096) * 48000.0 / (2.0 * PI);
        assert!((85.0..95.0).contains(&hz), "{hz}");
    }
}
