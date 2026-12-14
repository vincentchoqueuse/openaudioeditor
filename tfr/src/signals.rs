//! Test signals with known time-frequency structure, named after their TFTB counterparts (written
//! here from their definitions): linear and sinusoidal frequency modulations, a constant frequency, a Gaussian
//! amplitude envelope, an impulse, white noise, a struck stiff string. Real-valued (audio-like); frequencies are
//! normalized (cycles per sample, 0 … 0.5).

use core::f64::consts::PI;

/// Linear frequency modulation from f0 (at n = 0) to f1 (at n = N − 1), amplitude `amp`.
pub fn fmlin(n: usize, f0: f64, f1: f64, amp: f64) -> Vec<f64> {
    let span = (n.max(2) - 1) as f64;
    (0..n)
        .map(|i| {
            let t = i as f64;
            amp * (2.0 * PI * (f0 * t + (f1 - f0) * t * t / (2.0 * span))).cos()
        })
        .collect()
}

/// Sinusoidal frequency modulation: f(t) = fc + df · sin(2πt / period), amplitude `amp`.
pub fn fmsin(n: usize, fc: f64, df: f64, period: f64, amp: f64) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let t = i as f64;
            // phase = 2π ∫ f = 2π (fc t − df · period/2π · (cos(2πt/period) − 1))
            amp * (2.0 * PI * fc * t - df * period * ((2.0 * PI * t / period).cos() - 1.0)).cos()
        })
        .collect()
}

/// A constant frequency f, amplitude `amp`.
pub fn fmconst(n: usize, f: f64, amp: f64) -> Vec<f64> {
    (0..n)
        .map(|i| amp * (2.0 * PI * f * i as f64).cos())
        .collect()
}

/// Gaussian envelope centred at t0, of standard deviation `spread` samples (peak 1).
pub fn amgauss(n: usize, t0: f64, spread: f64) -> Vec<f64> {
    (0..n)
        .map(|i| (-(i as f64 - t0).powi(2) / (2.0 * spread * spread)).exp())
        .collect()
}

/// A unit impulse at t0.
pub fn impulse(n: usize, t0: usize) -> Vec<f64> {
    let mut x = vec![0.0; n];
    if t0 < n {
        x[t0] = 1.0;
    }
    x
}

/// White Gaussian noise of unit variance, deterministic for a given seed.
pub fn noise(n: usize, seed: u64) -> Vec<f64> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut uniform = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| (-2.0 * uniform().ln()).sqrt() * (2.0 * PI * uniform()).cos())
        .collect()
}

/// A struck stiff string, as a piano's: partials at k·f0·√(1 + B k²) (H. Fletcher, "Normal vibration frequencies
/// of a stiff piano string", JASA 36, 1964), B its inharmonicity (0: a harmonic sound; about 1e-4 in a piano's bass,
/// 1e-2 at its top). The partials fall as 1 / k under a comb (a hammer at an eighth of the string) and a roll-off,
/// each scaled by a factor of its own (0.7 … 1.4, from `seed`); the higher ones die faster (the fundamental in
/// `decay` samples, a partial at f in decay / (1 + f / 0.03)); two strings 1.2 cent apart beat slowly. The sound
/// starts at n = 0 within a millisecond or so; its partials stop under 0.45 cycle per sample.
pub fn string(n: usize, f0: f64, b: f64, decay: f64, amp: f64, seed: u64) -> Vec<f64> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut uniform = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    let mut x = vec![0.0; n];
    for k in 1..=160 {
        let kf = k as f64;
        let f = kf * f0 * (1.0 + b * kf * kf).sqrt();
        if f >= 0.45 {
            break;
        }
        let a = amp / kf * (0.3 + (PI * kf / 8.3).sin().abs()) / 1.3
            * (0.7 + 0.7 * uniform())
            * (-f / 0.06).exp();
        let tau = decay / (1.0 + f / 0.03);
        for (detune, share) in [(-3.5e-4, 1.0), (3.5e-4, 0.5)] {
            let (w, phase) = (2.0 * PI * f * (1.0 + detune), 2.0 * PI * uniform());
            for (i, v) in x.iter_mut().enumerate() {
                let t = i as f64;
                *v += a
                    * share
                    * (1.0 - (-t / 40.0).exp())
                    * (-t / tau).exp()
                    * (w * t + phase).cos();
            }
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stiff_string_s_partials() {
        // the amplitude at a frequency (cycles per sample), by a direct sum over a Hann window
        let at = |x: &[f64], f: f64| -> f64 {
            let n = x.len() as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                let (t, w) = (i as f64, 1.0 - (2.0 * PI * i as f64 / n).cos());
                re += v * w * (2.0 * PI * f * t).cos();
                im += v * w * (2.0 * PI * f * t).sin();
            }
            2.0 * re.hypot(im) / n
        };
        // B = 1e-3: the tenth partial is at 10 f0 √1.1, 40 bins of the window from 10 f0 (20 times louder there)
        let (n, f0, b) = (8192, 0.01, 1e-3);
        let x = string(n, f0, b, 1e7, 0.5, 3);
        let stiff = 10.0 * f0 * (1.0f64 + b * 100.0).sqrt();
        assert!(
            at(&x, stiff) > 20.0 * at(&x, 10.0 * f0),
            "{} {}",
            at(&x, stiff),
            at(&x, 10.0 * f0)
        );
        // B = 0: a harmonic sound; the fundamental the loudest partial's order (within 0.2 … 1.5 of amp / 2)
        let h = string(n, f0, 0.0, 1e7, 0.5, 3);
        assert!(at(&h, 10.0 * f0) > 20.0 * at(&h, stiff));
        assert!(at(&h, f0) > 0.05 && at(&h, f0) < 0.75, "{}", at(&h, f0));
        // it starts from nothing, stays finite, dies away; the same seed gives the same sound, another one another
        let d = string(n, f0, b, 500.0, 0.5, 3);
        assert!(x[0].abs() < 1e-9 && x.iter().all(|v| v.is_finite()));
        assert!(d[n - 1].abs() < 1e-4 && d[200].abs() + d[230].abs() > 1e-3);
        assert_eq!(string(n, f0, b, 1e7, 0.5, 3), x);
        assert_ne!(string(n, f0, b, 1e7, 0.5, 4), x);
        assert!(string(0, f0, b, 1e7, 0.5, 3).is_empty());
    }

    #[test]
    fn shapes() {
        let x = fmlin(1000, 0.1, 0.3, 1.0);
        assert!((x[0] - 1.0).abs() < 1e-12);
        let e = amgauss(101, 50.0, 10.0);
        assert!((e[50] - 1.0).abs() < 1e-12 && e[0] < 1e-5);
        let w = noise(100_000, 1);
        let mean = w.iter().sum::<f64>() / w.len() as f64;
        let var = w.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / w.len() as f64;
        assert!(
            mean.abs() < 0.02 && (var - 1.0).abs() < 0.02,
            "mean {mean} var {var}"
        );
    }
}
