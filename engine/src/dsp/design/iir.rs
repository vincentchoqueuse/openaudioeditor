// iir.rs — IIR design as scipy.signal does it (see THIRD_PARTY_NOTICES.md): an analog low-pass prototype with its
// cutoff at 1 rad/s (Butterworth, Chebyshev I and II, elliptic, Bessel normalized to −3 dB at 1), moved to the
// band (low, high, band-pass, band-stop) around the pre-warped edges, then the bilinear transform; zeros, poles and
// gain throughout, turned into second-order sections at the end (pairing each pole with its nearest zero). The
// minimum orders (buttord, cheb1ord, cheb2ord, ellipord) and their natural frequencies come from the same file.
// Frequencies are normalized to Nyquist (0..1).

use super::special::{csqrt, ellipf, ellipj, ellipk, ellipkm1, fminbound, inv, re, roots, secant};
use super::{Band, Zpk};
use std::cmp::Ordering;
use tfr::complex::C64;

/// An IIR family.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Iir {
    /// Maximally flat.
    Butterworth,
    /// Equiripple in the passband.
    Chebyshev1,
    /// Equiripple in the stopband.
    Chebyshev2,
    /// Equiripple in both: the steepest for an order.
    Elliptic,
    /// Maximally flat group delay (normalized to −3 dB at the edge).
    Bessel,
}

const EPSILON: f64 = 2e-16;

fn pow10m1(x: f64) -> f64 {
    (x * core::f64::consts::LN_10).exp_m1()
}

fn prod(v: &[C64]) -> C64 {
    v.iter().fold(re(1.0), |a, &b| a * b)
}

fn neg_prod(v: &[C64]) -> C64 {
    v.iter().fold(re(1.0), |a, &b| a * (-b))
}

/// The analog prototype of order n (rp: passband ripple, rs: stopband attenuation, in dB).
pub fn prototype(kind: Iir, n: usize, rp: f64, rs: f64) -> Zpk {
    let nf = n as f64;
    let ms = |n: usize| {
        (0..n)
            .map(|i| -(n as f64) + 1.0 + 2.0 * i as f64)
            .collect::<Vec<f64>>()
    };
    let pi = core::f64::consts::PI;
    if n == 0 {
        let k = match kind {
            Iir::Chebyshev1 | Iir::Elliptic => 10f64.powf(-rp / 20.0),
            _ => 1.0,
        };
        return Zpk {
            z: vec![],
            p: vec![],
            k,
        };
    }
    match kind {
        Iir::Butterworth => {
            let p = ms(n)
                .iter()
                .map(|m| -C64::cis(pi * m / (2.0 * nf)))
                .collect();
            Zpk {
                z: vec![],
                p,
                k: 1.0,
            }
        }
        Iir::Chebyshev1 => {
            let eps = (10f64.powf(0.1 * rp) - 1.0).sqrt();
            let mu = (1.0 / eps).asinh() / nf;
            // −sinh(μ + iθ) = −(sinh μ cos θ + i cosh μ sin θ)
            let p: Vec<C64> = ms(n)
                .iter()
                .map(|m| {
                    let th = pi * m / (2.0 * nf);
                    C64::new(-mu.sinh() * th.cos(), -mu.cosh() * th.sin())
                })
                .collect();
            let mut k = neg_prod(&p).re;
            if n.is_multiple_of(2) {
                k /= (1.0 + eps * eps).sqrt();
            }
            Zpk { z: vec![], p, k }
        }
        Iir::Chebyshev2 => {
            let de = 1.0 / (10f64.powf(0.1 * rs) - 1.0).sqrt();
            let mu = (1.0 / de).asinh() / nf;
            let mz: Vec<f64> = if n % 2 == 1 {
                (0..n)
                    .map(|i| -nf + 1.0 + 2.0 * i as f64)
                    .filter(|&m| m != 0.0)
                    .collect()
            } else {
                ms(n)
            };
            let z: Vec<C64> = mz
                .iter()
                .map(|m| C64::new(0.0, 1.0 / (m * pi / (2.0 * nf)).sin()))
                .collect();
            let p: Vec<C64> = ms(n)
                .iter()
                .map(|m| {
                    let th = pi * m / (2.0 * nf);
                    -inv(C64::new(mu.sinh() * th.cos(), mu.cosh() * th.sin()))
                })
                .collect();
            let k = (neg_prod(&p) / neg_prod(&z)).re;
            Zpk { z, p, k }
        }
        Iir::Elliptic => ellipap(n, rp, rs),
        Iir::Bessel => besselap_mag(n),
    }
}

fn ellipdeg(n: usize, m1: f64) -> f64 {
    let k1 = ellipk(m1);
    let k1p = ellipkm1(m1);
    let q1 = (-core::f64::consts::PI * k1p / k1).exp();
    let q = q1.powf(1.0 / n as f64);
    let num: f64 = (0..8).map(|m| q.powi(m * (m + 1))).sum();
    let den = 1.0 + 2.0 * (1..9).map(|m| q.powi(m * m)).sum::<f64>();
    16.0 * q * (num / den).powi(4)
}

fn ellipap(n: usize, rp: f64, rs: f64) -> Zpk {
    if n == 1 {
        let p = -(1.0 / pow10m1(0.1 * rp)).sqrt();
        return Zpk {
            z: vec![],
            p: vec![re(p)],
            k: -p,
        };
    }
    let nf = n as f64;
    let eps_sq = pow10m1(0.1 * rp);
    let eps = eps_sq.sqrt();
    let ck1_sq = eps_sq / pow10m1(0.1 * rs);
    let val0 = ellipk(ck1_sq);
    let m = ellipdeg(n, ck1_sq);
    let capk = ellipk(m);
    let js: Vec<f64> = (1 - n % 2..n).step_by(2).map(|j| j as f64).collect();
    let scd: Vec<(f64, f64, f64)> = js.iter().map(|j| ellipj(j * capk / nf, m)).collect();
    let mut z: Vec<C64> = scd
        .iter()
        .filter(|(s, _, _)| s.abs() > EPSILON)
        .map(|(s, _, _)| C64::new(0.0, 1.0 / (m.sqrt() * s)))
        .collect();
    let conj: Vec<C64> = z.iter().map(|v| v.conj()).collect();
    z.extend(conj);
    // sn(i·r | k1²) = i·sc(r | 1 − k1²): r = F(atan(1/ε) | 1 − k1²)
    let r = ellipf((1.0 / eps).atan(), 1.0 - ck1_sq);
    let v0 = capk * r / (nf * val0);
    let (sv, cv, dv) = ellipj(v0, 1.0 - m);
    let mut p: Vec<C64> = scd
        .iter()
        .map(|&(s, c, d)| {
            let den = 1.0 - (d * sv).powi(2);
            C64::new(-(c * d * sv * cv) / den, -(s * dv) / den)
        })
        .collect();
    if n % 2 == 1 {
        let norm = p.iter().map(|v| v.norm_sqr()).sum::<f64>().sqrt();
        let newp: Vec<C64> = p
            .iter()
            .filter(|v| v.im.abs() > EPSILON * norm)
            .map(|v| v.conj())
            .collect();
        p.extend(newp);
    } else {
        let conj: Vec<C64> = p.iter().map(|v| v.conj()).collect();
        p.extend(conj);
    }
    let mut k = (neg_prod(&p) / neg_prod(&z)).re;
    if n.is_multiple_of(2) {
        k /= (1.0 + eps_sq).sqrt();
    }
    Zpk { z, p, k }
}

/// Bessel, normalized to −3 dB at 1 rad/s (SciPy's norm='mag'): the poles are the inverses of the zeros of the Bessel
/// polynomial y_N, found from Campos & Calderón's starting points.
fn besselap_mag(n: usize) -> Zpk {
    let nf = n as f64;
    // y_N(x) = Σ (N + j)! / ((N − j)! j! 2^j) x^j
    let c: Vec<f64> = (0..=n)
        .map(|j| {
            let mut v = 1.0;
            for t in (n - j + 1)..=(n + j) {
                v *= t as f64;
            }
            for t in 1..=j {
                v /= t as f64 * 2.0;
            }
            v
        })
        .collect();
    let start = if n == 1 {
        vec![re(-1.0)]
    } else {
        let pv = |x: f64, c: &[f64]| {
            c.iter()
                .enumerate()
                .map(|(i, v)| v * x.powi(i as i32))
                .sum::<f64>()
        };
        let s = pv(nf, &[0.0, 0.0, 2.0, 0.0, -3.0, 1.0]);
        let b3 = pv(nf, &[16.0, -8.0]) / s;
        let b2 = pv(nf, &[-24.0, -12.0, 12.0]) / s;
        let b1 = pv(nf, &[8.0, 24.0, -12.0, -2.0]) / s;
        let b0 = pv(nf, &[0.0, -6.0, 0.0, 5.0, -1.0]) / s;
        let r = pv(nf, &[0.0, 0.0, 2.0, 1.0]);
        let a1 = pv(nf, &[-6.0, -6.0]) / r;
        let a2 = 6.0 / r;
        (1..=n)
            .map(|k| {
                let k = k as f64;
                C64::new(pv(k, &[0.0, a1, a2]), pv(k, &[b0, b1, b2, b3]))
            })
            .collect()
    };
    let x = roots(&c, Some(start));
    // symmetric: each with its mirror's conjugate
    let x: Vec<C64> = (0..n)
        .map(|i| (x[i] + x[n - 1 - i].conj()).scale(0.5))
        .collect();
    let mut p: Vec<C64> = x.iter().map(|&v| inv(v)).collect();
    let a_last = c[n]; // (2N)! / (N! 2^N), y_N's leading coefficient and θ_N's constant one
    let gain =
        |w: f64| (re(a_last) / p.iter().fold(re(1.0), |a, &pk| a * (C64::new(0.0, w) - pk))).abs();
    let norm = secant(|w| gain(w) - core::f64::consts::FRAC_1_SQRT_2, 1.5);
    p.iter_mut().for_each(|v| *v = v.scale(1.0 / norm));
    Zpk {
        z: vec![],
        p,
        k: norm.powi(-(n as i32)) * a_last,
    }
}

fn degree(z: &Zpk) -> usize {
    z.p.len() - z.z.len()
}

fn lp2lp(f: Zpk, wo: f64) -> Zpk {
    let d = degree(&f);
    Zpk {
        z: f.z.iter().map(|v| v.scale(wo)).collect(),
        p: f.p.iter().map(|v| v.scale(wo)).collect(),
        k: f.k * wo.powi(d as i32),
    }
}

fn lp2hp(f: Zpk, wo: f64) -> Zpk {
    let d = degree(&f);
    let mut z: Vec<C64> = f.z.iter().map(|&v| re(wo) / v).collect();
    z.extend(std::iter::repeat_n(C64::ZERO, d));
    let k = f.k * (neg_prod(&f.z) / neg_prod(&f.p)).re;
    Zpk {
        z,
        p: f.p.iter().map(|&v| re(wo) / v).collect(),
        k,
    }
}

fn split(v: &[C64], wo: f64) -> Vec<C64> {
    let w2 = re(wo * wo);
    let plus = v.iter().map(|&x| x + csqrt(x * x - w2));
    let minus = v.iter().map(|&x| x - csqrt(x * x - w2));
    plus.chain(minus).collect()
}

fn lp2bp(f: Zpk, wo: f64, bw: f64) -> Zpk {
    let d = degree(&f);
    let zl: Vec<C64> = f.z.iter().map(|v| v.scale(bw / 2.0)).collect();
    let pl: Vec<C64> = f.p.iter().map(|v| v.scale(bw / 2.0)).collect();
    let mut z = split(&zl, wo);
    z.extend(std::iter::repeat_n(C64::ZERO, d));
    Zpk {
        z,
        p: split(&pl, wo),
        k: f.k * bw.powi(d as i32),
    }
}

fn lp2bs(f: Zpk, wo: f64, bw: f64) -> Zpk {
    let d = degree(&f);
    let zh: Vec<C64> = f.z.iter().map(|&v| re(bw / 2.0) / v).collect();
    let ph: Vec<C64> = f.p.iter().map(|&v| re(bw / 2.0) / v).collect();
    let mut z = split(&zh, wo);
    z.extend(std::iter::repeat_n(C64::new(0.0, wo), d));
    z.extend(std::iter::repeat_n(C64::new(0.0, -wo), d));
    let k = f.k * (neg_prod(&f.z) / neg_prod(&f.p)).re;
    Zpk {
        z,
        p: split(&ph, wo),
        k,
    }
}

fn bilinear(f: Zpk, fs: f64) -> Zpk {
    let d = degree(&f);
    let fs2 = re(2.0 * fs);
    let mut z: Vec<C64> = f.z.iter().map(|&v| (fs2 + v) / (fs2 - v)).collect();
    z.extend(std::iter::repeat_n(re(-1.0), d));
    let p = f.p.iter().map(|&v| (fs2 + v) / (fs2 - v)).collect();
    let num = prod(&f.z.iter().map(|&v| fs2 - v).collect::<Vec<_>>());
    let den = prod(&f.p.iter().map(|&v| fs2 - v).collect::<Vec<_>>());
    Zpk {
        z,
        p,
        k: f.k * (num / den).re,
    }
}

/// A digital IIR filter of order n with critical frequencies wn (one, or two for the bands; normalized to Nyquist),
/// as scipy.signal.iirfilter(…, output='zpk').
pub fn iirfilter(kind: Iir, n: usize, band: Band, wn: &[f64], rp: f64, rs: f64) -> Zpk {
    let proto = prototype(kind, n, rp, rs);
    let fs = 2.0;
    let warped: Vec<f64> = wn
        .iter()
        .map(|w| 2.0 * fs * (core::f64::consts::PI * w / fs).tan())
        .collect();
    let analog = match band {
        Band::Lowpass => lp2lp(proto, warped[0]),
        Band::Highpass => lp2hp(proto, warped[0]),
        Band::Bandpass | Band::Bandstop => {
            let (bw, wo) = (warped[1] - warped[0], (warped[0] * warped[1]).sqrt());
            if band == Band::Bandpass {
                lp2bp(proto, wo, bw)
            } else {
                lp2bs(proto, wo, bw)
            }
        }
    };
    bilinear(analog, fs)
}

/// The coefficients of Π (x − rᵢ), highest power first (real parts: the roots come in conjugate pairs).
pub fn poly(r: &[C64]) -> Vec<f64> {
    let mut c = vec![re(1.0)];
    for &root in r {
        let mut next = vec![C64::ZERO; c.len() + 1];
        for (i, &v) in c.iter().enumerate() {
            next[i] += v;
            next[i + 1] = next[i + 1] - v * root;
        }
        c = next;
    }
    c.into_iter().map(|v| v.re).collect()
}

/// b, a of the transfer function (powers of z⁻¹).
pub fn zpk2tf(f: &Zpk) -> (Vec<f64>, Vec<f64>) {
    (
        poly(&f.z).into_iter().map(|v| v * f.k).collect(),
        poly(&f.p),
    )
}

/// SciPy's _cplxreal: the complex values of each conjugate pair (positive imaginary part, averaged with its
/// conjugate), then the real ones; sorted by real part then |imaginary part|.
fn cplxreal(z: &[C64]) -> Vec<C64> {
    let tol = 100.0 * f64::EPSILON;
    let mut z = z.to_vec();
    z.sort_by(|a, b| {
        (a.re, a.im.abs())
            .partial_cmp(&(b.re, b.im.abs()))
            .unwrap_or(Ordering::Equal)
    });
    let (real, cplx): (Vec<C64>, Vec<C64>) =
        z.into_iter().partition(|v| v.im.abs() <= tol * v.abs());
    let mut zp: Vec<C64> = cplx.iter().copied().filter(|v| v.im > 0.0).collect();
    let mut zn: Vec<C64> = cplx.iter().copied().filter(|v| v.im < 0.0).collect();
    // runs of (nearly) the same real part, sorted by |imaginary part|
    let mut i = 0;
    while i < zp.len() {
        let mut j = i + 1;
        while j < zp.len() && zp[j].re - zp[j - 1].re <= tol * zp[j - 1].abs() {
            j += 1;
        }
        zp[i..j].sort_by(|a, b| {
            a.im.abs()
                .partial_cmp(&b.im.abs())
                .unwrap_or(Ordering::Equal)
        });
        let end = j.min(zn.len());
        zn[i..end].sort_by(|a, b| {
            a.im.abs()
                .partial_cmp(&b.im.abs())
                .unwrap_or(Ordering::Equal)
        });
        i = j;
    }
    let mut out: Vec<C64> = zp
        .iter()
        .zip(&zn)
        .map(|(a, b)| (*a + b.conj()).scale(0.5))
        .collect();
    out.extend(real.into_iter().map(|v| re(v.re)));
    out
}

fn is_real(v: C64) -> bool {
    v.im == 0.0
}

/// SciPy's _nearest_real_complex_idx: the index of the element of `from` nearest `to` (among the real ones, the
/// complex ones, or all).
fn nearest(from: &[C64], to: C64, which: Option<bool>) -> usize {
    let mut order: Vec<usize> = (0..from.len()).collect();
    order.sort_by(|&a, &b| {
        (from[a] - to)
            .abs()
            .partial_cmp(&(from[b] - to).abs())
            .unwrap_or(Ordering::Equal)
    });
    match which {
        None => order[0],
        // none of that kind (rounding made a pair real): the nearest of all
        Some(real) => order
            .iter()
            .copied()
            .find(|&i| is_real(from[i]) == real)
            .unwrap_or(order[0]),
    }
}

fn section(z: &[C64], p: &[C64]) -> [f64; 6] {
    let (b, a) = (poly(z), poly(p));
    let mut s = [0.0; 6];
    s[3 - b.len()..3].copy_from_slice(&b);
    s[6 - a.len()..6].copy_from_slice(&a);
    s
}

/// Second-order sections from zeros, poles and gain, as scipy.signal.zpk2sos(pairing='nearest'): the poles nearest
/// the unit circle last, each pole pair with its nearest zeros, the gain in the first section.
pub fn zpk2sos(f: &Zpk) -> Vec<[f64; 6]> {
    let (mut z, mut p) = (f.z.clone(), f.p.clone());
    if z.is_empty() && p.is_empty() {
        return vec![[f.k, 0.0, 0.0, 1.0, 0.0, 0.0]];
    }
    p.extend(std::iter::repeat_n(
        C64::ZERO,
        z.len().saturating_sub(p.len()),
    ));
    z.extend(std::iter::repeat_n(
        C64::ZERO,
        p.len().saturating_sub(z.len()),
    ));
    let sections = p.len().div_ceil(2);
    if p.len() % 2 == 1 {
        p.push(C64::ZERO);
        z.push(C64::ZERO);
    }
    let mut z = cplxreal(&z);
    let mut p = cplxreal(&p);
    let worst = |p: &[C64]| {
        let mut best = 0;
        for i in 1..p.len() {
            if (1.0 - p[i].abs()).abs() < (1.0 - p[best].abs()).abs() {
                best = i;
            }
        }
        best
    };
    let mut sos = vec![[0.0; 6]; sections];
    for si in (0..sections).rev() {
        let p1 = p.remove(worst(&p));
        let reals_left = p.iter().filter(|v| is_real(**v)).count();
        if is_real(p1) && reals_left == 0 {
            let zi = nearest(&z, p1, Some(true));
            let z1 = z.remove(zi);
            sos[si] = section(&[z1, C64::ZERO], &[p1, C64::ZERO]);
        } else if p.len() + 1 == z.len()
            && !is_real(p1)
            && reals_left == 1
            && z.iter().filter(|v| is_real(**v)).count() == 1
        {
            let zi = nearest(&z, p1, Some(false));
            let z1 = z.remove(zi);
            sos[si] = section(&[z1, z1.conj()], &[p1, p1.conj()]);
        } else {
            let p2 = if is_real(p1) {
                let idx: Vec<usize> = (0..p.len()).filter(|&i| is_real(p[i])).collect();
                let reals: Vec<C64> = idx.iter().map(|&i| p[i]).collect();
                p.remove(idx[worst(&reals)])
            } else {
                p1.conj()
            };
            if z.is_empty() {
                sos[si] = section(&[], &[p1, p2]);
            } else {
                let zi = nearest(&z, p1, None);
                let z1 = z.remove(zi);
                if !is_real(z1) {
                    sos[si] = section(&[z1, z1.conj()], &[p1, p2]);
                } else if !z.is_empty() {
                    let zj = nearest(&z, p1, Some(true));
                    let z2 = z.remove(zj);
                    sos[si] = section(&[z1, z2], &[p1, p2]);
                } else {
                    sos[si] = section(&[z1], &[p1, p2]);
                }
            }
        }
    }
    for v in &mut sos[0][..3] {
        *v *= f.k;
    }
    sos
}

// ---- minimum orders ----

fn band_kind(band: Band) -> u8 {
    match band {
        Band::Lowpass => 1,
        Band::Highpass => 2,
        Band::Bandstop => 3,
        Band::Bandpass => 4,
    }
}

/// SciPy's band_stop_obj: the order a band-stop needs with passband edge `ind` moved to wp.
fn band_stop_obj(
    wp: f64,
    ind: usize,
    passb: [f64; 2],
    stopb: [f64; 2],
    gpass: f64,
    gstop: f64,
    kind: Iir,
) -> f64 {
    let mut pc = passb;
    pc[ind] = wp;
    let nat = stopb
        .iter()
        .map(|s| (s * (pc[0] - pc[1]) / (s * s - pc[0] * pc[1])).abs())
        .fold(f64::INFINITY, f64::min);
    let (gs, gp) = (10f64.powf(0.1 * gstop.abs()), 10f64.powf(0.1 * gpass.abs()));
    match kind {
        Iir::Butterworth | Iir::Bessel => ((gs - 1.0) / (gp - 1.0)).log10() / (2.0 * nat.log10()),
        Iir::Chebyshev1 | Iir::Chebyshev2 => ((gs - 1.0) / (gp - 1.0)).sqrt().acosh() / nat.acosh(),
        Iir::Elliptic => {
            let arg1 = ((gp - 1.0) / (gs - 1.0)).sqrt();
            let arg0 = 1.0 / nat;
            ellipk(arg0 * arg0) * ellipk(1.0 - arg1 * arg1)
                / (ellipk(1.0 - arg0 * arg0) * ellipk(arg1 * arg1))
        }
    }
}

/// The pre-warped passband edges (moved by the band-stop optimization) and the natural frequency ratio.
fn natural_ratio(
    band: Band,
    passb: &[f64],
    stopb: &[f64],
    gpass: f64,
    gstop: f64,
    kind: Iir,
) -> (f64, Vec<f64>) {
    let mut passb = passb.to_vec();
    let nat: Vec<f64> = match band_kind(band) {
        1 => vec![stopb[0] / passb[0]],
        2 => vec![passb[0] / stopb[0]],
        3 => {
            let (pb, sb) = ([passb[0], passb[1]], [stopb[0], stopb[1]]);
            let wp0 = fminbound(
                |w| band_stop_obj(w, 0, pb, sb, gpass, gstop, kind),
                pb[0],
                sb[0] - 1e-12,
            );
            let wp1 = fminbound(
                |w| band_stop_obj(w, 1, pb, sb, gpass, gstop, kind),
                sb[1] + 1e-12,
                pb[1],
            );
            passb = vec![wp0, wp1];
            stopb
                .iter()
                .map(|s| s * (passb[0] - passb[1]) / (s * s - passb[0] * passb[1]))
                .collect()
        }
        _ => stopb
            .iter()
            .map(|s| (s * s - passb[0] * passb[1]) / (s * (passb[0] - passb[1])))
            .collect(),
    };
    (
        nat.iter().map(|v| v.abs()).fold(f64::INFINITY, f64::min),
        passb,
    )
}

fn prewarp(w: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|v| (core::f64::consts::PI * v / 2.0).tan())
        .collect()
}

fn unwarp(w: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|v| v.atan() * 2.0 / core::f64::consts::PI)
        .collect()
}

/// The minimum order meeting the template (passband edges wp, stopband edges ws, normalized to Nyquist; at most
/// gpass dB lost in the passband, at least gstop dB in the stopband) and its critical frequencies, as SciPy's
/// buttord, cheb1ord, cheb2ord and ellipord. Bessel has no such formula: None.
pub fn min_order(
    kind: Iir,
    band: Band,
    wp: &[f64],
    ws: &[f64],
    gpass: f64,
    gstop: f64,
) -> Option<(usize, Vec<f64>)> {
    let (passb, stopb) = (prewarp(wp), prewarp(ws));
    let (nat, passb) = natural_ratio(band, &passb, &stopb, gpass, gstop, kind);
    let (gs, gp) = (10f64.powf(0.1 * gstop.abs()), 10f64.powf(0.1 * gpass.abs()));
    let n = match kind {
        Iir::Bessel => return None,
        Iir::Butterworth => (((gs - 1.0) / (gp - 1.0)).log10() / (2.0 * nat.log10())).ceil(),
        Iir::Chebyshev1 | Iir::Chebyshev2 => {
            (((gs - 1.0) / (gp - 1.0)).sqrt().acosh() / nat.acosh()).ceil()
        }
        Iir::Elliptic => {
            let arg1_sq = pow10m1(0.1 * gpass) / pow10m1(0.1 * gstop);
            let arg0 = 1.0 / nat;
            (ellipk(arg0 * arg0) * ellipkm1(arg1_sq) / (ellipkm1(arg0 * arg0) * ellipk(arg1_sq)))
                .ceil()
        }
    };
    let n = (n.max(1.0)) as usize;
    Some((n, critical(kind, band, n, &passb, gpass, gstop)))
}

/// The critical frequencies of an order-n filter whose passband edges (pre-warped) lose gpass dB (Chebyshev II:
/// whose stopband starts where gstop is reached), as the second half of SciPy's *ord functions.
fn critical(kind: Iir, band: Band, n: usize, passb: &[f64], gpass: f64, gstop: f64) -> Vec<f64> {
    let (gs, gp) = (10f64.powf(0.1 * gstop.abs()), 10f64.powf(0.1 * gpass.abs()));
    let nf = n as f64;
    let wn = match kind {
        Iir::Butterworth => {
            let w0 = (gp - 1.0).powf(-1.0 / (2.0 * nf));
            match band_kind(band) {
                1 => vec![w0 * passb[0]],
                2 => vec![passb[0] / w0],
                3 => {
                    let d = passb[1] - passb[0];
                    let discr = (d * d + 4.0 * w0 * w0 * passb[0] * passb[1]).sqrt();
                    let mut v = vec![
                        ((d + discr) / (2.0 * w0)).abs(),
                        ((d - discr) / (2.0 * w0)).abs(),
                    ];
                    v.sort_by(f64::total_cmp);
                    v
                }
                _ => {
                    let d = passb[1] - passb[0];
                    let mut v: Vec<f64> = [-w0, w0]
                        .iter()
                        .map(|w| {
                            (-w * d / 2.0 + (w * w / 4.0 * d * d + passb[0] * passb[1]).sqrt())
                                .abs()
                        })
                        .collect();
                    v.sort_by(f64::total_cmp);
                    v
                }
            }
        }
        Iir::Chebyshev2 => {
            let v = ((gs - 1.0) / (gp - 1.0)).sqrt().acosh();
            let nf_ = 1.0 / (v / nf).cosh();
            match band_kind(band) {
                1 => vec![passb[0] / nf_],
                2 => vec![passb[0] * nf_],
                3 => {
                    let n0 = nf_ / 2.0 * (passb[0] - passb[1])
                        + (nf_ * nf_ * (passb[1] - passb[0]).powi(2) / 4.0 + passb[1] * passb[0])
                            .sqrt();
                    vec![n0, passb[1] * passb[0] / n0]
                }
                _ => {
                    let n0 = 1.0 / (2.0 * nf_) * (passb[0] - passb[1])
                        + ((passb[1] - passb[0]).powi(2) / (4.0 * nf_ * nf_) + passb[1] * passb[0])
                            .sqrt();
                    vec![n0, passb[0] * passb[1] / n0]
                }
            }
        }
        _ => passb.to_vec(),
    };
    unwarp(&wn)
}

/// The critical frequencies of an order-n filter on the template (pre-warping the edges here; no band-stop
/// optimization, the passband edges stay where they are). Bessel: the edges themselves (its −3 dB points).
pub fn critical_for_order(
    kind: Iir,
    band: Band,
    n: usize,
    wp: &[f64],
    gpass: f64,
    gstop: f64,
) -> Vec<f64> {
    if kind == Iir::Bessel {
        return wp.to_vec();
    }
    critical(kind, band, n, &prewarp(wp), gpass, gstop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(sos: &[[f64; 6]], w: f64) -> f64 {
        let z = C64::cis(-core::f64::consts::PI * w);
        let z2 = z * z;
        sos.iter()
            .map(|s| {
                let b = re(s[0]) + z.scale(s[1]) + z2.scale(s[2]);
                let a = re(s[3]) + z.scale(s[4]) + z2.scale(s[5]);
                (b / a).abs()
            })
            .product()
    }

    #[test]
    fn every_family_meets_its_template() {
        let db = |g: f64| 20.0 * g.log10();
        for kind in [
            Iir::Butterworth,
            Iir::Chebyshev1,
            Iir::Chebyshev2,
            Iir::Elliptic,
        ] {
            for (band, wp, ws) in [
                (Band::Lowpass, vec![0.2], vec![0.3]),
                (Band::Highpass, vec![0.3], vec![0.2]),
                (Band::Bandpass, vec![0.2, 0.5], vec![0.1, 0.6]),
                (Band::Bandstop, vec![0.1, 0.6], vec![0.2, 0.5]),
            ] {
                let (n, wn) = min_order(kind, band, &wp, &ws, 1.0, 40.0).unwrap();
                let sos = zpk2sos(&iirfilter(kind, n, band, &wn, 1.0, 40.0));
                for &w in &wp {
                    assert!(
                        db(gain_at(&sos, w)) > -1.0 - 1e-6,
                        "{kind:?} {band:?} n={n}: pass {}",
                        db(gain_at(&sos, w))
                    );
                }
                for &w in &ws {
                    assert!(
                        db(gain_at(&sos, w)) < -40.0 + 1e-6,
                        "{kind:?} {band:?} n={n}: stop {}",
                        db(gain_at(&sos, w))
                    );
                }
            }
        }
        // Bessel: −3 dB at its edge
        for n in [1, 2, 5, 10] {
            let sos = zpk2sos(&iirfilter(Iir::Bessel, n, Band::Lowpass, &[0.25], 0.0, 0.0));
            assert!(
                (db(gain_at(&sos, 0.25)) + 3.0103).abs() < 1e-3,
                "Bessel {n}: {}",
                db(gain_at(&sos, 0.25))
            );
        }
    }
}
