// fir.rs — linear-phase FIR design (odd lengths: type I, symmetric, any response): the window method with a Kaiser
// window and its length from the attenuation (scipy.signal.kaiserord / firwin), least squares (scipy.signal.firls),
// and Parks-McClellan equiripple, written from the exchange algorithm (Parks & McClellan 1972; McClellan, Parks &
// Rabiner 1973) on a dense grid with barycentric interpolation, with Herrmann, Rabiner & Chan's length estimate.
// Frequencies are normalized to Nyquist (0..1).

use super::special::i0;

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        let px = core::f64::consts::PI * x;
        px.sin() / px
    }
}

/// Kaiser's β for an attenuation of `a` dB.
pub fn kaiser_beta(a: f64) -> f64 {
    if a > 50.0 {
        0.1102 * (a - 8.7)
    } else if a > 21.0 {
        0.5842 * (a - 21.0).powf(0.4) + 0.07886 * (a - 21.0)
    } else {
        0.0
    }
}

/// Kaiser's length and β for `ripple` dB of attenuation over a transition `width` (normalized to Nyquist).
pub fn kaiserord(ripple: f64, width: f64) -> (usize, f64) {
    let a = ripple.abs();
    let n = (a - 7.95) / 2.285 / (core::f64::consts::PI * width) + 1.0;
    (n.ceil().max(1.0) as usize, kaiser_beta(a))
}

/// The symmetric Kaiser window of n points.
pub fn kaiser(n: usize, beta: f64) -> Vec<f64> {
    if n == 1 {
        return vec![1.0];
    }
    let den = i0(beta);
    (0..n)
        .map(|i| {
            let r = 2.0 * i as f64 / (n - 1) as f64 - 1.0;
            i0(beta * (1.0 - r * r).max(0.0).sqrt()) / den
        })
        .collect()
}

/// The window method (scipy.signal.firwin with a Kaiser window): `cutoff` frequencies, the band from 0 passing or
/// not; scaled to unit gain at the centre of the first passband.
pub fn firwin(numtaps: usize, cutoff: &[f64], beta: f64, pass_zero: bool) -> Vec<f64> {
    let pass_nyquist = (cutoff.len() % 2 == 1) ^ pass_zero;
    let mut edges = Vec::new();
    if pass_zero {
        edges.push(0.0);
    }
    edges.extend_from_slice(cutoff);
    if pass_nyquist {
        edges.push(1.0);
    }
    let alpha = 0.5 * (numtaps as f64 - 1.0);
    let m: Vec<f64> = (0..numtaps).map(|i| i as f64 - alpha).collect();
    let win = kaiser(numtaps, beta);
    let mut h: Vec<f64> = m
        .iter()
        .zip(&win)
        .map(|(&m, w)| {
            edges
                .chunks(2)
                .map(|b| b[1] * sinc(b[1] * m) - b[0] * sinc(b[0] * m))
                .sum::<f64>()
                * w
        })
        .collect();
    let (left, right) = (edges[0], edges[1]);
    let f = if left == 0.0 {
        0.0
    } else if right == 1.0 {
        1.0
    } else {
        0.5 * (left + right)
    };
    let s: f64 = h
        .iter()
        .zip(&m)
        .map(|(h, m)| h * (core::f64::consts::PI * m * f).cos())
        .sum();
    h.iter_mut().for_each(|v| *v /= s);
    h
}

/// Solves the symmetric positive definite system q·x = b (Cholesky; Gaussian elimination when it is not).
fn solve(mut q: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    // Gaussian elimination with partial pivoting: robust for the ill-conditioned least-squares matrices
    for col in 0..n {
        let piv = (col..n)
            .max_by(|&i, &j| q[i][col].abs().total_cmp(&q[j][col].abs()))
            .unwrap();
        q.swap(col, piv);
        b.swap(col, piv);
        let d = q[col][col];
        if d == 0.0 {
            continue;
        }
        let (top, rest) = q.split_at_mut(col + 1);
        let pivot = &top[col];
        for (r, row) in rest.iter_mut().enumerate() {
            let f = row[col] / d;
            if f != 0.0 {
                row[col..]
                    .iter_mut()
                    .zip(&pivot[col..])
                    .for_each(|(v, p)| *v -= f * p);
                b[col + 1 + r] -= f * b[col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| q[i][k] * x[k]).sum();
        x[i] = if q[i][i] != 0.0 {
            (b[i] - s) / q[i][i]
        } else {
            0.0
        };
    }
    x
}

/// Least squares (scipy.signal.firls): `bands` as pairs of edges, `desired` the gains at those edges, `weight` one
/// per band; odd numtaps.
pub fn firls(numtaps: usize, bands: &[f64], desired: &[f64], weight: &[f64]) -> Vec<f64> {
    let m_half = (numtaps - 1) / 2;
    let nb = bands.len() / 2;
    let q: Vec<f64> = (0..numtaps)
        .map(|n| {
            let n = n as f64;
            (0..nb)
                .map(|i| {
                    let (lo, hi) = (bands[2 * i], bands[2 * i + 1]);
                    (sinc(hi * n) * hi - sinc(lo * n) * lo) * weight[i]
                })
                .sum()
        })
        .collect();
    let mat: Vec<Vec<f64>> = (0..=m_half)
        .map(|i| (0..=m_half).map(|j| q[i.abs_diff(j)] + q[i + j]).collect())
        .collect();
    let b: Vec<f64> = (0..=m_half)
        .map(|n| {
            let nf = n as f64;
            (0..nb)
                .map(|i| {
                    let (lo, hi) = (bands[2 * i], bands[2 * i + 1]);
                    let (d0, d1) = (desired[2 * i], desired[2 * i + 1]);
                    let m = (d1 - d0) / (hi - lo);
                    let c = d0 - lo * m;
                    let term = |f: f64| {
                        let mut v = f * (m * f + c) * sinc(f * nf);
                        if n == 0 {
                            v -= m * f * f / 2.0;
                        } else {
                            v += m * (nf * core::f64::consts::PI * f).cos()
                                / (core::f64::consts::PI * nf).powi(2);
                        }
                        v
                    };
                    (term(hi) - term(lo)) * weight[i]
                })
                .sum()
        })
        .collect();
    let a = solve(mat, b);
    let mut h: Vec<f64> = a[1..].iter().rev().copied().collect();
    h.push(2.0 * a[0]);
    h.extend_from_slice(&a[1..]);
    h
}

/// Herrmann, Rabiner & Chan's length estimate for an equiripple low-pass of ripples δp, δs and transition `df`
/// (cycles per sample), as MATLAB's firpmord.
pub fn herrmann(dp: f64, ds: f64, df: f64) -> f64 {
    let (d1, d2) = (dp.log10(), ds.log10());
    let d = d2 * (5.309e-3 * d1 * d1 + 7.114e-2 * d1 - 4.761e-1)
        + (-2.66e-3 * d1 * d1 - 5.941e-1 * d1 - 4.278e-1);
    let f = 11.01217 + 0.51244 * (d1 - d2);
    d / df - f * df + 1.0
}

/// Parks-McClellan equiripple design of odd length (type I): `bands` as pairs of edges (normalized to Nyquist),
/// `desired` one gain per band, `weight` one per band. The minimax solution on a grid 16 times denser than the
/// filter's degrees of freedom.
pub fn remez(numtaps: usize, bands: &[f64], desired: &[f64], weight: &[f64]) -> Vec<f64> {
    let pi2 = 2.0 * core::f64::consts::PI;
    let m = (numtaps - 1) / 2; // A(f) = Σ_{k ≤ m} a_k cos(2πkf), f in cycles per sample
    let r = m + 1;
    let delf = 0.5 / (16.0 * r as f64);
    // the grid over the bands, in cycles per sample (Nyquist = 0.5)
    let (mut f, mut d, mut w) = (Vec::new(), Vec::new(), Vec::new());
    for b in 0..bands.len() / 2 {
        let (lo, hi) = (bands[2 * b] / 2.0, bands[2 * b + 1] / 2.0);
        let count = (((hi - lo) / delf).ceil() as usize).max(1);
        for i in 0..=count {
            f.push(lo + (hi - lo) * i as f64 / count as f64);
            d.push(desired[b]);
            w.push(weight[b]);
        }
    }
    let ng = f.len();
    let x: Vec<f64> = f.iter().map(|f| (pi2 * f).cos()).collect();
    let n_ext = r + 1;
    let mut ext: Vec<usize> = (0..n_ext).map(|j| j * (ng - 1) / r).collect();
    // barycentric weights of a set of abscissas, scaled to avoid over- and underflow
    let bary = |xs: &[f64]| -> Vec<f64> {
        let logs: Vec<(f64, f64)> = (0..xs.len())
            .map(|j| {
                let (mut sign, mut log) = (1.0, 0.0);
                for (i, &xi) in xs.iter().enumerate() {
                    if i != j {
                        let v = 2.0 * (xs[j] - xi);
                        sign *= v.signum();
                        log += v.abs().ln();
                    }
                }
                (sign, -log)
            })
            .collect();
        let top = logs.iter().map(|l| l.1).fold(f64::NEG_INFINITY, f64::max);
        logs.iter().map(|(s, l)| s * (l - top).exp()).collect()
    };
    let mut interp: (Vec<f64>, Vec<f64>, Vec<f64>) = (vec![], vec![], vec![]);
    let eval = |interp: &(Vec<f64>, Vec<f64>, Vec<f64>), xv: f64| -> f64 {
        let (xs, ws, ys) = interp;
        let (mut num, mut den) = (0.0, 0.0);
        for k in 0..xs.len() {
            let dx = xv - xs[k];
            if dx == 0.0 {
                return ys[k];
            }
            let t = ws[k] / dx;
            num += t * ys[k];
            den += t;
        }
        num / den
    };
    for _ in 0..60 {
        let xe: Vec<f64> = ext.iter().map(|&i| x[i]).collect();
        let ad = bary(&xe);
        let (mut num, mut den) = (0.0, 0.0);
        for j in 0..n_ext {
            let sgn = if j % 2 == 0 { 1.0 } else { -1.0 };
            num += ad[j] * d[ext[j]];
            den += sgn * ad[j] / w[ext[j]];
        }
        let delta = num / den;
        let ys: Vec<f64> = (0..n_ext)
            .map(|j| d[ext[j]] - if j % 2 == 0 { 1.0 } else { -1.0 } * delta / w[ext[j]])
            .collect();
        // interpolate through all but the last point (degree m)
        let xs = xe[..n_ext - 1].to_vec();
        interp = (xs.clone(), bary(&xs), ys[..n_ext - 1].to_vec());
        let err: Vec<f64> = (0..ng)
            .map(|i| w[i] * (d[i] - eval(&interp, x[i])))
            .collect();
        // candidates: local extrema of the error (band edges included) at least |δ|, alternating in sign
        let mut cand: Vec<usize> = Vec::new();
        for i in 0..ng {
            let left = if i > 0 && f[i - 1] < f[i] && (f[i] - f[i - 1]) < 1.5 * delf {
                Some(err[i - 1])
            } else {
                None
            };
            let right = if i + 1 < ng && f[i + 1] > f[i] && (f[i + 1] - f[i]) < 1.5 * delf {
                Some(err[i + 1])
            } else {
                None
            };
            let e = err[i];
            let peak = left.is_none_or(|l| e.abs() >= l.abs() || l.signum() != e.signum())
                && right.is_none_or(|r| e.abs() > r.abs() || r.signum() != e.signum());
            if peak && e.abs() >= delta.abs() * (1.0 - 1e-12) {
                cand.push(i);
            }
        }
        let mut alt: Vec<usize> = Vec::new(); // the alternating candidates
        for i in cand {
            if let Some(&last) = alt.last() {
                if err[last].signum() == err[i].signum() {
                    if err[i].abs() > err[last].abs() {
                        *alt.last_mut().unwrap() = i;
                    }
                    continue;
                }
            }
            alt.push(i);
        }
        while alt.len() > n_ext {
            if err[alt[0]].abs() < err[*alt.last().unwrap()].abs() {
                alt.remove(0);
            } else {
                alt.pop();
            }
        }
        if alt.len() < n_ext {
            // too few alternations found on the whole grid: move each reference point uphill on its own sign
            // instead (McClellan's local search), which always keeps n_ext alternating points
            let mut moved = ext.clone();
            for j in 0..n_ext {
                let sgn = if j % 2 == 0 {
                    delta.signum()
                } else {
                    -delta.signum()
                };
                let lo = if j == 0 { 0 } else { moved[j - 1] + 1 };
                let hi = if j + 1 == n_ext {
                    ng - 1
                } else {
                    ext[j + 1] - 1
                };
                let hi = hi.max(lo);
                let mut k = moved[j].clamp(lo, hi);
                while k < hi && sgn * err[k + 1] > sgn * err[k] {
                    k += 1;
                }
                while k > lo && sgn * err[k - 1] > sgn * err[k] {
                    k -= 1;
                }
                moved[j] = k;
            }
            alt = moved;
        }
        let max = alt.iter().map(|&i| err[i].abs()).fold(0.0, f64::max);
        if alt == ext {
            break;
        }
        ext = alt;
        if (max - delta.abs()) <= 1e-10 * max {
            break;
        }
    }
    // the impulse response from A sampled at k / numtaps
    let n = numtaps as f64;
    let a: Vec<f64> = (0..numtaps)
        .map(|k| eval(&interp, (pi2 * k as f64 / n).cos()))
        .collect();
    (0..numtaps)
        .map(|i| {
            let t = i as f64 - m as f64;
            a.iter()
                .enumerate()
                .map(|(k, v)| v * (pi2 * k as f64 * t / n).cos())
                .sum::<f64>()
                / n
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain(h: &[f64], w: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, v) in h.iter().enumerate() {
            let ph = -core::f64::consts::PI * w * n as f64;
            re += v * ph.cos();
            im += v * ph.sin();
        }
        re.hypot(im)
    }

    #[test]
    fn the_three_methods_draw_a_lowpass() {
        let (n, beta) = kaiserord(60.0, 0.1);
        let n = n | 1;
        let h = firwin(n, &[0.3], beta, true);
        assert!(
            (gain(&h, 0.0) - 1.0).abs() < 1e-12 && gain(&h, 0.36) < 1e-3,
            "kaiser {n}"
        );
        for h in [
            firls(
                61,
                &[0.0, 0.25, 0.35, 1.0],
                &[1.0, 1.0, 0.0, 0.0],
                &[1.0, 10.0],
            ),
            remez(61, &[0.0, 0.25, 0.35, 1.0], &[1.0, 0.0], &[1.0, 10.0]),
        ] {
            assert!(
                (gain(&h, 0.1) - 1.0).abs() < 0.05 && gain(&h, 0.5) < 0.01,
                "{} {}",
                gain(&h, 0.1),
                gain(&h, 0.5)
            );
            assert!(
                h.iter()
                    .zip(h.iter().rev())
                    .all(|(a, b)| (a - b).abs() < 1e-12),
                "symmetric"
            );
        }
        // equiripple: the stopband ripples all reach the same height
        let h = remez(41, &[0.0, 0.3, 0.4, 1.0], &[1.0, 0.0], &[1.0, 1.0]);
        let stop: Vec<f64> = (0..=600)
            .map(|i| gain(&h, 0.4 + 0.6 * i as f64 / 600.0))
            .collect();
        let peak = stop.iter().copied().fold(0.0, f64::max);
        let pass: Vec<f64> = (0..=300)
            .map(|i| (gain(&h, 0.3 * i as f64 / 300.0) - 1.0).abs())
            .collect();
        let ppeak = pass.iter().copied().fold(0.0, f64::max);
        assert!(
            (peak - ppeak).abs() < 0.02 * peak,
            "equal weights, equal ripples: {peak} {ppeak}"
        );
    }
}
