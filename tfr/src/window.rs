//! Analysis windows and the derived windows the reassignment needs, all sampled on the same centred
//! grid m = i − L/2 (i = 0 … L−1), so that m = 0 is the frame's time:
//! h(m), T h = m·h(m), D h = h′(m), T² h = m²·h(m), T D h = m·h′(m), D² h = h″(m).
//! Derivatives are analytic (cosine sums and the Gaussian), not finite differences: the reassignment operators
//! are exact for the windows as defined. Periodic forms, so that Hann sums to a constant at 50 % overlap.

use core::f64::consts::PI;

/// The shape of an analysis window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Window {
    /// Raised cosine: the general-purpose default.
    Hann,
    /// Does not vanish at its ends (0.08): fine for spectra, biased for reassignment (≈ 0.4 bin).
    Hamming,
    /// 4-term Blackman-Harris (side lobes ≈ −92 dB).
    BlackmanHarris,
    /// exp(−m²/2σ²) with σ = L / (2·alpha): `alpha` standard deviations from the centre to each edge.
    Gaussian {
        /// Standard deviations from the centre to each edge (≥ 5 for exact reassignment).
        alpha: f64,
    },
    /// Flat; its derivative is only its two edges (no use for reassignment).
    Rect,
}

impl Window {
    /// Whether the reassignment operators are exact with this window (it vanishes smoothly at its ends).
    /// Hamming (0.08 at its ends) and Rect do not; a Gaussian needs α ≥ 5 (≤ 4e-6 at its ends).
    pub fn suits_reassignment(&self) -> bool {
        match self {
            Window::Hamming | Window::Rect => false,
            Window::Gaussian { alpha } => *alpha >= 5.0,
            _ => true,
        }
    }

    /// A short lowercase name ("hann", "gaussian", …).
    pub fn name(&self) -> &'static str {
        match self {
            Window::Hann => "hann",
            Window::Hamming => "hamming",
            Window::BlackmanHarris => "blackman-harris",
            Window::Gaussian { .. } => "gaussian",
            Window::Rect => "rect",
        }
    }

    /// Cosine-sum coefficients in the centred form h(m) = Σ a_k cos(2πkm/L).
    fn cosines(&self) -> Option<&'static [f64]> {
        match self {
            Window::Hann => Some(&[0.5, 0.5]),
            Window::Hamming => Some(&[0.54, 0.46]),
            Window::BlackmanHarris => Some(&[0.35875, 0.48829, 0.14128, 0.01168]),
            Window::Rect => Some(&[1.0]),
            Window::Gaussian { .. } => None,
        }
    }

    /// (h, h′, h″) at the centred position m for a window of length `len`.
    pub fn eval(&self, m: f64, len: usize) -> (f64, f64, f64) {
        let l = len as f64;
        if let Some(a) = self.cosines() {
            let (mut h, mut d1, mut d2) = (0.0, 0.0, 0.0);
            for (k, &ak) in a.iter().enumerate() {
                let w = 2.0 * PI * k as f64 / l;
                h += ak * (w * m).cos();
                d1 -= ak * w * (w * m).sin();
                d2 -= ak * w * w * (w * m).cos();
            }
            (h, d1, d2)
        } else if let Window::Gaussian { alpha } = *self {
            let s2 = (l / (2.0 * alpha)).powi(2);
            let h = (-m * m / (2.0 * s2)).exp();
            (h, -m / s2 * h, (m * m / (s2 * s2) - 1.0 / s2) * h)
        } else {
            unreachable!()
        }
    }
}

/// A window of length `len` and its derived windows, on the centred grid m = i − len/2.
#[derive(Clone, Debug)]
pub struct WindowSet {
    /// The shape.
    pub kind: Window,
    /// Number of samples.
    pub len: usize,
    /// Index of m = 0 in the arrays (len / 2).
    pub centre: usize,
    /// h(m)
    pub h: Vec<f64>,
    /// m · h(m)
    pub th: Vec<f64>,
    /// h′(m)
    pub dh: Vec<f64>,
    /// m² · h(m)
    pub t2h: Vec<f64>,
    /// m · h′(m)
    pub tdh: Vec<f64>,
    /// h″(m)
    pub d2h: Vec<f64>,
}

impl WindowSet {
    /// The window `kind` on `len` samples, with its derived windows.
    ///
    /// # Panics
    /// If `len` < 2.
    pub fn new(kind: Window, len: usize) -> Self {
        assert!(len >= 2, "window too short");
        let centre = len / 2;
        let mut s = WindowSet {
            kind,
            len,
            centre,
            h: Vec::with_capacity(len),
            th: Vec::with_capacity(len),
            dh: Vec::with_capacity(len),
            t2h: Vec::with_capacity(len),
            tdh: Vec::with_capacity(len),
            d2h: Vec::with_capacity(len),
        };
        for i in 0..len {
            let m = i as f64 - centre as f64;
            let (h, d1, d2) = kind.eval(m, len);
            s.h.push(h);
            s.th.push(m * h);
            s.dh.push(d1);
            s.t2h.push(m * m * h);
            s.tdh.push(m * d1);
            s.d2h.push(d2);
        }
        s
    }

    /// Σ h: a sinusoid of amplitude A reads |F| = A·Σh/2 at its bin.
    pub fn sum(&self) -> f64 {
        self.h.iter().sum()
    }

    /// Σ h²
    pub fn energy(&self) -> f64 {
        self.h.iter().map(|v| v * v).sum()
    }

    /// Equivalent noise bandwidth in bins of an `nfft`-point FFT: nfft · Σh² / (Σh)².
    pub fn enbw(&self, nfft: usize) -> f64 {
        nfft as f64 * self.energy() / self.sum().powi(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivatives_match_finite_differences() {
        for kind in [
            Window::Hann,
            Window::Hamming,
            Window::BlackmanHarris,
            Window::Gaussian { alpha: 3.0 },
        ] {
            let len = 256;
            let e = 1e-4;
            for m in [-100.0, -37.5, 0.0, 12.25, 90.0] {
                let (h0, d1, d2) = kind.eval(m, len);
                let (hp, _, _) = kind.eval(m + e, len);
                let (hm, _, _) = kind.eval(m - e, len);
                assert!(
                    ((hp - hm) / (2.0 * e) - d1).abs() < 1e-7,
                    "{kind:?} h′ at {m}"
                );
                assert!(
                    ((hp - 2.0 * h0 + hm) / (e * e) - d2).abs() < 1e-4,
                    "{kind:?} h″ at {m}"
                );
            }
        }
    }

    #[test]
    fn shapes() {
        let w = WindowSet::new(Window::Hann, 64);
        assert_eq!(w.h[w.centre], 1.0); // the peak is at m = 0
        assert!(w.h[0].abs() < 1e-15); // periodic Hann: zero at the first sample
        assert!((w.enbw(64) - 1.5).abs() < 1e-12); // Hann's ENBW is 1.5 bins
                                                   // overlap-add at hop L/2 is constant
        for i in 0..32 {
            assert!((w.h[i] + w.h[i + 32] - 1.0).abs() < 1e-12);
        }
        assert!(w.th[w.centre] == 0.0 && w.dh[w.centre].abs() < 1e-15);
    }
}
