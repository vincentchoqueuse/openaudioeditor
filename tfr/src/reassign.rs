//! Reassignment of the spectrogram: each value |F(t, ω)|² is moved to (t̂, ω̂), closer to where the signal's
//! energy really is.
//!
//! **Classical reassignment** (Kodera, Gendrin & de Villedary 1976; Auger & Flandrin 1995), in the window-centred
//! convention of [`crate::stft`], with a = F_Th / F_h and b = F_Dh / F_h:
//!
//! ```text
//! t̂ = t + Re a,          ω̂ = ω − Im b
//! ```
//!
//! **Levenberg-Marquardt reassignment** (Auger, Chassande-Mottin & Flandrin, ICASSP 2012), a damped Newton step
//! towards the ridge:
//!
//! ```text
//! (t̃, ω̃) = (t, ω) − (∇R + μI)⁻¹ R,       R = (t, ω) − (t̂, ω̂)
//! ```
//!
//! ∇R is the Jacobian of the displacement, from the second derivatives of the STFT phase (eqs. 8 and 16–19 of the
//! paper, rewritten for the centred convention: Φc = Φ_paper + ωt). μ → ∞: no displacement; μ = 0: a full Newton
//! step; in between, an adjustable reassignment. With c = F_T²h / F_h, d = F_TDh / F_h, e = F_D²h / F_h:
//!
//! ```text
//! ∂Φ/∂ω = −Re a,   ∂Φ/∂t = ω − Im b,
//! ∂²Φ/∂ω² = −Im(c − a²),   ∂²Φ/∂t² = Im(e − b²),   ∂²Φ/∂t∂ω = 1 + Re(d − ab)
//! ```

use crate::stft::{frame_times, Frame, Need, Stft, Tfr};

/// How the energy of each STFT value is moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reassign {
    /// Not moved: the spectrogram.
    None,
    /// Kodera / Auger-Flandrin reassignment.
    Classical,
    /// Levenberg-Marquardt reassignment.
    LevenbergMarquardt {
        /// Damping μ ≥ 0.
        mu: f64,
    },
}

impl Reassign {
    /// The spectra a frame must carry for this reassignment.
    pub fn need(&self) -> Need {
        match self {
            Reassign::None => Need::Plain,
            Reassign::Classical => Need::First,
            Reassign::LevenbergMarquardt { .. } => Need::Second,
        }
    }
}

/// The reassigned position of bin k of frame `f` (ω = its frequency): (time offset from the frame centre in
/// samples, frequency in rad / sample). None when the value is too small for its phase to mean anything.
pub fn position(f: &Frame, k: usize, omega: f64, how: Reassign) -> Option<(f64, f64)> {
    let fh = f.h[k];
    if fh.norm_sqr() < 1e-300 {
        return None;
    }
    match how {
        Reassign::None => Some((0.0, omega)),
        Reassign::Classical => {
            let a = f.th[k] / fh;
            let b = f.dh[k] / fh;
            Some((a.re, omega - b.im))
        }
        Reassign::LevenbergMarquardt { mu } => {
            let a = f.th[k] / fh;
            let b = f.dh[k] / fh;
            let c = f.t2h[k] / fh;
            let d = f.tdh[k] / fh;
            let e = f.d2h[k] / fh;
            let p_ww = -(c - a * a).im;
            let p_tt = (e - b * b).im;
            let p_tw = 1.0 + (d - a * b).re;
            // R = (t, ω) − (t̂, ω̂) with t measured from the frame centre (t = 0)
            let (r_t, r_w) = (-a.re, b.im);
            // J + μI = [[p_tw + μ, p_ww], [−p_tt, 1 − p_tw + μ]]
            let (j11, j12, j21, j22) = (p_tw + mu, p_ww, -p_tt, 1.0 - p_tw + mu);
            let det = j11 * j22 - j12 * j21;
            if !det.is_finite() || det.abs() < 1e-12 {
                // singular (a pure sinusoid at μ = 0): fall back to the classical step
                return Some((a.re, omega - b.im));
            }
            let st = (j22 * r_t - j12 * r_w) / det;
            let sw = (-j21 * r_t + j11 * r_w) / det;
            Some((-st, omega - sw))
        }
    }
}

/// Normalization so that a sinusoid of amplitude A reads A² at its bin on the spectrogram.
pub fn spectrogram_scale(stft: &Stft) -> f64 {
    4.0 / stft.win.sum().powi(2)
}

/// The (reassigned) spectrogram of `x` on its own grid: frames every `hop` samples, nfft/2 + 1 bins. Each value
/// moves to the nearest frame and bin of its reassigned position (values falling outside are dropped), so the
/// total energy is that of the spectrogram. Values in the units of the spectrogram (see `spectrogram_scale`).
pub fn reassigned_spectrogram(stft: &mut Stft, x: &[f64], hop: usize, how: Reassign) -> Tfr<f64> {
    let hop = hop.max(1);
    let times = frame_times(x.len(), hop);
    let bins = stft.bins();
    let scale = spectrogram_scale(stft);
    let mut data = vec![0.0; times.len() * bins];
    let bin_of = stft.nfft as f64 / (2.0 * core::f64::consts::PI);
    for &t in &times {
        let f = stft.frame_at(x, t as isize, how.need());
        for k in 0..bins {
            let en = f.h[k].norm_sqr() * scale;
            if en == 0.0 {
                continue;
            }
            let Some((dt, w)) = position(&f, k, stft.omega(k), how) else {
                continue;
            };
            let ii = ((t + dt) / hop as f64).round();
            let kk = (w * bin_of).round();
            if ii >= 0.0 && (ii as usize) < times.len() && kk >= 0.0 && (kk as usize) < bins {
                data[ii as usize * bins + kk as usize] += en;
            }
        }
    }
    Tfr {
        times,
        freqs: (0..bins).map(|k| stft.omega(k)).collect(),
        data,
    }
}

/// The plain spectrogram (|F|², normalized as `spectrogram_scale`).
pub fn spectrogram(stft: &mut Stft, x: &[f64], hop: usize) -> Tfr<f64> {
    reassigned_spectrogram(stft, x, hop, Reassign::None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals;
    use crate::window::Window;
    use core::f64::consts::PI;

    fn strong(f: &Frame, rel: f64) -> Vec<usize> {
        let m = f.h.iter().map(|v| v.norm_sqr()).fold(0.0, f64::max);
        (0..f.h.len())
            .filter(|&k| f.h[k].norm_sqr() > rel * m)
            .collect()
    }

    #[test]
    fn sinusoid_goes_to_its_frequency_whatever_the_window() {
        let w0 = 2.0 * PI * 0.1234; // not on a bin
        let x = signals::fmconst(8192, 0.1234, 0.7);
        // windows that vanish at their ends (`suits_reassignment`): Hamming does not (0.08, see `hamming_is_biased`),
        // nor a Gaussian cut at 3σ (0.011), whose ω̂ drifts by ~4e-4 rad/sample
        for kind in [
            Window::Hann,
            Window::BlackmanHarris,
            Window::Gaussian { alpha: 6.0 },
        ] {
            let mut s = Stft::new(kind, 512, 1024);
            let f = s.frame_at(&x, 4000, Need::Second);
            // the bins of the main lobe (in the side lobes, the negative-frequency image weighs relatively more)
            for k in strong(&f, 1e-2) {
                let (dt, w) = position(&f, k, s.omega(k), Reassign::Classical).unwrap();
                assert!(
                    (w - w0).abs() < 1e-5,
                    "{kind:?} bin {k}: ω̂ = {w}, want {w0}"
                ); // real signal: its negative-frequency image leaks a little
                assert!(dt.abs() < 1e-3, "{kind:?} bin {k}: t̂ − t = {dt}");
                let (dt2, w2) =
                    position(&f, k, s.omega(k), Reassign::LevenbergMarquardt { mu: 0.0 }).unwrap();
                // a pure sinusoid gives no information on time: at μ = 0 the Newton step is singular in t (any t̂ on the
                // line is on the ridge), so only its frequency is checked
                assert!(
                    (w2 - w0).abs() < 1e-4,
                    "LM, {kind:?} bin {k}: ω̂ = {w2} (t̂ − t = {dt2})"
                );
            }
        }
    }

    #[test]
    fn hamming_is_biased() {
        // Hamming jumps at its ends (0.08): its true derivative holds Dirac terms there that no sampled h′ carries
        // (spikes on the first and last samples were tried: no better), so its frequency reassignment keeps a bias of
        // ≈ 0.4 bin. Documented and bounded; the viewer does not offer Hamming for reassigned views.
        let w0 = 2.0 * PI * 0.1234;
        let x = signals::fmconst(8192, 0.1234, 0.7);
        let mut s = Stft::new(Window::Hamming, 512, 1024);
        let f = s.frame_at(&x, 4000, Need::First);
        let worst = strong(&f, 1e-2)
            .into_iter()
            .map(|k| (position(&f, k, s.omega(k), Reassign::Classical).unwrap().1 - w0).abs())
            .fold(0.0, f64::max);
        assert!(worst > 1e-4 && worst < 5e-3, "Hamming bias {worst}");
    }

    #[test]
    fn impulse_goes_to_its_time() {
        let mut x = vec![0.0; 4096];
        x[2000] = 1.0;
        for kind in [
            Window::Hann,
            Window::BlackmanHarris,
            Window::Gaussian { alpha: 3.0 },
        ] {
            let mut s = Stft::new(kind, 256, 256);
            for t in [1950isize, 2000, 2071] {
                let f = s.frame_at(&x, t, Need::First);
                for k in 1..s.bins() - 1 {
                    let (dt, _) = position(&f, k, s.omega(k), Reassign::Classical).unwrap();
                    assert!(
                        (t as f64 + dt - 2000.0).abs() < 1e-9,
                        "{kind:?} frame {t} bin {k}: t̂ = {}",
                        t as f64 + dt
                    );
                }
            }
        }
    }

    #[test]
    fn linear_chirp_lands_on_its_instantaneous_frequency() {
        // Gaussian window + linear chirp: classical reassignment and the full Newton step (μ = 0) both land on the
        // instantaneous-frequency line. The Gaussian must be well sampled (α = 6: 1.5e-8 at the edges); with a
        // truncated one (α = 4) the second phase derivatives, hence Levenberg-Marquardt, drift by ~5e-3 rad/sample.
        let n = 8192;
        let (f0, f1) = (0.05, 0.35);
        let x = signals::fmlin(n, f0, f1, 1.0);
        let ifreq = |t: f64| 2.0 * PI * (f0 + (f1 - f0) * t / (n - 1) as f64);
        for how in [
            Reassign::Classical,
            Reassign::LevenbergMarquardt { mu: 0.0 },
        ] {
            let mut s = Stft::new(Window::Gaussian { alpha: 6.0 }, 512, 1024);
            let mut worst: f64 = 0.0;
            for t in [2000isize, 4100, 6000] {
                let f = s.frame_at(&x, t, Need::Second);
                for k in strong(&f, 1e-2) {
                    let (dt, w) = position(&f, k, s.omega(k), how).unwrap();
                    worst = worst.max((w - ifreq(t as f64 + dt)).abs());
                }
            }
            assert!(
                worst < 1e-4,
                "{how:?}: max distance to the IF line {worst} rad/sample"
            );
        }
    }

    #[test]
    fn large_damping_means_no_displacement() {
        let x = signals::fmsin(4096, 0.15, 0.08, 1500.0, 1.0);
        let mut s = Stft::new(Window::Hann, 256, 512);
        let f = s.frame_at(&x, 2000, Need::Second);
        for k in strong(&f, 1e-3) {
            let (dt, w) =
                position(&f, k, s.omega(k), Reassign::LevenbergMarquardt { mu: 1e7 }).unwrap();
            assert!(
                dt.abs() < 1e-3 && (w - s.omega(k)).abs() < 1e-6,
                "bin {k}: ({dt}, {})",
                w - s.omega(k)
            );
        }
    }

    #[test]
    fn reassignment_keeps_the_energy_and_concentrates_it() {
        let x = signals::fmsin(6000, 0.2, 0.1, 2000.0, 1.0);
        let mut s = Stft::new(Window::Hann, 256, 512);
        let sp = spectrogram(&mut s, &x, 8);
        let total: f64 = sp.data.iter().sum();
        let mut last = crate::measures::renyi(&sp.data, 3.0);
        for how in [
            Reassign::LevenbergMarquardt { mu: 2.0 },
            Reassign::Classical,
        ] {
            let rs = reassigned_spectrogram(&mut s, &x, 8, how);
            let kept: f64 = rs.data.iter().sum();
            assert!(
                (kept - total).abs() < 1e-3 * total,
                "{how:?}: energy {kept} vs {total}"
            );
            let h = crate::measures::renyi(&rs.data, 3.0);
            assert!(
                h < last - 0.5,
                "{how:?}: Rényi entropy {h} should be well below {last}"
            );
            last = h;
        }
    }
}
