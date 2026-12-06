//! High-resolution frequency estimation by subspace methods: the signal is a sum of (possibly damped) sinusoids
//! in white noise, and the eigenvectors of its covariance matrix split into a signal subspace and a noise one.
//!
//! - [`model`]: the m × m covariance of a real segment (forward-backward averaged or not: made persymmetric, it
//!   helps with few snapshots and correlated sinusoids, but it puts every root on the unit circle, so ESPRIT
//!   then reads no damping), its eigen-decomposition ([`crate::linalg::sym_eig`]) and the
//!   signal subspace's dimension r: given, or estimated from the eigenvalues by MDL or AIC (Wax & Kailath 1985).
//!   A real sinusoid is two complex exponentials, so r = 2 × the number of sinusoids.
//! - [`Model::pseudospectrum`]: MUSIC (Schmidt 1986), ‖a(ω)‖² / ‖Eₙᵀa(ω)‖², computed for a whole grid at once as
//!   the sum of the noise eigenvectors' squared FFTs.
//! - [`Model::root_music`]: root-MUSIC (Barabell 1983), the roots of a(1/z)ᵀ Eₙ Eₙᵀ a(z) nearest the unit circle.
//! - [`Model::esprit`]: total-least-squares ESPRIT (Roy & Kailath 1989), from the shift invariance of the signal
//!   subspace; it gives the damping too.
//! - [`amplitudes`]: the amplitude and phase of each line, by least squares on the segment.
//!
//! Frequencies are in rad / sample (ω = 2πf / rate), dampings in nepers / sample (a line decays as e^{−αn}). See
//! Stoica & Moses, *Spectral Analysis of Signals* (2005), ch. 4.

use crate::complex::C64;
use crate::fft::RealFft;
use crate::linalg::{eigvals, lstsq, matmul, roots, sym_eig, Lu, SymEig};

/// How the dimension of the signal subspace is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// This number of real sinusoids (r = 2 × it).
    Sinusoids(usize),
    /// Minimum description length (Rissanen; Wax & Kailath): consistent, the usual choice.
    Mdl,
    /// Akaike's information criterion: tends to overestimate, keeps weak lines.
    Aic,
}

/// A segment's covariance, its eigen-decomposition and the signal subspace's dimension.
#[derive(Clone, Debug)]
pub struct Model {
    /// Size of the covariance matrix (the length of the snapshot vectors).
    pub m: usize,
    /// Number of snapshots averaged (n − m + 1).
    pub snapshots: usize,
    /// Eigenvalues (decreasing) and eigenvectors of the covariance.
    pub eig: SymEig,
    /// Dimension of the signal subspace (complex exponentials; even for real sinusoids).
    pub r: usize,
}

/// The covariance of x for snapshots of m samples (row-major m × m): R = (1/K) Σₖ xₖxₖᵀ with xₖ = x\[k..k+m\],
/// K = n − m + 1; forward-backward averaged, (R + J R J) / 2 (J reverses the order), when `fb`.
pub fn covariance(x: &[f64], m: usize, fb: bool) -> Vec<f64> {
    let n = x.len();
    assert!(m >= 2 && n >= m, "covariance: need 2 ≤ m ≤ n");
    let k = n - m + 1;
    let mut r = vec![0.0; m * m];
    // the first row directly, then each next diagonal step by sliding the window by one sample
    for j in 0..m {
        r[j] = (0..k).map(|t| x[t] * x[t + j]).sum();
    }
    for i in 1..m {
        for j in i..m {
            r[i * m + j] =
                r[(i - 1) * m + j - 1] - x[i - 1] * x[j - 1] + x[k + i - 1] * x[k + j - 1];
        }
    }
    for i in 0..m {
        for j in 0..i {
            r[i * m + j] = r[j * m + i];
        }
    }
    if !fb {
        let inv = 1.0 / k as f64;
        r.iter_mut().for_each(|v| *v *= inv);
        return r;
    }
    let mut out = vec![0.0; m * m];
    let inv = 0.5 / k as f64;
    for i in 0..m {
        for j in 0..m {
            out[i * m + j] = (r[i * m + j] + r[(m - 1 - i) * m + (m - 1 - j)]) * inv;
        }
    }
    out
}

/// The information criterion of each candidate dimension k = 0..m−1 of the signal subspace (the smallest wins),
/// from the covariance's eigenvalues (decreasing) and the number of snapshots K. For real data: the
/// log-likelihood term (K/2)(m − k) ln(a/g) (a, g: arithmetic and geometric means of the m − k smallest
/// eigenvalues), with ν(k) = k(2m − k + 1)/2 free parameters; MDL adds ν ln K / 2, AIC 2ν to twice it.
pub fn criterion(values: &[f64], snapshots: usize, which: Order) -> Vec<f64> {
    let m = values.len();
    let k_f = snapshots as f64;
    let floor = values.first().copied().unwrap_or(0.0).abs() * 1e-15 + f64::MIN_POSITIVE;
    (0..m)
        .map(|k| {
            let tail: Vec<f64> = values[k..].iter().map(|&v| v.max(floor)).collect();
            let q = tail.len() as f64;
            let a = tail.iter().sum::<f64>() / q;
            let g = (tail.iter().map(|v| v.ln()).sum::<f64>() / q).exp();
            let ll = 0.5 * k_f * q * (a / g).ln();
            let nu = (k * (2 * m - k + 1)) as f64 / 2.0;
            match which {
                Order::Aic => 2.0 * ll + 2.0 * nu,
                _ => ll + 0.5 * nu * k_f.ln(),
            }
        })
        .collect()
}

/// The covariance model of the segment x with snapshots of m samples (2 ≤ m ≤ x.len()), forward-backward
/// averaged or not ([`covariance`]), and its signal subspace's dimension, given or estimated. r is even (whole
/// real sinusoids), at least 2, and leaves at least one noise vector.
pub fn model(x: &[f64], m: usize, order: Order, fb: bool) -> Model {
    let r_cov = covariance(x, m, fb);
    let eig = sym_eig(&r_cov, m);
    let snapshots = x.len() - m + 1;
    let max = if (m - 1) % 2 == 0 { m - 1 } else { m - 2 };
    let r = match order {
        Order::Sinusoids(p) => 2 * p,
        crit => {
            let c = criterion(&eig.values, snapshots, crit);
            let k = (0..m).min_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap_or(0);
            k + k % 2
        }
    }
    .clamp(2.min(max), max);
    Model {
        m,
        snapshots,
        eig,
        r,
    }
}

impl Model {
    /// The diagonal sums of the noise projector C = EₙEₙᵀ = I − EₛEₛᵀ: d\[l\] = Σᵢ C\[i\]\[i+l\], l = 0..m−1 (C is
    /// symmetric: d\[−l\] = d\[l\]). ‖Eₙᵀa(ω)‖² = d₀ + 2 Σₗ dₗ cos(ωl), and they are root-MUSIC's coefficients.
    pub fn noise_sums(&self) -> Vec<f64> {
        let m = self.m;
        // from whichever subspace is smaller
        let (from, sign) = if self.r <= m - self.r {
            (0..self.r, -1.0)
        } else {
            (self.r..m, 1.0)
        };
        let mut d = vec![0.0; m];
        for k in from {
            let v = self.eig.column(k);
            for l in 0..m {
                d[l] += sign
                    * v[..m - l]
                        .iter()
                        .zip(&v[l..])
                        .map(|(a, b)| a * b)
                        .sum::<f64>();
            }
        }
        if sign < 0.0 {
            d[0] += m as f64;
        }
        d
    }

    /// The MUSIC pseudospectrum on the bins of an `nfft`-point grid (nfft a power of two ≥ 2m, ≥ 4): bin k at
    /// ω = 2πk / nfft, k = 0..=nfft/2. Values ≥ 1 (m / ‖Eₙᵀa‖² with ‖a‖² = m); a line shows as a sharp peak.
    /// One FFT of the noise projector's diagonal sums.
    pub fn pseudospectrum(&self, nfft: usize) -> Vec<f64> {
        assert!(nfft >= 2 * self.m, "pseudospectrum: nfft must be ≥ 2m");
        let d = self.noise_sums();
        let mut seq = vec![0.0; nfft];
        seq[0] = d[0];
        for l in 1..self.m {
            seq[l] = 2.0 * d[l];
        }
        let mut spec = vec![C64::ZERO; nfft / 2 + 1];
        RealFft::cached(nfft).forward(&seq, &mut spec);
        // ‖Eₙᵀa‖² ≥ 0; rounding can take it just under at a peak
        let tiny = d[0].abs() * 1e-14 + 1e-300;
        spec.iter()
            .map(|s| self.m as f64 / s.re.max(tiny))
            .collect()
    }

    /// The MUSIC pseudospectrum at one frequency ω (rad / sample), from [`Model::noise_sums`]: m / (d₀ + 2 Σₗ dₗ
    /// cos(ωl)), the cosine sum by Clenshaw's recurrence (O(m)). For a few frequencies, or a non-uniform grid.
    pub fn pseudo_at(&self, d: &[f64], omega: f64) -> f64 {
        let two_c = 2.0 * omega.cos();
        let (mut b1, mut b2) = (0.0, 0.0);
        for &dl in d[1..].iter().rev() {
            let b0 = 2.0 * dl + two_c * b1 - b2;
            b2 = b1;
            b1 = b0;
        }
        // Σ_{l≥1} 2dₗ cos(lω) = b₁ cos ω − b₂
        let den = d[0] + b1 * omega.cos() - b2;
        self.m as f64 / den.max(d[0].abs() * 1e-14 + 1e-300)
    }

    /// root-MUSIC: the frequencies (rad / sample, in (0, π), increasing) of the r roots of the MUSIC polynomial
    /// inside and nearest the unit circle; with the root's radius ρ (1 for an ideal line).
    pub fn root_music(&self) -> Vec<(f64, f64)> {
        let m = self.m;
        let d = self.noise_sums();
        // z^{m−1} Σₗ dₗ z^{−l}, l = −(m−1)..m−1: palindromic, so the order of the coefficients doesn't matter
        let c: Vec<f64> = (0..2 * m - 1)
            .map(|j| d[(j as isize - (m as isize - 1)).unsigned_abs()])
            .collect();
        let mut inside: Vec<C64> = roots(&c)
            .into_iter()
            .filter(|z| z.abs() < 1.0 && z.re.is_finite())
            .collect();
        inside.sort_by(|a, b| (1.0 - a.abs()).total_cmp(&(1.0 - b.abs())));
        inside.truncate(self.r);
        positive(inside.into_iter().map(|z| (z.arg(), z.abs())))
    }

    /// Total-least-squares ESPRIT: the frequencies (rad / sample, in (0, π), increasing) and dampings (nepers /
    /// sample; 0 for a steady line) of the signal subspace's r exponentials.
    pub fn esprit(&self) -> Vec<(f64, f64)> {
        let (m, r) = (self.m, self.r);
        if r == 0 || r >= m {
            return vec![];
        }
        // [Us₁ Us₂]: the signal eigenvectors without their last row, and without their first
        let w = 2 * r;
        let mut u = vec![0.0; (m - 1) * w];
        for i in 0..m - 1 {
            for k in 0..r {
                u[i * w + k] = self.eig.at(i, k);
                u[i * w + r + k] = self.eig.at(i + 1, k);
            }
        }
        // its right singular vectors are the eigenvectors of [Us₁ Us₂]ᵀ[Us₁ Us₂]
        let mut g = vec![0.0; w * w];
        for a in 0..w {
            for b in 0..=a {
                let s: f64 = (0..m - 1).map(|i| u[i * w + a] * u[i * w + b]).sum();
                g[a * w + b] = s;
                g[b * w + a] = s;
            }
        }
        let v = sym_eig(&g, w);
        // V = [[V₁₁ V₁₂] [V₂₁ V₂₂]] (r × r blocks); Ψ = −V₁₂ V₂₂⁻¹
        let block = |r0: usize, c0: usize| -> Vec<f64> {
            (0..r)
                .flat_map(|i| (0..r).map(move |j| (i, j)))
                .map(|(i, j)| v.at(r0 + i, c0 + j))
                .collect()
        };
        let (v12, v22) = (block(0, r), block(r, r));
        let Some(lu) = Lu::new(&v22, r) else {
            return vec![];
        };
        let inv = lu.inverse();
        let psi: Vec<f64> = matmul(&v12, &inv, r, r, r)
            .into_iter()
            .map(|x| -x)
            .collect();
        positive(
            eigvals(&psi, r)
                .into_iter()
                .filter(|z| z.re.is_finite())
                .map(|z| (z.arg(), -z.abs().ln())),
        )
    }
}

// the lines of positive frequency (each real sinusoid's conjugate pair counted once), by frequency
fn positive(lines: impl Iterator<Item = (f64, f64)>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = lines
        .filter(|&(w, _)| w > 1e-9 && w < core::f64::consts::PI - 1e-9)
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// A line of the model: its frequency, damping, amplitude and phase, x(n) ≈ A e^{−αn} cos(ωn + φ) from the
/// segment's first sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Frequency, rad / sample.
    pub omega: f64,
    /// Damping α, nepers / sample.
    pub damping: f64,
    /// Amplitude A at the segment's first sample.
    pub amplitude: f64,
    /// Phase φ, rad.
    pub phase: f64,
}

/// The amplitudes and phases of the lines (ω, α) in x, by least squares on e^{−αn}cos(ωn) and e^{−αn}sin(ωn).
/// Lines too close to be told apart on this segment get no amplitude (0). A growing line (α < 0) is fitted on
/// its envelope taken at the segment's end, e^{−α(n − N + 1)}, so that it stays within 1 (a model of too high an
/// order finds such lines, and e^{−αn} would overflow and hide every other column); its amplitude is brought
/// back to the first sample afterwards.
pub fn amplitudes(x: &[f64], lines: &[(f64, f64)]) -> Vec<Line> {
    let (n, p) = (x.len(), lines.len());
    let none = || {
        lines
            .iter()
            .map(|&(omega, damping)| Line {
                omega,
                damping,
                amplitude: 0.0,
                phase: 0.0,
            })
            .collect()
    };
    if p == 0 || n < 2 * p {
        return none();
    }
    let cols = 2 * p;
    // the envelope's exponent at the end of the segment, when it grows: taken out of the column
    let shift: Vec<f64> = lines
        .iter()
        .map(|&(_, al)| (-al * (n - 1) as f64).max(0.0))
        .collect();
    let mut a = vec![0.0; n * cols];
    for t in 0..n {
        for (k, &(w, al)) in lines.iter().enumerate() {
            let e = (-al * t as f64 - shift[k]).exp();
            a[t * cols + 2 * k] = e * (w * t as f64).cos();
            a[t * cols + 2 * k + 1] = e * (w * t as f64).sin();
        }
    }
    match lstsq(&a, n, cols, x) {
        Some(c) => lines
            .iter()
            .enumerate()
            .map(|(k, &(omega, damping))| Line {
                omega,
                damping,
                amplitude: c[2 * k].hypot(c[2 * k + 1]) * (-shift[k]).exp(),
                phase: (-c[2 * k + 1]).atan2(c[2 * k]),
            })
            .collect(),
        None => none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn noise(n: usize, sigma: f64, seed: u64) -> Vec<f64> {
        // Box-Muller on an LCG: reproducible white Gaussian noise
        let mut s = seed;
        let mut u = || {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((s >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        };
        (0..n)
            .map(|_| sigma * (-2.0 * u().ln()).sqrt() * (2.0 * PI * u()).cos())
            .collect()
    }

    fn tones(n: usize, lines: &[(f64, f64, f64, f64)], sigma: f64) -> Vec<f64> {
        let e = noise(n, sigma, 11);
        (0..n)
            .map(|t| {
                let t_f = t as f64;
                lines
                    .iter()
                    .map(|&(w, al, a, ph)| a * (-al * t_f).exp() * (w * t_f + ph).cos())
                    .sum::<f64>()
                    + e[t]
            })
            .collect()
    }

    #[test]
    fn the_covariance_is_the_direct_average() {
        let x = tones(200, &[(0.3, 0.0, 1.0, 0.2)], 0.1);
        let m = 7;
        let r = covariance(&x, m, true);
        let k = x.len() - m + 1;
        for i in 0..m {
            for j in 0..m {
                let f: f64 = (0..k).map(|t| x[t + i] * x[t + j]).sum::<f64>() / k as f64;
                let b: f64 = (0..k)
                    .map(|t| x[t + m - 1 - i] * x[t + m - 1 - j])
                    .sum::<f64>()
                    / k as f64;
                assert!((r[i * m + j] - 0.5 * (f + b)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn two_close_tones_are_resolved() {
        // 0.1 rad apart on 256 samples: closer than the periodogram's resolution (2π/256 ≈ 0.025 · 4 with a window)
        let want = [
            (0.80, 0.0, 1.0, 0.3),
            (0.83, 0.0, 0.7, -1.0),
            (2.0, 0.0, 0.5, 2.0),
        ];
        let x = tones(256, &want, 0.05);
        let md = model(&x, 40, Order::Mdl, true);
        assert_eq!(md.r, 6, "MDL: {:?}", &md.eig.values[..8]);
        for (got, w) in [md.root_music(), md.esprit()]
            .iter()
            .zip(["root-MUSIC", "ESPRIT"])
        {
            assert_eq!(got.len(), 3, "{w}: {got:?}");
            for (g, t) in got.iter().zip(&want) {
                assert!((g.0 - t.0).abs() < 2e-3, "{w}: {} vs {}", g.0, t.0);
            }
        }
        let lines = amplitudes(&x, &md.esprit());
        for (l, t) in lines.iter().zip(&want) {
            assert!((l.amplitude - t.2).abs() < 0.05, "{l:?}");
        }
        // the pseudospectrum peaks at the lines
        let nfft = 8192;
        let ps = md.pseudospectrum(nfft);
        for t in &want {
            let k = (t.0 / (2.0 * PI) * nfft as f64).round() as usize;
            let around = ps[k - 3..=k + 3].iter().cloned().fold(0.0, f64::max);
            let far = ps[k + 60];
            assert!(around > 100.0 * far, "peak at {}: {around} vs {far}", t.0);
        }
    }

    #[test]
    fn esprit_measures_the_damping() {
        let x = tones(400, &[(1.1, 0.004, 1.0, 0.0), (0.4, 0.0, 0.8, 1.0)], 1e-4);
        let md = model(&x, 30, Order::Sinusoids(2), false);
        let l = md.esprit();
        assert!((l[0].0 - 0.4).abs() < 1e-5 && l[0].1.abs() < 1e-5, "{l:?}");
        assert!(
            (l[1].0 - 1.1).abs() < 1e-5 && (l[1].1 - 0.004).abs() < 1e-5,
            "{l:?}"
        );
        let a = amplitudes(&x, &l);
        assert!(
            (a[1].amplitude - 1.0).abs() < 1e-3 && (a[0].phase - 1.0).abs() < 1e-3,
            "{a:?}"
        );
    }

    #[test]
    fn a_growing_line_does_not_hide_the_others() {
        // what too high an order gives on a sound with no noise: the true lines, and lines of any damping. The
        // growing one's envelope reaches e^{720} over the segment; the true amplitudes still come out to 1e-9,
        // and a growing line the sound does not hold gets none (below 1e-12)
        let n = 16384;
        let x = tones(
            n,
            &[(0.1425, 0.0, 0.25, 0.3), (0.1453, 0.0, 0.25, 1.0)],
            0.0,
        );
        let lines = [
            (0.1425, 0.0),
            (0.1453, 0.0),
            (1.2, 6.3e-4),
            (1.9, -2.8e-3),
            (2.25, -4.4e-2),
        ];
        let a = amplitudes(&x, &lines);
        assert!(a.iter().all(|l| l.amplitude.is_finite()), "{a:?}");
        assert!((a[0].amplitude - 0.25).abs() < 1e-9, "{a:?}");
        assert!((a[1].amplitude - 0.25).abs() < 1e-9, "{a:?}");
        assert!((a[0].phase - 0.3).abs() < 1e-9 && (a[1].phase - 1.0).abs() < 1e-9);
        assert!(a[3].amplitude < 1e-12 && a[4].amplitude < 1e-12, "{a:?}");
    }

    #[test]
    fn white_noise_has_no_line_for_mdl_and_the_order_is_bounded() {
        let x = noise(2000, 1.0, 5);
        let md = model(&x, 16, Order::Mdl, true);
        assert_eq!(md.r, 2); // the least it can be
        let md = model(&x, 9, Order::Sinusoids(10), true);
        assert_eq!(md.r, 8);
        let md = model(&x, 10, Order::Sinusoids(10), false);
        assert_eq!(md.r, 8);
        assert!(md
            .pseudospectrum(64)
            .iter()
            .all(|v| v.is_finite() && *v >= 1.0 - 1e-9));
        // the diagonal sums from either subspace agree
        let d = md.noise_sums();
        let ps = md.pseudospectrum(64);
        for (k, p) in ps.iter().enumerate() {
            let q = md.pseudo_at(&d, 2.0 * PI * k as f64 / 64.0);
            assert!((p - q).abs() < 1e-9 * p, "bin {k}: {p} vs {q}");
        }
        let small = Model { r: 2, ..md.clone() };
        let large = Model { r: 7, ..md.clone() };
        for a in [small, large] {
            let mut d = vec![0.0; a.m];
            for k in a.r..a.m {
                let v = a.eig.column(k);
                for l in 0..a.m {
                    d[l] += (0..a.m - l).map(|i| v[i] * v[i + l]).sum::<f64>();
                }
            }
            assert!(a
                .noise_sums()
                .iter()
                .zip(&d)
                .all(|(x, y)| (x - y).abs() < 1e-12));
        }
    }
}
