//! Test signals with known time-frequency structure, named after their TFTB counterparts (written
//! here from their definitions): linear and sinusoidal frequency modulations, a constant frequency, a Gaussian
//! amplitude envelope, an impulse, white noise. Real-valued (audio-like); frequencies are normalized (cycles per
//! sample, 0 … 0.5).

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

#[cfg(test)]
mod tests {
    use super::*;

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
