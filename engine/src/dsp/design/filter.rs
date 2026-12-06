// filter.rs — running a design on a signal (f64): second-order sections in transposed direct form II (scipy's
// sosfilt), forward and backward with odd extension and steady-state initial conditions (scipy's sosfiltfilt), and
// FIR convolution (direct for short filters, FFT overlap-add for long ones), causal or delay-compensated.

use tfr::complex::C64;
use tfr::fft::RealFft;

/// The sections run over x in place, from state zi (one pair per section, updated).
pub fn sosfilt_with(sos: &[[f64; 6]], x: &mut [f64], zi: &mut [[f64; 2]]) {
    for (s, z) in sos.iter().zip(zi.iter_mut()) {
        let (b0, b1, b2) = (s[0] / s[3], s[1] / s[3], s[2] / s[3]);
        let (a1, a2) = (s[4] / s[3], s[5] / s[3]);
        let (mut z0, mut z1) = (z[0], z[1]);
        for v in x.iter_mut() {
            let xi = *v;
            let y = b0 * xi + z0;
            z0 = b1 * xi - a1 * y + z1;
            z1 = b2 * xi - a2 * y;
            *v = y;
        }
        *z = [z0, z1];
    }
}

/// The sections run over x in place from rest (scipy.signal.sosfilt).
pub fn sosfilt(sos: &[[f64; 6]], x: &mut [f64]) {
    sosfilt_with(sos, x, &mut vec![[0.0; 2]; sos.len()]);
}

/// The steady state of each section for a unit step (scipy.signal.sosfilt_zi).
pub fn sosfilt_zi(sos: &[[f64; 6]]) -> Vec<[f64; 2]> {
    let mut scale = 1.0;
    sos.iter()
        .map(|s| {
            let (b0, b1, b2) = (s[0] / s[3], s[1] / s[3], s[2] / s[3]);
            let (a1, a2) = (s[4] / s[3], s[5] / s[3]);
            let g = (b0 + b1 + b2) / (1.0 + a1 + a2);
            let z1 = b2 - a2 * g;
            let z = [scale * (b1 + b2 - (a1 + a2) * g), scale * z1];
            scale *= g;
            z
        })
        .collect()
}

/// x extended by n samples at each end, mirrored about its end values (scipy's odd_ext).
fn odd_ext(x: &[f64], n: usize) -> Vec<f64> {
    let len = x.len();
    let (first, last) = (x[0], x[len - 1]);
    let mut out = Vec::with_capacity(len + 2 * n);
    out.extend((1..=n).rev().map(|i| 2.0 * first - x[i]));
    out.extend_from_slice(x);
    out.extend((1..=n).map(|i| 2.0 * last - x[len - 1 - i]));
    out
}

/// Zero-phase filtering (scipy.signal.sosfiltfilt with its default odd padding): forward, then backward, each from
/// the steady state of the signal's end; the magnitude response squared, no phase. Short signals (no longer than the
/// padding) are filtered without it.
pub fn sosfiltfilt(sos: &[[f64; 6]], x: &mut [f64]) {
    if x.is_empty() {
        return;
    }
    let zeros = sos
        .iter()
        .filter(|s| s[2] == 0.0)
        .count()
        .min(sos.iter().filter(|s| s[5] == 0.0).count());
    let edge = 3 * (2 * sos.len() + 1 - zeros);
    let edge = if x.len() > edge { edge } else { 0 };
    let mut ext = if edge > 0 {
        odd_ext(x, edge)
    } else {
        x.to_vec()
    };
    let zi = sosfilt_zi(sos);
    let scaled = |k: f64| zi.iter().map(|z| [z[0] * k, z[1] * k]).collect::<Vec<_>>();
    let mut z = scaled(ext[0]);
    sosfilt_with(sos, &mut ext, &mut z);
    ext.reverse();
    let mut z = scaled(ext[0]);
    sosfilt_with(sos, &mut ext, &mut z);
    ext.reverse();
    x.copy_from_slice(&ext[edge..edge + x.len()]);
}

/// The full convolution of x and h (length x + h − 1): direct for short h, FFT overlap-add for long ones.
pub fn convolve(x: &[f64], h: &[f64]) -> Vec<f64> {
    let (n, m) = (x.len(), h.len());
    if n == 0 || m == 0 {
        return vec![];
    }
    let mut y = vec![0.0; n + m - 1];
    if m <= 64 {
        for (i, &xi) in x.iter().enumerate() {
            for (k, &hk) in h.iter().enumerate() {
                y[i + k] += xi * hk;
            }
        }
        return y;
    }
    // overlap-add with real FFTs (half the work of complex ones)
    let size = (4 * m).next_power_of_two();
    let block = size - m + 1;
    let fft = RealFft::cached(size);
    let mut hf = vec![C64::ZERO; size / 2 + 1];
    fft.forward(h, &mut hf);
    let (mut spec, mut out) = (vec![C64::ZERO; size / 2 + 1], vec![0.0; size]);
    for start in (0..n).step_by(block) {
        let end = (start + block).min(n);
        fft.forward(&x[start..end], &mut spec);
        spec.iter_mut().zip(&hf).for_each(|(a, b)| *a = *a * *b);
        fft.inverse(&spec, &mut out);
        for (i, v) in out.iter().enumerate().take((end - start) + m - 1) {
            y[start + i] += v;
        }
    }
    y
}

/// A linear-phase FIR (odd length) run over x in place: causal (from rest, delayed by (N − 1) / 2) or zero-phase
/// (the delay taken out, the ends extended as sosfiltfilt does so they do not fade).
pub fn fir_apply(h: &[f64], x: &mut [f64], zero_phase: bool) {
    let n = x.len();
    if n == 0 {
        return;
    }
    if zero_phase {
        let half = (h.len() - 1) / 2;
        let edge = half.min(n - 1);
        let ext = if edge > 0 {
            odd_ext(x, edge)
        } else {
            x.to_vec()
        };
        let y = convolve(&ext, h);
        // y[j] is centred on ext[j − half]: x[i] = ext[i + edge] ↔ y[i + edge + half]
        for (i, v) in x.iter_mut().enumerate() {
            *v = y[i + edge + half];
        }
    } else {
        let y = convolve(x, h);
        x.copy_from_slice(&y[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convolution_paths_agree_and_zero_phase_keeps_a_slow_tone_in_place() {
        let x: Vec<f64> = (0..5000)
            .map(|i| ((i * 7919) % 1013) as f64 / 1013.0 - 0.5)
            .collect();
        let h: Vec<f64> = (0..201).map(|i| ((i * 31) % 17) as f64 / 17.0).collect();
        let fast = convolve(&x, &h);
        let mut slow = vec![0.0; x.len() + h.len() - 1];
        for (i, &a) in x.iter().enumerate() {
            for (k, &b) in h.iter().enumerate() {
                slow[i + k] += a * b;
            }
        }
        assert!(fast.iter().zip(&slow).all(|(a, b)| (a - b).abs() < 1e-9));
        // a 101-tap moving average, zero-phase: a slow sine comes back in phase, scaled by the filter's gain
        let h = vec![1.0 / 101.0; 101];
        let g: f64 = (-50..=50).map(|k| (0.002 * k as f64).cos()).sum::<f64>() / 101.0;
        let tone: Vec<f64> = (0..4000).map(|i| (i as f64 * 0.002).sin()).collect();
        let mut y = tone.clone();
        fir_apply(&h, &mut y, true);
        assert!((500..3500).all(|i| (y[i] - g * tone[i]).abs() < 1e-12));
    }
}
