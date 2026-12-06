//! Empirical mode decomposition (Huang et al. 1998) and its noise-assisted versions, done as the reference codes
//! do them, so the modes agree with theirs:
//!
//! * the sifting of Rilling, Flandrin & Gonçalves (2003, `emd.m`): extrema found on the samples (plateaus at their
//!   middle), the envelopes made of not-a-knot cubic splines through them, two extrema mirrored at each end
//!   (`boundary_conditions`), and their stopping criterion on the envelopes' mean against their amplitude
//!   (`sd`, `sd2`, `tol`); or a fixed number of siftings, or Huang's S-number;
//! * EEMD (Wu & Huang 2009): the modes of the signal plus white noise, averaged over the trials;
//! * CEEMDAN, improved (Colominas, Schlotthauer & Torres 2014, as PyEMD's `CEEMDAN`): the k-th mode from the local
//!   means of the residue plus the k-th EMD mode of each noise, which leaves no residual noise in the modes and
//!   no spurious ones.
//!
//! Then the Hilbert-Huang view: each mode's analytic signal, its instantaneous amplitude and frequency, and the
//! Hilbert spectrum on a [`Grid`]. Times in samples, frequencies in rad / sample. `validation/validate.py` checks
//! the modes against PyEMD and the analytic signal against SciPy.
//!
//! The extrema, boundary conditions, stopping rules and CEEMDAN loop follow PyEMD (Dawid Laszuk, Apache License
//! 2.0; see THIRD_PARTY_NOTICES.md), rewritten in Rust.

use crate::complex::C64;
use crate::fft::{Fft, RealFft};
use crate::grid::Grid;
use crate::signals;

/// When the sifting of a mode stops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    /// Rilling et al.: stop when the mean of the envelopes is small against their amplitude a, |m| / a < `sd` on
    /// all but a fraction `tol` of the samples and < `sd2` everywhere (defaults 0.05, 0.5, 0.05).
    Rilling {
        /// The threshold on most samples.
        sd: f64,
        /// The threshold on every sample.
        sd2: f64,
        /// The fraction of samples allowed over `sd`.
        tol: f64,
    },
    /// A fixed number of siftings (10 is Wang et al.'s advice); comparable from one signal to another.
    Fixed(usize),
    /// Huang's S-number: stop once the numbers of extrema and zero crossings differ by at most one, this many
    /// siftings in a row.
    SNumber(usize),
}

impl Stop {
    /// Rilling et al.'s defaults.
    pub const RILLING: Stop = Stop::Rilling {
        sd: 0.05,
        sd2: 0.5,
        tol: 0.05,
    };
}

/// An empirical mode decomposition's settings.
#[derive(Clone, Copy, Debug)]
pub struct Emd {
    /// When the sifting of a mode stops.
    pub stop: Stop,
    /// At most this many siftings per mode.
    pub max_siftings: usize,
    /// At most this many modes (0: until the residue has fewer than 3 extrema).
    pub max_modes: usize,
    /// Extrema mirrored at each end to draw the envelopes (2, as Rilling et al.).
    pub nbsym: usize,
}

impl Default for Emd {
    fn default() -> Self {
        Emd {
            stop: Stop::RILLING,
            max_siftings: 2000,
            max_modes: 0,
            nbsym: 2,
        }
    }
}

/// The modes of a decomposition: the intrinsic mode functions, fastest first, and the residue. Their sum is the
/// signal (to rounding).
#[derive(Clone, Debug, Default)]
pub struct Modes {
    /// The IMFs, fastest first.
    pub imfs: Vec<Vec<f64>>,
    /// What is left: a trend with fewer than 3 extrema, or what the last mode left.
    pub residue: Vec<f64>,
    /// The siftings each IMF took (EMD only).
    pub siftings: Vec<usize>,
}

impl Modes {
    /// The sum of the IMFs and the residue: the signal back.
    pub fn sum(&self) -> Vec<f64> {
        let mut out = self.residue.clone();
        for m in &self.imfs {
            out.iter_mut().zip(m).for_each(|(o, v)| *o += v);
        }
        out
    }

    /// Huang's index of orthogonality: the energy of the cross terms of the IMFs and the residue over the
    /// signal's, Σ_{j≠k} ⟨c_j, c_k⟩ / ‖x‖² (0 for orthogonal modes; a few percent is usual).
    pub fn orthogonality(&self) -> f64 {
        let all: Vec<&Vec<f64>> = self
            .imfs
            .iter()
            .chain(core::iter::once(&self.residue))
            .collect();
        let x = self.sum();
        let energy: f64 = x.iter().map(|v| v * v).sum();
        let mut cross = 0.0;
        for j in 0..all.len() {
            for k in j + 1..all.len() {
                cross += 2.0 * all[j].iter().zip(all[k]).map(|(a, b)| a * b).sum::<f64>();
            }
        }
        if energy > 0.0 {
            cross / energy
        } else {
            0.0
        }
    }
}

// ---- extrema ----

/// The local extrema of a signal (indices; a plateau's at its middle) and its number of zero crossings, as
/// Rilling et al.'s `extr.m` (and PyEMD's "simple" detection) find them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extrema {
    /// Indices of the maxima.
    pub max: Vec<usize>,
    /// Indices of the minima.
    pub min: Vec<usize>,
    /// Number of zero crossings (a run of zeros counts once).
    pub zeros: usize,
}

impl Extrema {
    /// Number of extrema.
    pub fn count(&self) -> usize {
        self.max.len() + self.min.len()
    }
}

/// Finds the extrema and zero crossings of `x`.
pub fn extrema(x: &[f64]) -> Extrema {
    let n = x.len();
    let mut e = Extrema::default();
    if n < 3 {
        return e;
    }
    // zero crossings: sign changes, plus each run of exact zeros once
    e.zeros = x.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
    let mut i = 0;
    while i < n {
        if x[i] == 0.0 {
            while i < n && x[i] == 0.0 {
                i += 1;
            }
            e.zeros += 1;
        } else {
            i += 1;
        }
    }
    // strict extrema: the slope changes sign
    let mut flat = false;
    let mut prev = x[1] - x[0];
    for k in 0..n - 2 {
        let next = x[k + 2] - x[k + 1];
        flat |= prev == 0.0;
        if prev * next < 0.0 {
            if prev > 0.0 {
                e.max.push(k + 1)
            } else {
                e.min.push(k + 1)
            }
        }
        prev = next;
    }
    if !flat {
        return e; // no plateau inside (a flat last step cannot be one)
    }
    // plateaus (runs of zero slope) inside the signal: an extremum at their middle when the slope changes sign
    // across them (half-way rounded to even, as NumPy does)
    let d: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    let mut k = 0;
    let (mut pmax, mut pmin) = (Vec::new(), Vec::new());
    while k < d.len() {
        if d[k] != 0.0 {
            k += 1;
            continue;
        }
        let deb = k;
        while k < d.len() && d[k] == 0.0 {
            k += 1;
        }
        let fin = k; // the first nonzero slope after the run (d.len() when the run reaches the end)
        if deb == 0 || fin == d.len() {
            continue;
        }
        let (sum, q) = (deb + fin, (deb + fin) / 2);
        let mid = if sum % 2 == 0 || q % 2 == 0 { q } else { q + 1 }; // half rounded to even
        if d[deb - 1] > 0.0 && d[fin] < 0.0 {
            pmax.push(mid);
        } else if d[deb - 1] < 0.0 && d[fin] > 0.0 {
            pmin.push(mid);
        }
    }
    if !pmax.is_empty() {
        e.max.extend(pmax);
        e.max.sort_unstable();
    }
    if !pmin.is_empty() {
        e.min.extend(pmin);
        e.min.sort_unstable();
    }
    e
}

// ---- envelopes ----

/// The extrema with `nbsym` of them mirrored beyond each end (Rilling et al.'s `boundary_conditions`): the
/// envelopes' knots (positions, values) for the maxima and for the minima. None when there are too few extrema.
fn knots(x: &[f64], e: &Extrema, nbsym: usize) -> Option<[(Vec<f64>, Vec<f64>); 2]> {
    let (imax, imin) = (&e.max, &e.min);
    if imax.is_empty() || imin.is_empty() || e.count() < 3 {
        return None;
    }
    let n = x.len();
    let (emax, emin) = (imax.len(), imin.len());
    let rev = |v: &[usize]| v.iter().rev().copied().collect::<Vec<usize>>();
    let take = |v: &[usize], a: usize, b: usize| {
        v[a.min(v.len())..b.min(v.len()).max(a.min(v.len()))].to_vec()
    };

    // the left end: which extrema to mirror, and about which point
    let (mut lmax, mut lmin, mut lsym);
    if imax[0] < imin[0] {
        if x[0] > x[imin[0]] {
            lmax = rev(&take(imax, 1, nbsym + 1));
            lmin = rev(&take(imin, 0, nbsym));
            lsym = imax[0];
        } else {
            lmax = rev(&take(imax, 0, nbsym));
            lmin = rev(&take(imin, 0, nbsym.saturating_sub(1)));
            lmin.push(0);
            lsym = 0;
        }
    } else if x[0] < x[imax[0]] {
        lmax = rev(&take(imax, 0, nbsym));
        lmin = rev(&take(imin, 1, nbsym + 1));
        lsym = imin[0];
    } else {
        lmax = rev(&take(imax, 0, nbsym.saturating_sub(1)));
        lmax.push(0);
        lmin = rev(&take(imin, 0, nbsym));
        lsym = 0;
    }
    // the right end
    let (mut rmax, mut rmin, mut rsym);
    if imax[emax - 1] < imin[emin - 1] {
        if x[n - 1] < x[imax[emax - 1]] {
            rmax = rev(&take(imax, emax.saturating_sub(nbsym), emax));
            rmin = rev(&take(imin, emin.saturating_sub(nbsym + 1), emin - 1));
            rsym = imin[emin - 1];
        } else {
            let mut v = take(imax, (emax + 1).saturating_sub(nbsym), emax);
            v.push(n - 1);
            rmax = rev(&v);
            rmin = rev(&take(imin, emin.saturating_sub(nbsym), emin));
            rsym = n - 1;
        }
    } else if x[n - 1] > x[imin[emin - 1]] {
        rmax = rev(&take(imax, emax.saturating_sub(nbsym + 1), emax - 1));
        rmin = rev(&take(imin, emin.saturating_sub(nbsym), emin));
        rsym = imax[emax - 1];
    } else {
        rmax = rev(&take(imax, emax.saturating_sub(nbsym), emax));
        let mut v = take(imin, (emin + 1).saturating_sub(nbsym), emin);
        v.push(n - 1);
        rmin = rev(&v);
        rsym = n - 1;
    }
    // when a list came out empty, all of that kind
    for (v, all) in [
        (&mut lmin, imin),
        (&mut rmin, imin),
        (&mut lmax, imax),
        (&mut rmax, imax),
    ] {
        if v.is_empty() {
            *v = all.clone();
        }
    }
    let mirror = |sym: usize, v: &[usize]| {
        v.iter()
            .map(|&i| 2.0 * sym as f64 - i as f64)
            .collect::<Vec<f64>>()
    };
    let (mut tlmin, mut tlmax) = (mirror(lsym, &lmin), mirror(lsym, &lmax));
    let (mut trmin, mut trmax) = (mirror(rsym, &rmin), mirror(rsym, &rmax));
    // a mirrored point that does not fall beyond the end: mirror about the end sample instead
    if tlmin[0] > 0.0 || tlmax[0] > 0.0 {
        if lsym == imax[0] {
            lmax = rev(&take(imax, 0, nbsym));
        } else {
            lmin = rev(&take(imin, 0, nbsym));
        }
        if lsym == 0 {
            return None;
        }
        lsym = 0;
        tlmin = mirror(lsym, &lmin);
        tlmax = mirror(lsym, &lmax);
    }
    if *trmin.last()? < (n - 1) as f64 || *trmax.last()? < (n - 1) as f64 {
        if rsym == imax[emax - 1] {
            rmax = rev(&take(imax, emax.saturating_sub(nbsym), emax));
        } else {
            rmin = rev(&take(imin, emin.saturating_sub(nbsym), emin));
        }
        if rsym == n - 1 {
            return None;
        }
        rsym = n - 1;
        trmin = mirror(rsym, &rmin);
        trmax = mirror(rsym, &rmax);
    }
    let side = |tl: Vec<f64>, l: &[usize], mid: &[usize], tr: Vec<f64>, r: &[usize]| {
        let t: Vec<f64> = tl
            .into_iter()
            .chain(mid.iter().map(|&i| i as f64))
            .chain(tr)
            .collect();
        let z: Vec<f64> = l.iter().chain(mid).chain(r).map(|&i| x[i]).collect();
        // the same position twice (a mirrored point on an extremum): the later one only
        let keep: Vec<usize> = (0..t.len())
            .filter(|&i| i + 1 == t.len() || t[i + 1] != t[i])
            .collect();
        (
            keep.iter().map(|&i| t[i]).collect::<Vec<f64>>(),
            keep.iter().map(|&i| z[i]).collect::<Vec<f64>>(),
        )
    };
    Some([
        side(tlmax, &lmax, imax, trmax, &rmax),
        side(tlmin, &lmin, imin, trmin, &rmin),
    ])
}

/// The cubic spline through the knots (t increasing), evaluated at 0, 1, … n−1 (extrapolated beyond them):
/// not-a-knot from 4 knots on (MATLAB's `spline`, SciPy's `CubicSpline`), natural with 3, a line with 2.
pub fn spline(t: &[f64], z: &[f64], n: usize, out: &mut [f64]) {
    let m = t.len();
    assert!(m >= 2 && z.len() == m && out.len() >= n);
    let h: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    let slope: Vec<f64> = (0..m - 1).map(|i| (z[i + 1] - z[i]) / h[i]).collect();
    // s: the slopes at the knots, from a tridiagonal system (sub a, diagonal b, super c, right side r)
    let s: Vec<f64> = if m == 2 {
        vec![slope[0]; 2]
    } else {
        let (mut a, mut b, mut c, mut r) = (vec![0.0; m], vec![0.0; m], vec![0.0; m], vec![0.0; m]);
        for i in 1..m - 1 {
            a[i] = h[i];
            b[i] = 2.0 * (h[i - 1] + h[i]);
            c[i] = h[i - 1];
            r[i] = 3.0 * (h[i] * slope[i - 1] + h[i - 1] * slope[i]);
        }
        if m == 3 {
            // natural ends: zero second derivative
            b[0] = 2.0;
            c[0] = 1.0;
            r[0] = 3.0 * slope[0];
            a[m - 1] = 1.0;
            b[m - 1] = 2.0;
            r[m - 1] = 3.0 * slope[m - 2];
        } else {
            // not-a-knot: the third derivative continuous across the second and the second-to-last knots
            let d0 = h[0] + h[1];
            b[0] = h[1];
            c[0] = d0;
            r[0] = ((h[0] + 2.0 * d0) * h[1] * slope[0] + h[0] * h[0] * slope[1]) / d0;
            let dm = h[m - 3] + h[m - 2];
            a[m - 1] = dm;
            b[m - 1] = h[m - 3];
            r[m - 1] = (h[m - 2] * h[m - 2] * slope[m - 3]
                + (2.0 * dm + h[m - 2]) * h[m - 3] * slope[m - 2])
                / dm;
        }
        // Thomas algorithm
        for i in 1..m {
            let w = a[i] / b[i - 1];
            b[i] -= w * c[i - 1];
            r[i] -= w * r[i - 1];
        }
        let mut s = vec![0.0; m];
        s[m - 1] = r[m - 1] / b[m - 1];
        for i in (0..m - 1).rev() {
            s[i] = (r[i] - c[i] * s[i + 1]) / b[i];
        }
        s
    };
    // each piece as a cubic in (x − tᵢ), evaluated at the samples it covers (the end pieces extended)
    let mut k = 0;
    for i in 0..m - 1 {
        let d = (s[i] + s[i + 1] - 2.0 * slope[i]) / h[i];
        let (c1, c2, c3) = (s[i], (slope[i] - s[i]) / h[i] - d, d / h[i]);
        let end = if i + 2 == m {
            n
        } else {
            (t[i + 1].ceil().max(0.0) as usize).min(n)
        };
        while k < end {
            let dx = k as f64 - t[i];
            out[k] = z[i] + dx * (c1 + dx * (c2 + dx * c3));
            k += 1;
        }
    }
}

/// The mean of the upper and lower envelopes of `x` into `mean`, and their half-difference (the local amplitude)
/// into `amp`; the number of extrema, or None with fewer than 3 (a trend).
fn envelopes(
    x: &[f64],
    e: &Extrema,
    nbsym: usize,
    mean: &mut [f64],
    amp: &mut [f64],
) -> Option<usize> {
    let [(tmax, zmax), (tmin, zmin)] = knots(x, e, nbsym)?;
    if tmax.len() < 2 || tmin.len() < 2 {
        return None;
    }
    let n = x.len();
    spline(&tmax, &zmax, n, mean);
    spline(&tmin, &zmin, n, amp);
    for (m, a) in mean.iter_mut().zip(amp.iter_mut()) {
        let (hi, lo) = (*m, *a);
        *m = 0.5 * (hi + lo);
        *a = 0.5 * (hi - lo).abs();
    }
    Some(e.count())
}

impl Emd {
    /// One IMF sifted out of `x` (with how many siftings), or None when `x` is a trend: fewer than 3 extrema,
    /// before or during the sifting (PyEMD's rule: a sifting that flattens the mode leaves `x` whole as the
    /// residue).
    pub fn sift(&self, x: &[f64]) -> Option<(Vec<f64>, usize)> {
        let n = x.len();
        let mut h = x.to_vec();
        let (mut mean, mut amp) = (vec![0.0; n], vec![0.0; n]);
        let mut e = extrema(&h);
        envelopes(&h, &e, self.nbsym, &mut mean, &mut amp)?;
        let mut siftings = 0;
        let mut proto = 0; // S-number: siftings in a row with as many zero crossings as extrema (±1)
        loop {
            // the criterion before each sifting (Rilling et al.): is h an IMF already?
            if let Stop::Rilling { sd, sd2, tol } = self.stop {
                let (mut over, mut any) = (0usize, false);
                for (m, a) in mean.iter().zip(&amp) {
                    let r = if *a > 0.0 {
                        m.abs() / a
                    } else if *m == 0.0 {
                        0.0
                    } else {
                        f64::INFINITY
                    };
                    over += (r > sd) as usize;
                    any |= r > sd2;
                }
                if !(over as f64 / n as f64 > tol || any) {
                    break;
                }
            }
            if siftings >= self.max_siftings {
                break;
            }
            h.iter_mut().zip(&mean).for_each(|(v, m)| *v -= m);
            siftings += 1;
            e = extrema(&h);
            match self.stop {
                Stop::Fixed(k) if siftings >= k => break,
                Stop::SNumber(s) if siftings > 1 => {
                    proto = if e.count().abs_diff(e.zeros) < 2 {
                        proto + 1
                    } else {
                        0
                    };
                    if proto >= s {
                        break;
                    }
                }
                _ => {}
            }
            envelopes(&h, &e, self.nbsym, &mut mean, &mut amp)?;
        }
        Some((h, siftings))
    }

    /// The decomposition of `x`: IMFs sifted one after the other until the residue has fewer than 3 extrema (or
    /// [`Emd::max_modes`] of them).
    pub fn decompose(&self, x: &[f64]) -> Modes {
        let mut r = x.to_vec();
        let mut modes = Modes::default();
        while self.max_modes == 0 || modes.imfs.len() < self.max_modes {
            let Some((imf, k)) = self.sift(&r) else { break };
            r.iter_mut().zip(&imf).for_each(|(v, c)| *v -= c);
            modes.imfs.push(imf);
            modes.siftings.push(k);
        }
        modes.residue = r;
        modes
    }

    /// What is left of `x` once its first IMF is taken out (its local mean); `x` itself when it has no IMF.
    fn local_mean(&self, x: &[f64]) -> Vec<f64> {
        match self.sift(x) {
            Some((imf, _)) => x.iter().zip(&imf).map(|(v, c)| v - c).collect(),
            None => x.to_vec(),
        }
    }

    /// Ensemble EMD (Wu & Huang 2009): the IMFs of `x` plus white noise of standard deviation `epsilon` × std(x),
    /// averaged over `trials` noises (seeded), mode by mode. See [`Emd::eemd_with`].
    pub fn eemd(&self, x: &[f64], trials: usize, epsilon: f64, seed: u64) -> Modes {
        let beta = epsilon * std(x);
        let noises: Vec<Vec<f64>> = (0..trials.max(1))
            .map(|i| {
                signals::noise(x.len(), seed.wrapping_add(i as u64))
                    .into_iter()
                    .map(|w| beta * w)
                    .collect()
            })
            .collect();
        self.eemd_with(x, &noises)
    }

    /// Ensemble EMD with the given noises (already scaled): the mean over the noises of the modes of x + noise,
    /// [`Emd::max_modes`] of them (else ⌊log2 n⌋ − 1). A trial with fewer IMFs puts its residue in the next mode
    /// and nothing after (the trend lands with the slow modes, and each trial adds up to x + its noise); the
    /// residue makes the sum exact.
    pub fn eemd_with(&self, x: &[f64], noises: &[Vec<f64>]) -> Modes {
        let n = x.len();
        let count = if self.max_modes > 0 {
            self.max_modes
        } else {
            (usize::BITS - n.max(2).leading_zeros()) as usize - 2
        };
        let one = Emd {
            max_modes: count,
            ..*self
        };
        let mut sum = vec![vec![0.0; n]; count];
        for w in noises {
            let xi: Vec<f64> = x.iter().zip(w).map(|(v, w)| v + w).collect();
            let m = one.decompose(&xi);
            let rows = m.imfs.len();
            let trend = (rows < count).then_some(m.residue);
            for (s, mode) in sum.iter_mut().zip(m.imfs.into_iter().chain(trend)) {
                s.iter_mut().zip(mode).for_each(|(a, b)| *a += b);
            }
        }
        let t = noises.len().max(1) as f64;
        let imfs: Vec<Vec<f64>> = sum
            .into_iter()
            .map(|m| m.into_iter().map(|v| v / t).collect())
            .collect();
        finish(x, imfs)
    }

    /// Improved CEEMDAN (Colominas et al. 2014) with the given white noises (one per trial, as long as `x`):
    /// `x` scaled to unit variance; each noise's EMD modes (its IMFs, then its residue, as Colominas' `ceemdan.m`
    /// and PyEMD) scaled by the std of its first; the first mode the mean of the first IMF of x + ε·E₁(wᵢ); then
    /// each next one the residue minus the mean local mean of residue + ε·std(residue)·E_k(wᵢ) (the residue alone
    /// once a noise has no k-th mode), until the residue is a trend (or [`Emd::max_modes`]).
    pub fn ceemdan_with(&self, x: &[f64], noises: &[Vec<f64>], epsilon: f64) -> Modes {
        let sigma = std(x);
        if sigma == 0.0 || noises.is_empty() {
            return Modes {
                residue: x.to_vec(),
                ..Modes::default()
            };
        }
        let s: Vec<f64> = x.iter().map(|v| v / sigma).collect();
        let all = Emd {
            max_modes: 0,
            ..*self
        };
        let noise_modes: Vec<Vec<Vec<f64>>> = noises
            .iter()
            .map(|w| {
                let d = all.decompose(w);
                let mut imfs = d.imfs;
                if d.residue.iter().any(|v| v.abs() > 1e-8) {
                    imfs.push(d.residue);
                }
                let k = imfs.first().map_or(0.0, |m| std(m));
                if k > 0.0 {
                    imfs.into_iter()
                        .map(|m| m.into_iter().map(|v| v / k).collect())
                        .collect()
                } else {
                    imfs
                }
            })
            .collect();
        let t = noises.len() as f64;
        let add = |r: &[f64], beta: f64, e: Option<&Vec<f64>>| -> Vec<f64> {
            match e {
                Some(e) => r.iter().zip(e).map(|(v, w)| v + beta * w).collect(),
                None => r.to_vec(),
            }
        };
        // the first mode: the mean of the first IMF of each x + ε E1(w)
        let mut first = vec![0.0; s.len()];
        for nm in &noise_modes {
            let xi = add(&s, epsilon, nm.first());
            let lm = self.local_mean(&xi);
            first
                .iter_mut()
                .zip(xi.iter().zip(&lm))
                .for_each(|(f, (a, b))| *f += (a - b) / t);
        }
        let mut r: Vec<f64> = s.iter().zip(&first).map(|(a, b)| a - b).collect();
        let mut imfs = vec![first];
        while (self.max_modes == 0 || imfs.len() < self.max_modes) && self.sift(&r).is_some() {
            let k = imfs.len();
            let beta = epsilon * std(&r);
            let mut local = vec![0.0; r.len()];
            for nm in &noise_modes {
                let lm = self.local_mean(&add(&r, beta, nm.get(k)));
                local.iter_mut().zip(lm).for_each(|(l, v)| *l += v / t);
            }
            imfs.push(r.iter().zip(&local).map(|(a, b)| a - b).collect());
            r = local;
        }
        let imfs = imfs
            .into_iter()
            .map(|m| m.into_iter().map(|v| v * sigma).collect())
            .collect();
        finish(x, imfs)
    }

    /// [`Emd::ceemdan_with`] with `trials` seeded Gaussian noises.
    pub fn ceemdan(&self, x: &[f64], trials: usize, epsilon: f64, seed: u64) -> Modes {
        let noises: Vec<Vec<f64>> = (0..trials.max(1))
            .map(|i| signals::noise(x.len(), seed.wrapping_add(i as u64)))
            .collect();
        self.ceemdan_with(x, &noises, epsilon)
    }
}

/// The modes with the residue that makes their sum `x`.
fn finish(x: &[f64], imfs: Vec<Vec<f64>>) -> Modes {
    let mut residue = x.to_vec();
    for m in &imfs {
        residue.iter_mut().zip(m).for_each(|(r, v)| *r -= v);
    }
    Modes {
        imfs,
        residue,
        siftings: Vec::new(),
    }
}

/// The population standard deviation.
pub fn std(x: &[f64]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let n = x.len() as f64;
    let mean = x.iter().sum::<f64>() / n;
    (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt()
}

// ---- Hilbert ----

/// The analytic signal of `x` (x + i·H{x}), by the FFT: the spectrum's negative frequencies zeroed, the positive
/// ones doubled, over the next power of two ≥ the length (zero-padded; SciPy's `hilbert(x, N)` truncated).
pub fn analytic(x: &[f64]) -> Vec<C64> {
    let n = x.len();
    let len = n.max(4).next_power_of_two();
    // the positive half of the spectrum from a real FFT (half the work), doubled; the rest stays zero
    let mut half = vec![C64::ZERO; len / 2 + 1];
    RealFft::cached(len).forward(x, &mut half);
    let mut z = vec![C64::ZERO; len];
    for (k, v) in half.iter().enumerate() {
        z[k] = if k == 0 || k == len / 2 {
            *v
        } else {
            v.scale(2.0)
        };
    }
    let fft = Fft::cached(len);
    fft.inverse(&mut z);
    z.truncate(n);
    z
}

/// A mode's instantaneous amplitude |z| and frequency (rad / sample): the mean of the phase's steps before and after
/// each sample, arg(z[n]·z̄[n−1]) and arg(z[n+1]·z̄[n]) (one step at the ends), as `np.gradient(np.unwrap(angle))`.
/// Each step is unambiguous up to π, so up to Nyquist (a step over two samples would fold past a quarter of the rate).
pub fn instantaneous(x: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let z = analytic(x);
    let n = z.len();
    let amp = z.iter().map(|v| v.abs()).collect();
    let step: Vec<f64> = z.windows(2).map(|w| (w[1] * w[0].conj()).arg()).collect();
    let omega = (0..n)
        .map(
            |i| match (i.checked_sub(1).map(|p| step[p]), step.get(i).copied()) {
                (Some(a), Some(b)) => 0.5 * (a + b),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => 0.0,
            },
        )
        .collect();
    (amp, omega)
}

/// The Hilbert spectrum of the modes on `grid`: each mode's instantaneous energy |z|² put in the cell of its time
/// and instantaneous frequency, averaged over the samples of each column (so that a sinusoid of amplitude A reads
/// A², as the other representations). `start` is the time, in samples, of the modes' first sample.
pub fn hilbert_spectrum(imfs: &[Vec<f64>], start: f64, grid: &Grid) -> Vec<f64> {
    let mut e = vec![0.0; grid.rows * grid.cols];
    let mut per_col = vec![0usize; grid.cols];
    let n = imfs.first().map_or(0, |m| m.len());
    for k in 0..n {
        if let Some(c) = grid.col(start + k as f64) {
            per_col[c] += 1;
        }
    }
    for m in imfs {
        let (amp, omega) = instantaneous(m);
        for (k, (a, w)) in amp.iter().zip(&omega).enumerate() {
            if let (Some(c), Some(r)) = (grid.col(start + k as f64), grid.row(*w)) {
                e[r * grid.cols + c] += a * a / per_col[c] as f64;
            }
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn tone(n: usize, f: f64, a: f64) -> Vec<f64> {
        (0..n)
            .map(|i| a * (2.0 * PI * f * i as f64).cos())
            .collect()
    }

    #[test]
    fn extrema_plateaus_and_zeros() {
        let x = [0.0, 1.0, 1.0, 1.0, 0.0, -1.0, -1.0, 0.0, 2.0, 0.0];
        let e = extrema(&x);
        assert_eq!(e.max, vec![2, 8]);
        assert_eq!(e.min, vec![6]); // the run of slopes 5..6: (5 + 6) / 2 rounds half to even, as NumPy
        assert_eq!(e.zeros, 4); // no sign change between neighbours, four exact zeros
    }

    #[test]
    fn the_spline_is_exact_on_cubics_and_through_its_knots() {
        let t = [-3.0, 0.5, 2.0, 7.0, 8.5, 12.0];
        let f = |x: f64| 0.3 * x * x * x - x * x + 2.0 * x - 1.0;
        let z: Vec<f64> = t.iter().map(|&x| f(x)).collect();
        let mut out = vec![0.0; 14];
        spline(&t, &z, 14, &mut out);
        for (k, v) in out.iter().enumerate() {
            assert!(
                (v - f(k as f64)).abs() < 1e-9,
                "{k}: {v} vs {}",
                f(k as f64)
            );
        }
    }

    #[test]
    fn two_tones_come_apart_and_sum_back() {
        let n = 2048;
        let (fast, slow) = (tone(n, 0.11, 1.0), tone(n, 0.013, 0.7));
        let x: Vec<f64> = fast.iter().zip(&slow).map(|(a, b)| a + b + 0.2).collect();
        for stop in [Stop::RILLING, Stop::Fixed(10), Stop::SNumber(4)] {
            let m = Emd {
                stop,
                ..Emd::default()
            }
            .decompose(&x);
            let back = m.sum();
            assert!(
                x.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-12),
                "{stop:?}: complete"
            );
            // away from the ends, IMF 1 is the fast tone and IMF 2 the slow one
            let err = |a: &[f64], b: &[f64]| {
                (300..n - 300)
                    .map(|i| (a[i] - b[i]).abs())
                    .fold(0.0, f64::max)
            };
            // (a few percent of mixing is the method's own: PyEMD gives 0.026 and 0.029 on this signal)
            assert!(
                err(&m.imfs[0], &fast) < 0.04,
                "{stop:?}: IMF 1 {}",
                err(&m.imfs[0], &fast)
            );
            assert!(
                err(&m.imfs[1], &slow) < 0.06,
                "{stop:?}: IMF 2 {}",
                err(&m.imfs[1], &slow)
            );
            assert!(
                m.orthogonality().abs() < 0.05,
                "{stop:?}: IO {}",
                m.orthogonality()
            );
        }
    }

    #[test]
    fn noise_assisted_versions_are_complete() {
        let n = 1024;
        let x: Vec<f64> = tone(n, 0.07, 1.0)
            .iter()
            .zip(signals::noise(n, 3))
            .map(|(a, w)| a + 0.1 * w)
            .collect();
        let emd = Emd {
            stop: Stop::Fixed(10),
            ..Emd::default()
        };
        for m in [emd.eemd(&x, 8, 0.2, 1), emd.ceemdan(&x, 8, 0.2, 1)] {
            let back = m.sum();
            assert!(x.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-9));
            assert!(m.imfs.len() >= 3);
        }
        // CEEMDAN: the tone in one mode (the one closest to it)
        let m = emd.ceemdan(&x, 16, 0.2, 7);
        let t = tone(n, 0.07, 1.0);
        let best = m
            .imfs
            .iter()
            .map(|c| (200..n - 200).map(|i| (c[i] - t[i]).powi(2)).sum::<f64>())
            .fold(f64::INFINITY, f64::min);
        // (the noise inside the tone's octave, and a little mixing with the next mode)
        assert!(
            best / (n - 400) as f64 / 0.5 < 0.12,
            "relative error {}",
            best / (n - 400) as f64 / 0.5
        );
    }

    #[test]
    fn hilbert_reads_a_tone_and_a_chirp() {
        let n = 4096;
        let (amp, omega) = instantaneous(&tone(n, 0.05, 0.8));
        // the circular FFT's jump at the ends fades as 1 / distance
        for i in 1000..n - 1000 {
            assert!((amp[i] - 0.8).abs() < 1e-3 && (omega[i] - 2.0 * PI * 0.05).abs() < 1e-3);
        }
        // up to Nyquist: a step over two samples would read 0.43 as −0.14
        let (_, omega) = instantaneous(&tone(n, 0.43, 1.0));
        assert!((1000..n - 1000).all(|i| (omega[i] - 2.0 * PI * 0.43).abs() < 1e-3));
        let chirp = signals::fmlin(n, 0.05, 0.2, 1.0);
        let (_, omega) = instantaneous(&chirp);
        let want = |i: usize| 2.0 * PI * (0.05 + 0.15 * i as f64 / (n - 1) as f64);
        assert!((1000..n - 1000).all(|i| (omega[i] - want(i)).abs() < 5e-3));
    }

    #[test]
    fn the_hilbert_spectrum_of_a_tone_is_its_energy_in_one_row() {
        use crate::grid::{FreqAxis, Scale};
        let rate = 8000.0;
        let g = Grid {
            t0: 0.0,
            t1: 4096.0,
            cols: 16,
            rows: 40,
            rate,
            axis: FreqAxis {
                scale: Scale::Linear,
                fmin: 0.0,
                fmax: 4000.0,
            },
        };
        let x = tone(4096, 1062.5 / rate, 0.5); // 544 periods: no jump at the ends; inside the row 1000-1100 Hz
        let e = hilbert_spectrum(&[x], 0.0, &g);
        let row = g.row(2.0 * PI * 1062.5 / rate).unwrap();
        for c in 2..14 {
            let col: f64 = (0..g.rows).map(|r| e[r * g.cols + c]).sum();
            assert!(
                (col - 0.25).abs() < 1e-3 && (e[row * g.cols + c] - 0.25).abs() < 5e-3,
                "column {c}"
            );
        }
    }
}
