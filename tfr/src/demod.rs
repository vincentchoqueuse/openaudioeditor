//! Demodulation of a single component, x(n) ≈ a(n) cos φ(n): its instantaneous amplitude a(n) and frequency
//! ω(n) = φ′(n), in two ways.
//!
//! **Analytic signal** (Gabor 1946; Ville 1948): z = x + i·H{x}, a = |z|, ω = the phase's step. Global (one FFT
//! of the stretch), exact for a sinusoid, robust to noise; [`band_analytic`] keeps only a band of frequencies
//! while it is at it, which is how one component of a sound is picked.
//!
//! **Teager-Kaiser energy operator** (Kaiser, ICASSP 1990): Ψ[x](n) = x(n)² − x(n−1)·x(n+1), A²·sin²Ω for
//! A·cos(Ωn + φ). The energy separation algorithm DESA-1 (Maragos, Kaiser & Quatieri, *IEEE Trans. SP* 41(10),
//! 1993, eqs. 53–54) gives both from Ψ of the signal and of its backward difference y(n) = x(n) − x(n−1):
//!
//! G(n) = 1 − (Ψ[y](n) + Ψ[y](n+1)) / (4·Ψ[x](n)),  ω(n) = arccos G(n),  a(n) = √(Ψ[x](n) / (1 − G(n)²)).
//!
//! Local (five samples), exact for a sinusoid of any frequency below Nyquist, so it follows fast modulations;
//! but it squares the noise, and means nothing for a sum of components: filter one out first.
//!
//! Frequencies in rad / sample. Where the operator is not defined (Ψ[x] ≤ 0, |G| ≥ 1: silence, a sample between
//! components, the two samples at each end), DESA-1 gives NaN.

use crate::complex::C64;
use crate::emd::analytic;
use crate::fft::Fft;
use core::f64::consts::PI;

/// The amplitude |z| and the frequency of an analytic signal: the mean of the phase's steps before and after each
/// sample, arg(z[n]·z̄[n−1]) and arg(z[n+1]·z̄[n]) (one step at the ends), as `np.gradient(np.unwrap(angle))`.
/// Each step is unambiguous up to π, so up to Nyquist (a step over two samples would fold past a quarter of the
/// rate).
pub fn polar(z: &[C64]) -> (Vec<f64>, Vec<f64>) {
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

/// The analytic signal of the part of `x` between `lo` and `hi` (rad / sample, within 0..π): [`analytic`] with the
/// spectrum weighted by a band whose edges are raised cosines a tenth of the band wide, centred on `lo` and `hi`
/// (half the amplitude there; an edge at 0 or π is not tapered). Its real part is the band-passed signal, with no
/// delay. The whole band (lo ≤ 0, hi ≥ π) is [`analytic`] itself.
pub fn band_analytic(x: &[f64], lo: f64, hi: f64) -> Vec<C64> {
    let (lo, hi) = (lo.max(0.0), hi.min(PI));
    if (lo <= 0.0 && hi >= PI) || hi <= lo {
        return analytic(x);
    }
    let n = x.len();
    let len = n.max(4).next_power_of_two();
    let fft = Fft::cached(len);
    let mut z: Vec<C64> = x.iter().map(|&v| C64::new(v, 0.0)).collect();
    z.resize(len, C64::ZERO);
    fft.forward(&mut z);
    let half = 0.05 * (hi - lo); // half an edge's width
    let edge = |w: f64, at: f64, rising: bool| {
        // 0 → 1 across [at − half, at + half]
        let t = ((w - at) / (2.0 * half) + 0.5).clamp(0.0, 1.0);
        let up = 0.5 - 0.5 * (PI * t).cos();
        if rising {
            up
        } else {
            1.0 - up
        }
    };
    for (k, v) in z.iter_mut().enumerate() {
        let w = 2.0 * PI * k as f64 / len as f64;
        let g = if k > len / 2 {
            0.0 // the negative frequencies
        } else {
            let a = if lo > 0.0 { edge(w, lo, true) } else { 1.0 };
            let b = if hi < PI { edge(w, hi, false) } else { 1.0 };
            // the positive frequencies doubled; 0 and Nyquist are their own mirror
            a * b * if k == 0 || k == len / 2 { 1.0 } else { 2.0 }
        };
        *v = v.scale(g);
    }
    fft.inverse(&mut z);
    z.truncate(n);
    z
}

/// The Teager-Kaiser energy Ψ[x](n) = x(n)² − x(n−1)·x(n+1); the first and last samples take their neighbour's.
pub fn teager(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    if n < 3 {
        return vec![0.0; n];
    }
    let mut psi = vec![0.0; n];
    for i in 1..n - 1 {
        psi[i] = x[i] * x[i] - x[i - 1] * x[i + 1];
    }
    psi[0] = psi[1];
    psi[n - 1] = psi[n - 2];
    psi
}

/// The instantaneous amplitude and frequency of `x` by DESA-1 (see the module's head): NaN where it is not
/// defined.
pub fn desa1(x: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = x.len();
    let (mut amp, mut omega) = (vec![f64::NAN; n], vec![f64::NAN; n]);
    if n < 5 {
        return (amp, omega);
    }
    // y(n) = x(n) − x(n−1), from n = 1
    let mut y = vec![0.0; n];
    for i in 1..n {
        y[i] = x[i] - x[i - 1];
    }
    let psi = |s: &[f64], i: usize| s[i] * s[i] - s[i - 1] * s[i + 1];
    for i in 2..n - 2 {
        let px = psi(x, i);
        if px <= 0.0 {
            continue;
        }
        let g = 1.0 - (psi(&y, i) + psi(&y, i + 1)) / (4.0 * px);
        let d = 1.0 - g * g;
        if d > 1e-12 {
            omega[i] = g.acos();
            amp[i] = (px / d).sqrt();
        }
    }
    (amp, omega)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, w: f64, a: f64, ph: f64) -> Vec<f64> {
        (0..n).map(|t| a * (w * t as f64 + ph).cos()).collect()
    }

    #[test]
    fn a_sinusoid_reads_its_amplitude_and_frequency_both_ways() {
        // on a bin of the padded FFT, so the analytic signal has no leakage: exact to 1e-9 away from nothing;
        // DESA-1 is exact wherever it is defined, at any frequency below Nyquist
        let n = 4096;
        for &(k, a) in &[(100.0, 0.7), (900.0, 0.2), (1900.0, 1.0)] {
            let w = 2.0 * PI * k / n as f64;
            let x = tone(n, w, a, 0.4);
            let (ah, wh) = polar(&analytic(&x));
            let (ad, wd) = desa1(&x);
            for i in 2..n - 2 {
                assert!(
                    (ah[i] - a).abs() < 1e-9 && (wh[i] - w).abs() < 1e-9,
                    "Hilbert at {i}"
                );
                assert!(
                    (ad[i] - a).abs() < 1e-8 && (wd[i] - w).abs() < 1e-8,
                    "DESA-1 at {i}: {} {}",
                    ad[i],
                    wd[i]
                );
            }
            assert!(ad[0].is_nan() && wd[n - 1].is_nan());
        }
    }

    #[test]
    fn the_energy_operator_of_a_sinusoid_is_constant() {
        let (w, a) = (0.3, 0.5);
        let psi = teager(&tone(200, w, a, 1.0));
        let want = a * a * w.sin().powi(2);
        assert!(psi.iter().all(|v| (v - want).abs() < 1e-12));
        assert_eq!(teager(&[1.0, 2.0]), vec![0.0, 0.0]);
    }

    #[test]
    fn a_modulated_tone_is_followed() {
        // x = (1 + 0.5 cos(wa n)) cos(wc n + 2 sin(wf n)): a slow AM and FM around wc; both methods follow a(n)
        // and ω(n) = wc + 2 wf cos(wf n) within 1 % of the carrier (the approximation's own error; ends left out)
        let (n, wc, wa, wf) = (8192, 0.8, 0.004, 0.003);
        let a = |t: f64| 1.0 + 0.5 * (wa * t).cos();
        let om = |t: f64| wc + 2.0 * wf * (wf * t).cos();
        let x: Vec<f64> = (0..n)
            .map(|t| t as f64)
            .map(|t| a(t) * (wc * t + 2.0 * (wf * t).sin()).cos())
            .collect();
        let (ah, wh) = polar(&analytic(&x));
        let (ad, wd) = desa1(&x);
        for i in 400..n - 400 {
            let t = i as f64;
            assert!(
                (ah[i] - a(t)).abs() < 0.01 && (wh[i] - om(t)).abs() < 0.008,
                "Hilbert at {i}: {} {}",
                ah[i],
                wh[i]
            );
            assert!(
                (ad[i] - a(t)).abs() < 0.01 && (wd[i] - om(t)).abs() < 0.008,
                "DESA-1 at {i}: {} {}",
                ad[i],
                wd[i]
            );
        }
    }

    #[test]
    fn a_band_picks_one_of_two_components() {
        // two tones on bins, 0.3 and 1.2 rad / sample: the band around the first gives it alone, as a signal and
        // as an amplitude and a frequency (the other is past the edge's taper: gone to 1e-9)
        let n = 4096;
        let (w1, w2) = (2.0 * PI * 196.0 / n as f64, 2.0 * PI * 782.0 / n as f64);
        let x: Vec<f64> = tone(n, w1, 0.6, 0.0)
            .iter()
            .zip(tone(n, w2, 0.9, 1.0))
            .map(|(a, b)| a + b)
            .collect();
        let z = band_analytic(&x, 0.2, 0.5);
        let (amp, omega) = polar(&z);
        let one = tone(n, w1, 0.6, 0.0);
        for i in 0..n {
            assert!((z[i].re - one[i]).abs() < 1e-9, "signal at {i}");
            assert!(
                (amp[i] - 0.6).abs() < 1e-9 && (omega[i] - w1).abs() < 1e-9,
                "at {i}"
            );
        }
        // DESA-1 on the band's real part: the same component
        let band: Vec<f64> = z.iter().map(|v| v.re).collect();
        let (ad, wd) = desa1(&band);
        assert!((ad[n / 2] - 0.6).abs() < 1e-7 && (wd[n / 2] - w1).abs() < 1e-7);
        // and without a band, DESA-1 on the sum reads neither tone: it needs one component
        let (_, wsum) = desa1(&x);
        let off = (10..n - 10)
            .filter(|&i| !((wsum[i] - w1).abs() < 0.01 || (wsum[i] - w2).abs() < 0.01))
            .count();
        assert!(off > n / 2, "{off}");
        // the whole band is the analytic signal itself
        let all = band_analytic(&x, 0.0, PI);
        let plain = analytic(&x);
        assert!(all.iter().zip(&plain).all(|(a, b)| (*a - *b).abs() < 1e-12));
    }

    #[test]
    fn silence_and_short_inputs_do_not_break() {
        let (a, w) = desa1(&[0.0; 64]);
        assert!(a.iter().all(|v| v.is_nan()) && w.iter().all(|v| v.is_nan()));
        let (a, w) = polar(&analytic(&[0.0; 64]));
        assert!(a.iter().all(|v| *v == 0.0) && w.iter().all(|v| v.is_finite()));
        assert_eq!(desa1(&[1.0, 2.0, 3.0]).0.len(), 3);
        assert!(polar(&[]).0.is_empty());
    }
}
