// spectrum.rs — Welch-averaged magnitude spectrum of a stretch of audio, for the Analyse view: frames of `n`
// samples every `hop` (n/2: 50 % overlap), through tfr's STFT, power averaged, in dBFS (a full-scale sinusoid
// reads 0 dBFS); and its real cepstrum, the inverse transform of the log of its magnitude.

use tfr::stft::{Need, Stft};
use tfr::window::Window;

/// The number of frames [`welch`] averages: 1 + (len − n) / hop (one, zero-padded, if len < n).
pub fn frames(len: usize, n: usize, hop: usize) -> usize {
    if len <= n {
        1
    } else {
        1 + (len - n) / hop.max(1)
    }
}

/// n/2 + 1 values in dBFS, frames every `hop` samples (1 ≤ hop ≤ n). A signal shorter than `n` is zero-padded into
/// one frame.
pub fn welch(x: &[f64], n: usize, hop: usize, window: Window) -> Vec<f32> {
    let hop = hop.clamp(1, n);
    let mut s = Stft::new(window, n, n);
    let scale = 4.0 / s.win.sum().powi(2);
    let mut power = vec![0.0f64; n / 2 + 1];
    let mut frames = 0usize;
    let mut start = 0usize;
    let mut seg = vec![0.0; n];
    loop {
        for (i, v) in seg.iter_mut().enumerate() {
            *v = x.get(start + i).copied().unwrap_or(0.0);
        }
        let f = s.frame(&seg, Need::Plain);
        for (p, v) in power.iter_mut().zip(&f.h) {
            *p += v.norm_sqr() * scale;
        }
        frames += 1;
        start += hop;
        if start + n > x.len() {
            break;
        }
    }
    power
        .iter()
        .map(|&p| (10.0 * (p / frames as f64 + 1e-24).log10()) as f32)
        .collect()
}

/// The real cepstrum of a Welch spectrum `db` (n/2 + 1 values in dB, as [`welch`] gives): c(q) = (1/n) Σ_k ln|X(k)|
/// e^{2iπkq/n} over the n bins (|X| even in k), q = 0 … n/2 samples of quefrency. ln|X| = dB · ln 10 / 20; the
/// floor of `welch` (−240 dB) keeps the log finite. A periodic sound of period P samples peaks at q = P (and its
/// multiples); the slow part (q small) is the spectral envelope.
pub fn cepstrum(db: &[f32], n: usize) -> Vec<f32> {
    let k = std::f64::consts::LN_10 / 20.0;
    let spec: Vec<tfr::complex::C64> = db
        .iter()
        .map(|&d| tfr::complex::C64::new(d as f64 * k, 0.0))
        .collect();
    let mut out = vec![0.0f64; n];
    tfr::fft::RealFft::cached(n).inverse(&spec, &mut out);
    out.iter().take(n / 2 + 1).map(|&v| v as f32).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sine_at_minus_six() {
        let n = 2048;
        let x = tfr::signals::fmconst(48000, 100.0 / n as f64, 0.5);
        for hop in [n, n / 2, n / 8] {
            let s = super::welch(&x, n, hop, tfr::window::Window::Hann);
            assert!((s[100] + 6.02).abs() < 0.05, "{}", s[100]);
            assert!(s[400] < -80.0);
        }
        assert_eq!(super::frames(48000, n, n / 2), 1 + (48000 - n) / 1024);
        assert_eq!(super::frames(100, n, n / 2), 1);
    }

    #[test]
    fn a_periodic_sound_peaks_at_its_period() {
        // harmonics of 48000 / 200 = 240 Hz with a decaying envelope: the cepstrum's peak (q ≥ 20) at 200 samples
        let (rate, p) = (48000.0, 200.0);
        let x: Vec<f64> = (0..48000)
            .map(|i| {
                (1..40)
                    .map(|h| {
                        (2.0 * std::f64::consts::PI * h as f64 * i as f64 / p).sin() / h as f64
                    })
                    .sum()
            })
            .collect();
        let n = 4096;
        let c = super::cepstrum(&super::welch(&x, n, n / 2, tfr::window::Window::Hann), n);
        assert_eq!(c.len(), n / 2 + 1);
        let peak = (20..c.len())
            .max_by(|&a, &b| c[a].total_cmp(&c[b]))
            .unwrap();
        assert_eq!(peak, p as usize, "{} Hz", rate / peak as f64);
        // the inverse transform of an even, real sequence: its first value the mean of ln|X| over the n bins
        let db = super::welch(&x, n, n / 2, tfr::window::Window::Hann);
        let mean = (db[0] as f64
            + db[n / 2] as f64
            + 2.0 * db[1..n / 2].iter().map(|&v| v as f64).sum::<f64>())
            / n as f64;
        assert!((c[0] as f64 - mean * std::f64::consts::LN_10 / 20.0).abs() < 1e-4);
    }
}
