//! Synchrosqueezing of the STFT (Daubechies, Lu & Wu 2011; Oberlin, Meignen & Perrier 2014): each complex
//! value F(t, ω) is moved, at the same time, to its reassigned frequency ω̂ = ω − Im(F_Dh / F_h), where it is added
//! (complex sum). Unlike reassignment the result stays invertible: summing a column over frequency gives back the
//! signal at that time,   x\[t\] = (1 / (nfft · h(0))) Σ_{all k} F(t, k).

use crate::complex::C64;
use crate::stft::{frame_times, Need, Stft, Tfr};

/// The synchrosqueezed STFT of `x` (frames every `hop` samples, nfft/2 + 1 bins, complex). Bins 0 and nfft/2
/// keep their values; the others move within 1 … nfft/2 − 1, so `inverse` is exact.
pub fn synchrosqueeze(stft: &mut Stft, x: &[f64], hop: usize) -> Tfr<C64> {
    let hop = hop.max(1);
    let times = frame_times(x.len(), hop);
    let bins = stft.bins();
    let last = bins - 1;
    let bin_of = stft.nfft as f64 / (2.0 * core::f64::consts::PI);
    let mut data = vec![C64::ZERO; times.len() * bins];
    for (i, &t) in times.iter().enumerate() {
        let f = stft.frame_at(x, t as isize, Need::Freq);
        let row = &mut data[i * bins..(i + 1) * bins];
        for k in 0..bins {
            let v = f.h[k];
            if k == 0 || k == last || v.norm_sqr() < 1e-300 {
                row[k] += v;
                continue;
            }
            let w = stft.omega(k) - (f.dh[k] / v).im;
            let kk = (w * bin_of).round().clamp(1.0, (last - 1) as f64) as usize;
            row[kk] += v;
        }
    }
    Tfr {
        times,
        freqs: (0..bins).map(|k| stft.omega(k)).collect(),
        data,
    }
}

/// The signal at the frame times of a synchrosqueezed STFT of a real signal (exact when hop = 1).
pub fn inverse(stft: &Stft, s: &Tfr<C64>) -> Vec<f64> {
    let bins = s.freqs.len();
    let h0 = stft.win.h[stft.win.centre];
    let norm = 1.0 / (stft.nfft as f64 * h0);
    (0..s.times.len())
        .map(|i| {
            let r = s.row(i);
            // a real signal: the negative frequencies are the conjugates of bins 1 … nfft/2 − 1
            let inner: f64 = r[1..bins - 1].iter().map(|v| v.re).sum();
            (r[0].re + r[bins - 1].re + 2.0 * inner) * norm
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals;
    use crate::window::Window;

    #[test]
    fn inverse_is_exact() {
        let x: Vec<f64> = signals::fmsin(3000, 0.2, 0.1, 1000.0, 0.6)
            .iter()
            .zip(signals::noise(3000, 7))
            .map(|(a, b)| a + 0.1 * b)
            .collect();
        for kind in [
            Window::Hann,
            Window::BlackmanHarris,
            Window::Gaussian { alpha: 3.0 },
        ] {
            let mut s = Stft::new(kind, 256, 512);
            let sst = synchrosqueeze(&mut s, &x, 1);
            let y = inverse(&s, &sst);
            let err = x
                .iter()
                .zip(&y)
                .fold(0f64, |m, (a, b)| m.max((a - b).abs()));
            assert!(err < 1e-10, "{kind:?}: max error {err}");
        }
    }

    #[test]
    fn concentrates_a_chirp() {
        let x = signals::fmlin(4096, 0.05, 0.4, 1.0);
        let mut s = Stft::new(Window::Hann, 256, 512);
        let sp = crate::reassign::spectrogram(&mut s, &x, 16);
        let sst = synchrosqueeze(&mut s, &x, 16);
        let e: Vec<f64> = sst.data.iter().map(|v| v.norm_sqr()).collect();
        let (hs, hq) = (
            crate::measures::renyi(&sp.data, 3.0),
            crate::measures::renyi(&e, 3.0),
        );
        assert!(
            hq < hs - 0.5,
            "Rényi: synchrosqueezed {hq} vs spectrogram {hs}"
        );
    }
}
