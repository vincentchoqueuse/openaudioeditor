// biquad.rs — second-order IIR sections (Robert Bristow-Johnson's "Audio EQ Cookbook"), computed in f64 in the
// transposed direct form II: the filters of the equalizer (low cut, high cut, shelves, peak) and the K-weighting of
// the loudness meter. A section is designed for a sample rate; `run` filters one channel in place.

use core::f64::consts::{PI, SQRT_2};

#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

/// What a section does.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    LowPass,
    HighPass,
    /// Boost or cut around the frequency (gain in dB).
    Peak(f64),
    /// Boost or cut below the frequency (gain in dB).
    LowShelf(f64),
    /// Boost or cut above the frequency (gain in dB).
    HighShelf(f64),
    /// Removes the frequency (a zero on the unit circle), q = frequency / bandwidth.
    Notch,
}

impl Biquad {
    /// From normalized coefficients (a0 = 1).
    pub const fn new(b0: f64, b1: f64, b2: f64, a1: f64, a2: f64) -> Self {
        Biquad { b0, b1, b2, a1, a2 }
    }

    /// A cookbook section at `freq` Hz with quality `q` (shelves: q is the slope S, 1 = steepest without bump),
    /// for a sample rate `rate`. The frequency is kept below 0.49 × rate.
    pub fn design(kind: Kind, freq: f64, q: f64, rate: f64) -> Self {
        let w = 2.0 * PI * freq.clamp(1.0, 0.49 * rate) / rate;
        let (sn, cs) = w.sin_cos();
        let alpha_q = sn / (2.0 * q.max(1e-3));
        let (b0, b1, b2, a0, a1, a2) = match kind {
            Kind::LowPass => (
                (1.0 - cs) / 2.0,
                1.0 - cs,
                (1.0 - cs) / 2.0,
                1.0 + alpha_q,
                -2.0 * cs,
                1.0 - alpha_q,
            ),
            Kind::HighPass => (
                (1.0 + cs) / 2.0,
                -(1.0 + cs),
                (1.0 + cs) / 2.0,
                1.0 + alpha_q,
                -2.0 * cs,
                1.0 - alpha_q,
            ),
            Kind::Notch => (1.0, -2.0 * cs, 1.0, 1.0 + alpha_q, -2.0 * cs, 1.0 - alpha_q),
            Kind::Peak(db) => {
                let a = 10f64.powf(db / 40.0);
                (
                    1.0 + alpha_q * a,
                    -2.0 * cs,
                    1.0 - alpha_q * a,
                    1.0 + alpha_q / a,
                    -2.0 * cs,
                    1.0 - alpha_q / a,
                )
            }
            Kind::LowShelf(db) | Kind::HighShelf(db) => {
                let a = 10f64.powf(db / 40.0);
                let alpha = sn / 2.0
                    * ((a + 1.0 / a) * (1.0 / q.max(1e-3) - 1.0) + 2.0)
                        .max(0.0)
                        .sqrt();
                let k = 2.0 * a.sqrt() * alpha;
                let s = if matches!(kind, Kind::LowShelf(_)) {
                    1.0
                } else {
                    -1.0
                };
                (
                    a * ((a + 1.0) - s * (a - 1.0) * cs + k),
                    s * 2.0 * a * ((a - 1.0) - s * (a + 1.0) * cs),
                    a * ((a + 1.0) - s * (a - 1.0) * cs - k),
                    (a + 1.0) + s * (a - 1.0) * cs + k,
                    -s * 2.0 * ((a - 1.0) + s * (a + 1.0) * cs),
                    (a + 1.0) + s * (a - 1.0) * cs - k,
                )
            }
        };
        Biquad::new(b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0)
    }

    /// The sections of a Butterworth low- or high-pass of `order` 2 or 4 (12 or 24 dB per octave).
    pub fn butterworth(high: bool, order: usize, freq: f64, rate: f64) -> Vec<Biquad> {
        let kind = if high { Kind::HighPass } else { Kind::LowPass };
        let qs: &[f64] = if order >= 4 {
            &[0.541_196_100_146_197, 1.306_562_964_876_376_5]
        } else {
            &[1.0 / SQRT_2]
        };
        qs.iter()
            .map(|&q| Biquad::design(kind, freq, q, rate))
            .collect()
    }

    /// (b0, b1, b2, a1, a2), a0 = 1.
    pub fn coefs(&self) -> [f64; 5] {
        [self.b0, self.b1, self.b2, self.a1, self.a2]
    }

    /// Filters `x` in place, starting from rest.
    pub fn run(&self, x: &mut [f32]) {
        let (mut z1, mut z2) = (0.0f64, 0.0f64);
        for v in x.iter_mut() {
            let i = *v as f64;
            let o = self.b0 * i + z1;
            z1 = self.b1 * i - self.a1 * o + z2;
            z2 = self.b2 * i - self.a2 * o;
            *v = o as f32;
        }
    }

    /// |H| in dB at `freq` Hz for a sample rate `rate`.
    pub fn gain_db(&self, freq: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * freq / rate;
        let z = |k: f64| (k * w).cos();
        let zs = |k: f64| -(k * w).sin();
        let (nr, ni) = (
            self.b0 + self.b1 * z(1.0) + self.b2 * z(2.0),
            self.b1 * zs(1.0) + self.b2 * zs(2.0),
        );
        let (dr, di) = (
            1.0 + self.a1 * z(1.0) + self.a2 * z(2.0),
            self.a1 * zs(1.0) + self.a2 * zs(2.0),
        );
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    }
}

/// Runs `sections` one after the other on every channel.
pub fn run_all(chans: &mut [Vec<f32>], sections: &[Biquad]) {
    for c in chans.iter_mut() {
        for s in sections {
            s.run(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level_db(x: &[f32]) -> f64 {
        // RMS of the second half (past the filter's start), in dB re. a full-scale sine
        let h = &x[x.len() / 2..];
        let ms = h.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / h.len() as f64;
        10.0 * (2.0 * ms).log10()
    }
    fn sine(f: f64, rate: f64, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * PI * f * i as f64 / rate).sin() as f32)
            .collect()
    }

    #[test]
    fn butterworth_slopes() {
        let rate = 48000.0;
        for (order, per_octave) in [(2, 12.0), (4, 24.0)] {
            let hp = Biquad::butterworth(true, order, 400.0, rate);
            let mut pass = sine(4000.0, rate, 48000);
            let mut cutoff = sine(400.0, rate, 48000);
            let mut stop = sine(100.0, rate, 48000);
            for s in &hp {
                s.run(&mut pass);
                s.run(&mut cutoff);
                s.run(&mut stop);
            }
            assert!(level_db(&pass).abs() < 0.05, "passband");
            assert!(
                (level_db(&cutoff) + 3.01).abs() < 0.05,
                "−3 dB at the cutoff"
            );
            // two octaves below: about 2 × the slope (asymptotically)
            assert!(
                (level_db(&stop) + 2.0 * per_octave).abs() < 1.5,
                "order {order}: {}",
                level_db(&stop)
            );
        }
    }

    #[test]
    fn peak_and_shelves_reach_their_gain() {
        let rate = 44100.0;
        let p = Biquad::design(Kind::Peak(6.0), 1000.0, 1.0, rate);
        assert!((p.gain_db(1000.0, rate) - 6.0).abs() < 1e-9);
        assert!(p.gain_db(20.0, rate).abs() < 0.05 && p.gain_db(20000.0, rate).abs() < 0.2);
        let ls = Biquad::design(Kind::LowShelf(-8.0), 200.0, 1.0, rate);
        assert!(
            (ls.gain_db(5.0, rate) + 8.0).abs() < 0.01 && ls.gain_db(10000.0, rate).abs() < 0.01
        );
        assert!(
            (ls.gain_db(200.0, rate) + 4.0).abs() < 0.01,
            "half the gain at the corner"
        );
        let hs = Biquad::design(Kind::HighShelf(5.0), 6000.0, 1.0, rate);
        assert!(
            (hs.gain_db(21000.0, rate) - 5.0).abs() < 0.05 && hs.gain_db(50.0, rate).abs() < 0.01
        );
        let n = Biquad::design(Kind::Notch, 50.0, 25.0, rate);
        assert!(n.gain_db(50.0, rate) < -100.0 && n.gain_db(1000.0, rate).abs() < 0.01);
        assert!(
            (n.gain_db(49.0, rate) + 3.01).abs() < 0.2,
            "−3 dB half the bandwidth away"
        );
        // the response measured on a sine matches gain_db
        let mut x = sine(1000.0, rate, 44100);
        p.run(&mut x);
        assert!((level_db(&x) - 6.0).abs() < 0.02);
    }
}
