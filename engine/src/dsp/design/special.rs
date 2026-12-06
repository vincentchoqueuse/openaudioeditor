// special.rs — the numerical pieces filter design needs: complete and incomplete elliptic integrals and the Jacobi
// elliptic functions (elliptic filters), polynomial roots (Bessel prototypes, FIR zeros), the modified Bessel
// function I0 (Kaiser window), SciPy's bounded Brent minimizer (the band-stop order) and its secant method (Bessel
// magnitude normalization), so that the designs agree with scipy.signal's.

use tfr::complex::C64;

pub(crate) fn csqrt(z: C64) -> C64 {
    let r = z.abs();
    if r == 0.0 {
        return C64::ZERO;
    }
    let re = ((r + z.re) / 2.0).sqrt();
    let im = ((r - z.re) / 2.0).sqrt();
    C64::new(re, if z.im < 0.0 { -im } else { im })
}

pub(crate) fn inv(z: C64) -> C64 {
    C64::new(1.0, 0.0) / z
}

pub(crate) fn re(x: f64) -> C64 {
    C64::new(x, 0.0)
}

/// The arithmetic-geometric mean.
fn agm(mut a: f64, mut b: f64) -> f64 {
    for _ in 0..64 {
        if (a - b).abs() <= 1e-16 * a {
            break;
        }
        (a, b) = (0.5 * (a + b), (a * b).sqrt());
    }
    a
}

/// K(m), the complete elliptic integral of the first kind (parameter m = k²).
pub fn ellipk(m: f64) -> f64 {
    core::f64::consts::FRAC_PI_2 / agm(1.0, (1.0 - m).sqrt())
}

/// K(1 − p), precise for small p.
pub fn ellipkm1(p: f64) -> f64 {
    core::f64::consts::FRAC_PI_2 / agm(1.0, p.sqrt())
}

/// Carlson's symmetric integral R_F(x, y, z).
fn carlson_rf(mut x: f64, mut y: f64, mut z: f64) -> f64 {
    for _ in 0..100 {
        let l = (x * y).sqrt() + (x * z).sqrt() + (y * z).sqrt();
        x = 0.25 * (x + l);
        y = 0.25 * (y + l);
        z = 0.25 * (z + l);
        let mean = (x + y + z) / 3.0;
        let dev = ((mean - x).abs())
            .max((mean - y).abs())
            .max((mean - z).abs());
        if dev < 1e-12 * mean {
            break;
        }
    }
    let mean = (x + y + z) / 3.0;
    let (dx, dy, dz) = (1.0 - x / mean, 1.0 - y / mean, 1.0 - z / mean);
    let (e2, e3) = (dx * dy - dz * dz, dx * dy * dz);
    (1.0 - e2 / 10.0 + e3 / 14.0 + e2 * e2 / 24.0 - 3.0 * e2 * e3 / 44.0) / mean.sqrt()
}

/// F(φ | m), the incomplete elliptic integral of the first kind, for |φ| ≤ π/2.
pub fn ellipf(phi: f64, m: f64) -> f64 {
    let (s, c) = phi.sin_cos();
    s * carlson_rf(c * c, 1.0 - m * s * s, 1.0)
}

/// The Jacobi elliptic functions sn, cn, dn of u for 0 ≤ m ≤ 1 (the AGM method, as Cephes' `ellpj`).
pub fn ellipj(u: f64, m: f64) -> (f64, f64, f64) {
    if m < 1e-9 {
        let (t, b) = u.sin_cos();
        let ai = 0.25 * m * (u - t * b);
        return (t - ai * b, b + ai * t, 1.0 - 0.5 * m * t * t);
    }
    if m >= 0.9999999999 {
        let ai = 0.25 * (1.0 - m);
        let b = u.cosh();
        let t = u.tanh();
        let phi = 1.0 / b;
        let twon = b * u.sinh();
        let sn = t + ai * (twon - u) / (b * b);
        let ai = ai * t * phi;
        return (sn, phi - ai * (twon - u), phi + ai * (twon + u));
    }
    let (mut a, mut c) = ([0.0f64; 10], [0.0f64; 10]);
    a[0] = 1.0;
    c[0] = m.sqrt();
    let mut b = (1.0 - m).sqrt();
    let mut twon = 1.0;
    let mut i = 0;
    while (c[i] / a[i]).abs() > f64::EPSILON / 2.0 && i < 8 {
        let ai = a[i];
        i += 1;
        c[i] = 0.5 * (ai - b);
        let t = (ai * b).sqrt();
        a[i] = 0.5 * (ai + b);
        b = t;
        twon *= 2.0;
    }
    let mut phi = twon * a[i] * u;
    let mut prev = phi;
    while i > 0 {
        let t = c[i] * phi.sin() / a[i];
        prev = phi;
        phi = 0.5 * (t.asin() + phi);
        i -= 1;
    }
    let (sn, cn) = phi.sin_cos();
    (sn, cn, cn / (phi - prev).cos())
}

/// The roots of the polynomial c[0] + c[1] x + … + c[n] xⁿ (Aberth-Ehrlich iterations from the given starts, or
/// from points on a circle).
pub fn roots(c: &[f64], start: Option<Vec<C64>>) -> Vec<C64> {
    let mut c = c.to_vec();
    while c.len() > 1 && *c.last().unwrap() == 0.0 {
        c.pop();
    }
    // zeros at the origin
    let lead = c.iter().position(|&v| v != 0.0).unwrap_or(0);
    let c = &c[lead..];
    let n = c.len().saturating_sub(1);
    let mut out = vec![C64::ZERO; lead];
    if n == 0 {
        return out;
    }
    let eval = |x: C64| {
        let (mut p, mut d) = (re(c[n]), C64::ZERO);
        for k in (0..n).rev() {
            d = d * x + p;
            p = p * x + re(c[k]);
        }
        (p, d)
    };
    let mut x = start.unwrap_or_else(|| {
        // a circle of the roots' geometric mean radius, slightly turned so no start is real
        let r = (c[0].abs() / c[n].abs()).powf(1.0 / n as f64).max(1e-3);
        (0..n)
            .map(|k| {
                C64::cis(2.0 * core::f64::consts::PI * (k as f64 + 0.25) / n as f64 + 0.4).scale(r)
            })
            .collect()
    });
    for _ in 0..500 {
        let mut worst = 0.0f64;
        for k in 0..n {
            let (p, d) = eval(x[k]);
            if p.abs() == 0.0 {
                continue;
            }
            let ratio = p / d;
            let mut sum = C64::ZERO;
            for j in 0..n {
                if j != k {
                    sum += inv(x[k] - x[j]);
                }
            }
            let step = ratio / (re(1.0) - ratio * sum);
            x[k] = x[k] - step;
            worst = worst.max(step.abs() / x[k].abs().max(1e-300));
        }
        if worst < 1e-15 {
            break;
        }
    }
    out.extend(x);
    out
}

/// I0, the modified Bessel function of the first kind, order 0 (its series).
pub fn i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, 0.25 * x * x);
    for k in 1..500 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < 1e-17 * sum {
            break;
        }
    }
    sum
}

/// SciPy's `fminbound` (bounded Brent, xatol 1e-5, 500 evaluations): the minimum of f on [x1, x2].
pub fn fminbound(f: impl Fn(f64) -> f64, x1: f64, x2: f64) -> f64 {
    let xatol = 1e-5;
    let sqrt_eps = 2.2e-16f64.sqrt();
    let golden = 0.5 * (3.0 - 5f64.sqrt());
    let (mut a, mut b) = (x1, x2);
    let mut fulc = a + golden * (b - a);
    let (mut nfc, mut xf) = (fulc, fulc);
    let (mut rat, mut e) = (0.0f64, 0.0f64);
    let mut fx = f(xf);
    let mut num = 1;
    let (mut ffulc, mut fnfc) = (fx, fx);
    let mut xm = 0.5 * (a + b);
    let mut tol1 = sqrt_eps * xf.abs() + xatol / 3.0;
    let mut tol2 = 2.0 * tol1;
    let sign = |v: f64| {
        if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            0.0
        }
    };
    while (xf - xm).abs() > tol2 - 0.5 * (b - a) {
        let mut use_golden = true;
        if e.abs() > tol1 {
            use_golden = false;
            let mut r = (xf - nfc) * (fx - ffulc);
            let mut q = (xf - fulc) * (fx - fnfc);
            let mut p = (xf - fulc) * q - (xf - nfc) * r;
            q = 2.0 * (q - r);
            if q > 0.0 {
                p = -p;
            }
            q = q.abs();
            r = e;
            e = rat;
            if p.abs() < (0.5 * q * r).abs() && p > q * (a - xf) && p < q * (b - xf) {
                rat = p / q;
                let x = xf + rat;
                if (x - a) < tol2 || (b - x) < tol2 {
                    let si = sign(xm - xf) + if xm - xf == 0.0 { 1.0 } else { 0.0 };
                    rat = tol1 * si;
                }
            } else {
                use_golden = true;
            }
        }
        if use_golden {
            e = if xf >= xm { a - xf } else { b - xf };
            rat = golden * e;
        }
        let si = sign(rat) + if rat == 0.0 { 1.0 } else { 0.0 };
        let x = xf + si * rat.abs().max(tol1);
        let fu = f(x);
        num += 1;
        if fu <= fx {
            if x >= xf {
                a = xf;
            } else {
                b = xf;
            }
            (fulc, ffulc) = (nfc, fnfc);
            (nfc, fnfc) = (xf, fx);
            (xf, fx) = (x, fu);
        } else {
            if x < xf {
                a = x;
            } else {
                b = x;
            }
            if fu <= fnfc || nfc == xf {
                (fulc, ffulc) = (nfc, fnfc);
                (nfc, fnfc) = (x, fu);
            } else if fu <= ffulc || fulc == xf || fulc == nfc {
                (fulc, ffulc) = (x, fu);
            }
        }
        xm = 0.5 * (a + b);
        tol1 = sqrt_eps * xf.abs() + xatol / 3.0;
        tol2 = 2.0 * tol1;
        if num >= 500 {
            break;
        }
    }
    xf
}

/// SciPy's `newton` without a derivative (the secant method, tol 1.48e-8): a root of f near x0.
pub fn secant(f: impl Fn(f64) -> f64, x0: f64) -> f64 {
    let tol = 1.48e-8;
    let mut p0 = x0;
    let mut p1 = x0 * (1.0 + 1e-4) + if x0 >= 0.0 { 1e-4 } else { -1e-4 };
    let (mut q0, mut q1) = (f(p0), f(p1));
    if q1.abs() < q0.abs() {
        (p0, p1, q0, q1) = (p1, p0, q1, q0);
    }
    for _ in 0..50 {
        if q1 == q0 {
            return 0.5 * (p1 + p0);
        }
        let p = if q1.abs() > q0.abs() {
            (-q0 / q1 * p1 + p0) / (1.0 - q0 / q1)
        } else {
            (-q1 / q0 * p0 + p1) / (1.0 - q1 / q0)
        };
        if (p - p1).abs() <= tol {
            return p;
        }
        (p0, q0) = (p1, q1);
        p1 = p;
        q1 = f(p1);
    }
    p1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elliptic_pieces() {
        // K(0.5) = 1.8540746773013719, F(π/2 | m) = K(m), sn² + cn² = 1, dn² + m sn² = 1, sn(K) = 1
        assert!((ellipk(0.5) - 1.854_074_677_301_371_9).abs() < 1e-14);
        assert!((ellipkm1(0.5) - ellipk(0.5)).abs() < 1e-14);
        assert!((ellipf(core::f64::consts::FRAC_PI_2, 0.7) - ellipk(0.7)).abs() < 1e-12);
        for &m in &[0.0, 0.1, 0.5, 0.9, 0.999] {
            for &u in &[0.1, 0.7, 1.3] {
                let (s, c, d) = ellipj(u, m);
                assert!(
                    (s * s + c * c - 1.0).abs() < 1e-14 && (d * d + m * s * s - 1.0).abs() < 1e-14
                );
            }
            assert!((ellipj(ellipk(m), m).0 - 1.0).abs() < 1e-12, "{m}");
        }
    }

    #[test]
    fn roots_of_a_known_polynomial() {
        // (x − 1)(x + 2)(x² + 1) = x⁴ + x³ − x² + x − 2
        let mut r = roots(&[-2.0, 1.0, -1.0, 1.0, 1.0], None);
        let key = |v: &C64| ((v.re * 1e9).round(), (v.im * 1e9).round());
        r.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap());
        let want = [
            C64::new(-2.0, 0.0),
            C64::new(0.0, -1.0),
            C64::new(0.0, 1.0),
            C64::new(1.0, 0.0),
        ];
        for (a, b) in r.iter().zip(want) {
            assert!((*a - b).abs() < 1e-13, "{a:?} vs {b:?}");
        }
        assert!((i0(0.0) - 1.0).abs() < 1e-16 && (i0(5.0) - 27.239_871_823_604_442).abs() < 1e-12);
        assert!((fminbound(|x| (x - 0.3).powi(2), 0.0, 1.0) - 0.3).abs() < 1e-5);
        assert!((secant(|x| x * x - 2.0, 1.5) - 2f64.sqrt()).abs() < 1e-8);
    }
}
