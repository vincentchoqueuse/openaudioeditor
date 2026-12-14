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
//! - [`banded`]: the lines of a long segment sampled far above their spacing (a sound), band by band: each band
//!   brought down and decimated before its model is made (Laroche, JASA 1993).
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

/// The lines of a segment found band by band ([`banded`]).
#[derive(Clone, Debug)]
pub struct Banded {
    /// The lines, by frequency: ω and α on x's own scale, the amplitude and phase at x\[start\].
    pub lines: Vec<Line>,
    /// The stretch the lines are fitted on, x\[start .. start + len\] (the segment less the ends the bands' filters
    /// need; the whole segment when d = 1).
    pub start: usize,
    /// Its length, in x's samples.
    pub len: usize,
    /// The decimation used (1: the whole band at once, on x itself).
    pub d: usize,
    bands: Vec<Band>,
}

// one band: where the frequencies it answers for end (rad / sample of x), where its signal's 0 is, and its model
// with the noise sums (none: no line found there)
#[derive(Clone, Debug)]
struct Band {
    hi: f64,
    shift: f64,
    model: Option<(Model, Vec<f64>)>,
}

impl Banded {
    /// The MUSIC pseudospectrum at ω (rad / sample of x), from the model of the band ω is in ([`Model::pseudo_at`]):
    /// about 1 away from the lines (exactly 1 in a band with none), so the bands read on one scale.
    pub fn pseudo_at(&self, omega: f64) -> f64 {
        let band = self
            .bands
            .iter()
            .find(|b| omega < b.hi)
            .or(self.bands.last());
        match band {
            Some(Band {
                shift,
                model: Some((md, d)),
                ..
            }) => md.pseudo_at(d, (omega - shift) * self.d as f64),
            _ => 1.0,
        }
    }
}

// What a band's signal gives: its model with the noise sums (none: no line there), its lines (ω, α) by root-MUSIC
// or ESPRIT, and the noise's variance (the mean of the noise eigenvalues).
struct Fit {
    model: Option<(Model, Vec<f64>)>,
    lines: Vec<(f64, f64)>,
    noise: f64,
}

// The model of one band's signal y. With a criterion (MDL, AIC) the eigenvalues are read above `floor` (what is
// under it is no noise to tell lines from: the dust of a sound with none, a band the sound does not reach), and no
// model is made when it finds no line (model() itself keeps one at least). ESPRIT reads the damping without the
// forward-backward averaging. A line that does not turn half a cycle over y (at 0 or at π) is no line: left out.
fn fit(y: &[f64], m: usize, order: Order, esprit: bool, floor: f64) -> Fit {
    let none = Fit {
        model: None,
        lines: vec![],
        noise: 0.0,
    };
    if y.len() < 8 {
        return none;
    }
    let m = m.clamp(4, (y.len() / 2).max(4));
    let mut fb = model(y, m, order, true);
    if !matches!(order, Order::Sinusoids(_)) {
        let values: Vec<f64> = fb.eig.values.iter().map(|v| v.max(floor)).collect();
        let c = criterion(&values, fb.snapshots, order);
        let k = (0..m).min_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap_or(0);
        if k == 0 {
            return none;
        }
        let max = if (m - 1) % 2 == 0 { m - 1 } else { m - 2 };
        fb.r = (k + k % 2).clamp(2.min(max), max);
    }
    let mut lines: Vec<(f64, f64)> = if esprit {
        model(y, m, Order::Sinusoids(fb.r / 2), false).esprit()
    } else {
        // a decaying line is two dimensions under the forward-backward averaging (e^{−αn} and e^{αn}), so two
        // roots at one frequency: read once (two steady lines half a bin of y apart could not be fitted anyway)
        let mut once: Vec<(f64, f64)> = vec![];
        for (w, _) in fb.root_music() {
            let same = once
                .last()
                .is_some_and(|l| w - l.0 <= core::f64::consts::PI / y.len() as f64);
            if !same {
                once.push((w, 0.0));
            }
        }
        once
    };
    let half = core::f64::consts::PI / y.len() as f64;
    lines.retain(|&(w, _)| w >= half && w <= core::f64::consts::PI - half);
    let tail = &fb.eig.values[fb.r.min(m)..];
    let noise = tail.iter().map(|v| v.max(0.0)).sum::<f64>() / tail.len().max(1) as f64;
    let d = fb.noise_sums();
    Fit {
        model: Some((fb, d)),
        lines,
        noise,
    }
}

// The lines of a band's signal with their amplitudes, those worth keeping. With a criterion: over what noise of
// that variance gives alone — the highest point of the periodogram of white noise over n samples is near
// σ √(4 ln(n/2) / n); a line is asked to stand over σ √(4 (ln(n/2) + 7) / n), which noise passes once in a
// thousand bands (a decaying line: by its mean level over y). And under twice the signal's own peak: lines over it only cancel each other (a model of steady
// or decaying sinusoids given a glide), and say nothing of a level.
fn fitted(y: &[f64], f: &Fit, order: Order) -> Vec<Line> {
    let n = y.len().max(2) as f64;
    let least = match order {
        Order::Sinusoids(_) => 0.0,
        _ => (f.noise * 4.0 * ((n / 2.0).ln() + 7.0) / n).sqrt(),
    };
    let peak = y.iter().fold(0.0f64, |p, v| p.max(v.abs()));
    // a decaying line is weighed by its mean power over y, A² (1 − e^{−2αn}) / 2αn, not by where it starts from
    let mean = |l: &Line| {
        let u = 2.0 * l.damping * n;
        l.amplitude
            * if u.abs() < 1e-9 {
                1.0
            } else {
                (-(-u).exp_m1() / u).sqrt()
            }
    };
    amplitudes(y, &f.lines)
        .into_iter()
        .filter(|l| mean(l) > least && l.amplitude <= 2.0 * peak)
        .collect()
}

/// The lines of x band by band, for a segment sampled far above the spacing of its lines (a sound at 44.1 kHz:
/// partials 100 Hz apart are 0.014 rad / sample apart, and snapshots of m = 64 samples last 1.5 ms, a sixth of
/// the beat between two of them; the covariance then holds a few dimensions for all of them and the lines found
/// are wrong). Each band is brought down and decimated by d (a power of two; halved until a band's signal lasts 4
/// snapshots at least; 1: the model is made on x itself), so that m samples there last m·d of x:
///
/// - x, its two ends tapered over a sixteenth (a raised cosine), is transformed once (zero-padded to N, a power of
///   two); the 2d bands are N/(4d) bins wide;
/// - a band's signal is the inverse transform of N/(2d) bins around it — the band and half a band on each side,
///   the first and last bands apart, which lean on 0 and π — taken as the whole spectrum of a real signal d times
///   shorter: x's lines moved down by the first bin taken, nothing filtered within, so that white noise stays
///   white (what MDL and AIC assume) and a line keeps its amplitude;
/// - its model is made on the middle three quarters (the ends hold what the taper and the cut of the spectrum
///   leave), and only the lines found in the band itself are kept: ω = ω_band / d + the shift, α = α_band / d.
///   A line on the border of two bands, found by both, is kept once.
/// - with a criterion (MDL, AIC), a band's eigenvalues are read above a floor 100 dB under the segment's power,
///   and a line is kept when it stands over what the band's noise gives alone (so that many bands do not make
///   many false lines), and under twice the band's own peak.
///
/// With `Order::Sinusoids(p)` each band is given p sinusoids and the p strongest lines are kept. After Laroche,
/// "The use of the matrix pencil method for the spectrum analysis of musical signals", JASA 94 (1993), who
/// decimates subbands for the same reason; the bands are cut here in the frequency domain.
pub fn banded(x: &[f64], m: usize, order: Order, esprit: bool, d: usize) -> Banded {
    use core::f64::consts::PI;
    let n = x.len();
    let mut d = 1usize << (usize::BITS - 1 - d.max(1).leading_zeros());
    while d > 1 && (n / d) * 3 / 4 < 4 * m.max(4) {
        d /= 2;
    }
    let keep = |mut lines: Vec<Line>| {
        if let Order::Sinusoids(p) = order {
            lines.sort_by(|a, b| b.amplitude.total_cmp(&a.amplitude));
            lines.truncate(p);
        }
        lines.sort_by(|a, b| a.omega.total_cmp(&b.omega));
        lines
    };
    // 100 dB under the segment's power: no noise to tell lines from
    let floor = 1e-10 * x.iter().map(|v| v * v).sum::<f64>() / n.max(1) as f64;
    if d == 1 {
        let f = fit(x, m, order, esprit, floor);
        return Banded {
            lines: keep(fitted(x, &f, order)),
            start: 0,
            len: n,
            d,
            bands: vec![Band {
                hi: PI,
                shift: 0.0,
                model: f.model,
            }],
        };
    }
    let big = n.next_power_of_two();
    let (nd, edge) = (big / d, n / 16);
    let (h, wc) = (nd / 2, nd / 4);
    let mut xt = x.to_vec();
    for i in 0..edge {
        let g = 0.5 - 0.5 * (PI * (i as f64 + 0.5) / edge as f64).cos();
        xt[i] *= g;
        xt[n - 1 - i] *= g;
    }
    let mut spec = vec![C64::ZERO; big / 2 + 1];
    RealFft::cached(big).forward(&xt, &mut spec);
    // the middle of a band's signal: its samples q .. q + len (sample t there is x's sample t·d)
    let q = (n / d).div_ceil(8);
    let len = n / d - 2 * q;
    let inv = RealFft::cached(nd);
    let (mut ys, mut y) = (vec![C64::ZERO; h + 1], vec![0.0; nd]);
    let bin = 2.0 * PI / big as f64; // rad / sample of x per bin
    let margin = big as f64 / n as f64; // a bin of x itself, in bins of the padded transform
    let mut found: Vec<(Line, bool)> = vec![]; // with: on a border shared with another band
    let mut bands = Vec::with_capacity(2 * d);
    for k in 0..2 * d {
        let s = (k * wc).saturating_sub(wc / 2).min(big / 2 - h);
        for (i, v) in ys.iter_mut().enumerate() {
            *v = spec[s + i].scale(1.0 / d as f64);
        }
        // a real signal's first and last bins are real: x's own at 0 and π, nothing elsewhere
        ys[0] = C64::new(if s == 0 { ys[0].re } else { 0.0 }, 0.0);
        ys[h] = C64::new(if s + h == big / 2 { ys[h].re } else { 0.0 }, 0.0);
        inv.inverse(&ys, &mut y);
        let yi = &y[q..q + len];
        let f = fit(yi, m, order, esprit, floor);
        let (lo, hi) = ((k * wc) as f64, ((k + 1) * wc) as f64);
        for l in fitted(yi, &f, order) {
            let j = s as f64 + l.omega * nd as f64 / (2.0 * PI);
            if (k > 0 && j < lo - margin) || (k + 1 < 2 * d && j >= hi + margin) {
                continue;
            }
            let border = (k > 0 && j < lo + margin) || (k + 1 < 2 * d && j >= hi - margin);
            let phase = l.phase + bin * s as f64 * (q * d) as f64;
            found.push((
                Line {
                    omega: j * bin,
                    damping: l.damping / d as f64,
                    amplitude: l.amplitude,
                    phase: phase - 2.0 * PI * (phase / (2.0 * PI)).round(),
                },
                border,
            ));
        }
        bands.push(Band {
            hi: hi * bin,
            shift: s as f64 * bin,
            model: f.model,
        });
    }
    // a line on a border, found by the two bands that share it: the stronger reading is kept
    found.sort_by(|a, b| a.0.omega.total_cmp(&b.0.omega));
    let mut lines: Vec<Line> = Vec::with_capacity(found.len());
    let mut last_border = false;
    for (l, border) in found {
        match lines.last_mut() {
            Some(p) if border && last_border && l.omega - p.omega < 2.0 * margin * bin => {
                if l.amplitude > p.amplitude {
                    *p = l;
                }
            }
            _ => lines.push(l),
        }
        last_border = border;
    }
    Banded {
        lines: keep(lines),
        start: q * d,
        len: len * d,
        d,
        bands,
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

    // a sound at 44.1 kHz: frequencies in Hz
    const RATE: f64 = 44100.0;
    fn hz(f: f64) -> f64 {
        2.0 * PI * f / RATE
    }
    // the lines within 60 dB of the strongest: a model's order is a little over the lines there are (the noise,
    // a decaying line under the forward-backward averaging), and what it adds is at the noise's level
    fn strong(lines: &[Line]) -> Vec<Line> {
        let top = lines.iter().map(|l| l.amplitude).fold(0.0, f64::max);
        lines
            .iter()
            .filter(|l| l.amplitude > 1e-3 * top)
            .copied()
            .collect()
    }

    #[test]
    fn the_partials_of_a_low_note_are_found_band_by_band() {
        // 8 partials of 110 Hz, 1/k, 60 dB over the noise: at once (d = 1, m = 64) the lines found are wrong;
        // in bands decimated by 8 every partial is there, to 0.05 Hz and 1 % in amplitude
        let parts: Vec<(f64, f64, f64, f64)> = (1..=8)
            .map(|k| (hz(110.0 * k as f64), 0.0, 0.4 / k as f64, 0.3 * k as f64))
            .collect();
        let x = tones(16384, &parts, 1e-3);
        for esprit in [false, true] {
            let whole = banded(&x, 64, Order::Mdl, esprit, 1);
            assert!(
                whole.lines.len() < 8
                    || whole
                        .lines
                        .iter()
                        .zip(&parts)
                        .any(|(l, p)| (l.omega - p.0).abs() > hz(5.0)),
                "the whole band at once is not expected to find them"
            );
            let b = banded(&x, 64, Order::Mdl, esprit, 8);
            assert_eq!((b.d, b.start, b.len), (8, 2048, 12288));
            let lines = strong(&b.lines);
            assert_eq!(lines.len(), 8, "{:?}", b.lines);
            assert!(b.lines.len() <= 10, "{:?}", b.lines);
            for (l, p) in lines.iter().zip(&parts) {
                assert!((l.omega - p.0).abs() < hz(0.05), "{l:?} for {p:?}");
                assert!((l.amplitude / p.2 - 1.0).abs() < 0.01, "{l:?} for {p:?}");
                // the phase at x[start]
                let ph = p.3 + p.0 * b.start as f64;
                let dp = (l.phase - ph).rem_euclid(2.0 * PI);
                assert!(dp.min(2.0 * PI - dp) < 0.05, "{l:?} for {p:?}");
            }
            // the pseudospectrum, read through the bands: far over its floor at a partial, near it between two
            let at = b.pseudo_at(hz(330.0));
            let between = b.pseudo_at(hz(385.0));
            assert!(at > 1e3 * between && between < 30.0, "{at} / {between}");
            assert!((b.pseudo_at(hz(15000.0)) - 1.0).abs() < 1e-12); // a band with no line
        }
    }

    #[test]
    fn a_line_on_the_border_of_two_bands_is_found_once() {
        // d = 8 on 16384 samples: the bands are 512 bins wide; lines on a border, beside it, at both ends of the
        // spectrum, and two a few bins apart
        let bin = 2.0 * PI / 16384.0;
        for esprit in [false, true] {
            for at in [512.0, 511.6, 512.4, 1024.0, 4.0 * 512.0 + 0.2] {
                let x = tones(16384, &[(at * bin, 0.0, 0.5, 1.0)], 1e-3);
                let b = banded(&x, 64, Order::Mdl, esprit, 8);
                assert_eq!(b.lines.len(), 1, "bin {at}: {:?}", b.lines);
                assert!((b.lines[0].omega / bin - at).abs() < 0.02, "bin {at}");
                assert!((b.lines[0].amplitude - 0.5).abs() < 0.01, "bin {at}");
            }
            let set = [
                (hz(30.0), 0.0, 0.5, 0.0),
                (hz(1000.0), 0.0, 0.5, 1.0),
                (hz(1010.0), 0.0, 0.25, 2.0),
                (hz(21900.0), 0.0, 0.3, 0.5),
            ];
            let b = banded(&tones(16384, &set, 1e-3), 64, Order::Mdl, esprit, 8);
            assert_eq!(b.lines.len(), 4, "{:?}", b.lines);
            for (l, p) in b.lines.iter().zip(&set) {
                assert!((l.omega - p.0).abs() < hz(0.05), "{l:?} for {p:?}");
                assert!((l.amplitude / p.2 - 1.0).abs() < 0.02, "{l:?} for {p:?}");
            }
        }
    }

    #[test]
    fn decaying_partials_keep_their_damping_through_the_bands() {
        // three partials decaying to 1/e in 0.3, 0.2 and 0.1 s: ESPRIT's damping on x's scale, the amplitude where
        // the fitted stretch starts
        let tau = [0.3, 0.2, 0.1];
        let parts: Vec<(f64, f64, f64, f64)> = (0..3)
            .map(|k| {
                (
                    hz(220.0 * (k + 1) as f64),
                    1.0 / (tau[k] * RATE),
                    0.5,
                    k as f64,
                )
            })
            .collect();
        let x = tones(16384, &parts, 1e-4);
        let b = banded(&x, 64, Order::Mdl, true, 8);
        let lines = strong(&b.lines);
        assert_eq!(lines.len(), 3, "{:?}", b.lines);
        for (l, p) in lines.iter().zip(&parts) {
            assert!((l.omega - p.0).abs() < hz(0.05), "{l:?} for {p:?}");
            assert!((l.damping / p.1 - 1.0).abs() < 0.02, "{l:?} for {p:?}");
            let a = p.2 * (-p.1 * b.start as f64).exp();
            assert!((l.amplitude / a - 1.0).abs() < 0.02, "{l:?} for {a}");
        }
        // root-MUSIC, which knows steady lines only: each partial once (its two roots are one line), at a level
        // between those of the stretch's two ends
        let b = banded(&x, 64, Order::Mdl, false, 8);
        let lines = strong(&b.lines);
        assert_eq!(lines.len(), 3, "{:?}", b.lines);
        for (l, p) in lines.iter().zip(&parts) {
            assert!((l.omega - p.0).abs() < hz(0.5), "{l:?} for {p:?}");
            let a = p.2 * (-p.1 * b.start as f64).exp();
            let end = a * (-p.1 * b.len as f64).exp();
            assert!(
                l.amplitude < a && l.amplitude > end,
                "{l:?} for {a} … {end}"
            );
        }
    }

    #[test]
    fn noise_alone_and_short_segments_through_the_bands() {
        // white noise: MDL finds few lines in 16 bands, none above the noise's own level
        for (d, seed) in [(8, 3), (32, 4), (32, 5), (1, 6)] {
            for esprit in [false, true] {
                let b = banded(&noise(16384, 0.1, seed), 64, Order::Mdl, esprit, d);
                assert!(b.lines.is_empty(), "d = {d}: {:?}", b.lines);
            }
        }
        // a tone under the noise (−10 dB) is still a line; a sound with no noise at all has its lines and no dust
        let e = noise(16384, 0.447, 9);
        let x: Vec<f64> = (0..16384)
            .map(|t| 0.2 * (hz(440.0) * t as f64).cos() + e[t])
            .collect();
        let b = banded(&x, 64, Order::Mdl, false, 32);
        assert_eq!(b.lines.len(), 1, "{:?}", b.lines);
        assert!((b.lines[0].omega - hz(440.0)).abs() < hz(0.5));
        assert!((b.lines[0].amplitude / 0.2 - 1.0).abs() < 0.15);
        let clean = tones(
            16384,
            &[(hz(1000.0), 0.0, 0.35, 0.0), (hz(1020.0), 0.0, 0.35, 1.0)],
            0.0,
        );
        for esprit in [false, true] {
            let b = banded(&clean, 64, Order::Mdl, esprit, 32);
            assert_eq!(b.lines.len(), 2, "{:?}", b.lines);
            assert!((b.lines[1].omega - hz(1020.0)).abs() < hz(0.01));
        }
        // a set number of sinusoids: the strongest that many, whatever the bands hold
        let x = tones(
            16384,
            &[(hz(440.0), 0.0, 0.5, 0.0), (hz(3000.0), 0.0, 0.2, 0.0)],
            0.01,
        );
        let b = banded(&x, 64, Order::Sinusoids(2), true, 8);
        assert_eq!(b.lines.len(), 2);
        assert!((b.lines[0].omega - hz(440.0)).abs() < hz(0.1));
        assert!((b.lines[1].omega - hz(3000.0)).abs() < hz(0.1));
        // a segment too short for the decimation asked: less of it (a band's signal lasts 4 snapshots at least),
        // down to none, and a decimation that is not a power of two is the one below
        assert_eq!(banded(&x[..2048], 64, Order::Mdl, false, 8).d, 4);
        assert_eq!(banded(&x[..300], 64, Order::Mdl, false, 8).d, 1);
        assert_eq!(banded(&x, 64, Order::Mdl, false, 11).d, 8);
        let one = banded(&x[..300], 64, Order::Mdl, false, 1);
        assert_eq!((one.start, one.len), (0, 300));
        // a length that is not a power of two, silence, and nothing at all
        let b = banded(&x[..10000], 64, Order::Mdl, true, 8);
        assert_eq!(b.lines.len(), 2, "{:?}", b.lines);
        assert!((b.lines[0].omega - hz(440.0)).abs() < hz(0.1));
        assert!(banded(&vec![0.0; 4096], 64, Order::Mdl, false, 8)
            .lines
            .iter()
            .all(|l| l.amplitude == 0.0));
        assert!(banded(&[], 64, Order::Mdl, false, 8).lines.is_empty());
    }

    #[test]
    fn a_hum_and_a_glide_through_narrow_bands() {
        // a mains hum, 50 Hz and five harmonics 4 dB apart, beside a note of 123 Hz and its harmonics: lines 23 Hz
        // apart at the closest, which snapshots of 64 samples decimated by 8 (12 ms) do not tell apart, and
        // decimated by 32 (46 ms) do
        let mut parts: Vec<(f64, f64, f64, f64)> = (0..6)
            .map(|k| {
                let a = 10f64.powf((-24.0 - 4.0 * k as f64) / 20.0);
                (hz(50.0 * (k + 1) as f64), 0.0, a, k as f64)
            })
            .collect();
        parts.extend((1..=4).map(|k| (hz(123.0 * k as f64), 0.0, 0.2 / k as f64, 0.7 * k as f64)));
        parts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let x = tones(16384, &parts, 1e-3);
        for esprit in [false, true] {
            let b = banded(&x, 64, Order::Mdl, esprit, 32);
            assert_eq!((b.d, b.start, b.len), (32, 2048, 12288));
            assert_eq!(b.lines.len(), parts.len(), "{:?}", b.lines);
            for (l, p) in b.lines.iter().zip(&parts) {
                assert!((l.omega - p.0).abs() < hz(0.1), "{l:?} for {p:?}");
                assert!((l.amplitude / p.2 - 1.0).abs() < 0.03, "{l:?} for {p:?}");
            }
            let coarse = banded(&x, 64, Order::Mdl, esprit, 8);
            assert!(
                coarse.lines.len() != parts.len()
                    || coarse
                        .lines
                        .iter()
                        .zip(&parts)
                        .any(|(l, p)| (l.omega - p.0).abs() > hz(2.0)),
                "12 ms snapshots are not expected to tell them apart"
            );
        }
        // a glide (4 to 6 kHz over the segment) is no line: whatever the model makes of it, no level over the
        // sound's own, and the steady tone beside it is read right
        let x: Vec<f64> = (0..16384)
            .map(|t| {
                let t = t as f64;
                0.3 * (hz(4000.0) * t + hz(2000.0) * t * t / 32768.0).cos()
                    + 0.2 * (hz(1000.0) * t).cos()
            })
            .collect();
        for esprit in [false, true] {
            let b = banded(&x, 64, Order::Mdl, esprit, 32);
            assert!(b.lines.iter().all(|l| l.amplitude <= 1.0), "{:?}", b.lines);
            let tone: Vec<&Line> = b
                .lines
                .iter()
                .filter(|l| (l.omega - hz(1000.0)).abs() < hz(1.0))
                .collect();
            assert_eq!(tone.len(), 1);
            assert!(
                (tone[0].amplitude / 0.2 - 1.0).abs() < 0.01,
                "{:?}",
                tone[0]
            );
        }
    }
}
