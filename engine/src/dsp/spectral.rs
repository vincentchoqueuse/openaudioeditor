// spectral.rs — editing in the time-frequency plane: a shape drawn on a spectrogram (a polygon in seconds × Hz)
// turned down, or everything around it turned down (isolating it), through an STFT and back.
//
// √Hann analysis and synthesis windows, frames every len / 4: the overlap-add gives the signal back exactly where
// nothing is changed (outside the shape, and wherever the gain is 1). Each frame's bins inside the shape (bin k at
// k·rate / len Hz, the frame at its centre's time) get the gain; the mask is feathered by a small blur across
// frames and bins (Soft), so that its edges do not ring. Frames the mask does not touch are not transformed.

use tfr::complex::C64;
use tfr::fft::RealFft;

/// What the edit does to the shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// The shape turned down by the gain.
    Attenuate,
    /// Everything but the shape turned down by the gain (within the edit's time range).
    Isolate,
}

/// A spectral edit.
#[derive(Clone, Debug)]
pub struct Edit {
    /// The shape: (seconds from the start of the sound, Hz), in order around it.
    pub shape: Vec<(f64, f64)>,
    pub mode: Mode,
    /// Gain, dB (≤ 0).
    pub gain_db: f32,
    /// Frame length, samples (a power of two).
    pub len: usize,
    /// Blur the mask's edges.
    pub soft: bool,
}

/// Whether (t, f) is inside the polygon (even-odd rule, ray cast along t).
pub fn inside(shape: &[(f64, f64)], t: f64, f: f64) -> bool {
    let mut c = false;
    let n = shape.len();
    for i in 0..n {
        let (ti, fi) = shape[i];
        let (tj, fj) = shape[(i + n - 1) % n];
        if (fi > f) != (fj > f) && t < (tj - ti) * (f - fi) / (fj - fi) + ti {
            c = !c;
        }
    }
    c
}

/// The √Hann window (periodic): its square is a Hann, whose copies every len / 4 sum to 2.
fn sqrt_hann(len: usize) -> Vec<f64> {
    (0..len)
        .map(|i| (0.5 - 0.5 * (2.0 * core::f64::consts::PI * i as f64 / len as f64).cos()).sqrt())
        .collect()
}

impl Edit {
    /// Applies the edit to planar `chans` at `rate` Hz, the first sample being `offset` samples into the sound
    /// (the shape's times are on the whole sound).
    pub fn run(&self, chans: &mut [Vec<f32>], rate: f64, offset: usize) {
        if self.shape.len() < 3 {
            return;
        }
        let g = 10f64.powf(self.gain_db.min(0.0) as f64 / 20.0);
        if g == 1.0 {
            return;
        }
        for x in chans.iter_mut() {
            self.channel(x, rate, offset, g);
        }
    }

    /// The mask of the affected cells, frames × bins in [0, 1], for n samples from `offset`.
    pub fn mask(&self, n: usize, rate: f64, offset: usize) -> Vec<Vec<f32>> {
        let len = self.len;
        let (hop, bins) = (len / 4, len / 2 + 1);
        let frames = (n + len - hop).div_ceil(hop);
        let (t0, t1) = self
            .shape
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p.0), b.max(p.0))
            });
        let (f0, f1) = self
            .shape
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p.1), b.max(p.1))
            });
        let mut m: Vec<Vec<f32>> = (0..frames)
            .map(|j| {
                let centre = (j * hop) as f64 - (len - hop) as f64 + len as f64 / 2.0;
                let t = (offset as f64 + centre) / rate;
                (0..bins)
                    .map(|k| {
                        let f = k as f64 * rate / len as f64;
                        let hit =
                            t >= t0 && t <= t1 && f >= f0 && f <= f1 && inside(&self.shape, t, f);
                        if hit == (self.mode == Mode::Attenuate) {
                            1.0
                        } else {
                            0.0
                        }
                    })
                    .collect()
            })
            .collect();
        if self.soft {
            // [1 2 3 2 1] / 9 across bins, then across frames
            const K: [f32; 5] = [1.0 / 9.0, 2.0 / 9.0, 3.0 / 9.0, 2.0 / 9.0, 1.0 / 9.0];
            let blur = |v: &[f32], i: usize| -> f32 {
                (0..5)
                    .map(|d| K[d] * v[(i + d).saturating_sub(2).min(v.len() - 1)])
                    .sum()
            };
            for row in m.iter_mut() {
                let src = row.clone();
                for (k, r) in row.iter_mut().enumerate() {
                    *r = blur(&src, k);
                }
            }
            for k in 0..bins {
                let col: Vec<f32> = m.iter().map(|r| r[k]).collect();
                for (j, row) in m.iter_mut().enumerate() {
                    row[k] = blur(&col, j);
                }
            }
        }
        m
    }

    fn channel(&self, x: &mut [f32], rate: f64, offset: usize, g: f64) {
        let n = x.len();
        let len = self.len;
        let (hop, bins) = (len / 4, len / 2 + 1);
        let mask = self.mask(n, rate, offset);
        let fft = RealFft::cached(len);
        let win = sqrt_hann(len);
        let mut out = vec![0.0f64; n];
        let mut norm = vec![0.0f64; n];
        let mut frame = vec![0.0f64; len];
        let mut spec = vec![C64::ZERO; bins];
        for (j, m) in mask.iter().enumerate() {
            let s = (j * hop) as isize - (len - hop) as isize;
            for (i, (v, w)) in frame.iter_mut().zip(&win).enumerate() {
                *v = usize::try_from(s + i as isize)
                    .ok()
                    .and_then(|t| x.get(t))
                    .map_or(0.0, |&u| u as f64 * w);
            }
            if m.iter().any(|&v| v > 0.0) {
                fft.forward(&frame, &mut spec);
                for (c, &mk) in spec.iter_mut().zip(m) {
                    *c = c.scale(1.0 + (g - 1.0) * mk as f64);
                }
                fft.inverse(&spec, &mut frame);
            }
            for (i, (v, w)) in frame.iter().zip(&win).enumerate() {
                if let Ok(t) = usize::try_from(s + i as isize) {
                    if t < n {
                        out[t] += v * w;
                        norm[t] += w * w;
                    }
                }
            }
        }
        for (v, (o, w)) in x.iter_mut().zip(out.iter().zip(&norm)) {
            if *w > 1e-9 {
                *v = (o / w) as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f64, amp: f64, n: usize, rate: f64) -> Vec<f32> {
        (0..n)
            .map(|i| (amp * (2.0 * std::f64::consts::PI * f * i as f64 / rate).sin()) as f32)
            .collect()
    }
    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
    // the level of a tone at f in x (correlation with a sine and a cosine)
    fn level(x: &[f32], f: f64, rate: f64) -> f64 {
        let (mut s, mut c) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let ph = 2.0 * std::f64::consts::PI * f * i as f64 / rate;
            s += v as f64 * ph.sin();
            c += v as f64 * ph.cos();
        }
        2.0 * (s * s + c * c).sqrt() / x.len() as f64
    }

    #[test]
    fn point_in_polygon() {
        let sq = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        assert!(inside(&sq, 0.5, 0.5));
        assert!(!inside(&sq, 1.5, 0.5));
        let tri = [(0.0, 0.0), (2.0, 0.0), (1.0, 2.0)];
        assert!(inside(&tri, 1.0, 1.0) && !inside(&tri, 0.2, 1.5));
    }

    #[test]
    fn a_tone_in_the_shape_goes_down_the_other_stays_and_outside_is_untouched() {
        let rate = 48000.0;
        let n = 48000;
        let (a, b) = (tone(440.0, 0.3, n, rate), tone(3000.0, 0.3, n, rate));
        let x: Vec<f32> = a.iter().zip(&b).map(|(p, q)| p + q).collect();
        // a box around 3 kHz from 0.3 s to 0.7 s
        let shape = vec![(0.3, 2500.0), (0.7, 2500.0), (0.7, 3500.0), (0.3, 3500.0)];
        let e = Edit {
            shape,
            mode: Mode::Attenuate,
            gain_db: -40.0,
            len: 2048,
            soft: true,
        };
        let mut y = vec![x.clone()];
        e.run(&mut y, rate, 0);
        let mid = (0.4 * rate) as usize..(0.6 * rate) as usize;
        let (l440, l3k) = (
            level(&y[0][mid.clone()], 440.0, rate),
            level(&y[0][mid.clone()], 3000.0, rate),
        );
        assert!((l440 / 0.3 - 1.0).abs() < 0.01, "440 Hz kept: {l440}");
        assert!(l3k < 0.3 * 0.02, "3 kHz down 34 dB at least: {l3k}");
        // far from the shape, sample for sample the same
        for i in (0..9000).chain(40000..n) {
            assert!(
                (y[0][i] - x[i]).abs() < 1e-5,
                "sample {i}: {} vs {}",
                y[0][i],
                x[i]
            );
        }
    }

    #[test]
    fn isolate_keeps_the_shape_and_an_offset_moves_it() {
        let rate = 48000.0;
        let n = 48000;
        let (a, b) = (tone(440.0, 0.3, n, rate), tone(3000.0, 0.3, n, rate));
        let x: Vec<f32> = a.iter().zip(&b).map(|(p, q)| p + q).collect();
        // the box at 1.3–1.7 s of the sound, this stretch starting at 1 s
        let shape = vec![(1.3, 2500.0), (1.7, 2500.0), (1.7, 3500.0), (1.3, 3500.0)];
        let e = Edit {
            shape,
            mode: Mode::Isolate,
            gain_db: -60.0,
            len: 2048,
            soft: true,
        };
        let mut y = vec![x.clone()];
        e.run(&mut y, rate, 48000);
        let mid = &y[0][(0.4 * rate) as usize..(0.6 * rate) as usize];
        assert!((level(mid, 3000.0, rate) / 0.3 - 1.0).abs() < 0.01);
        assert!(level(mid, 440.0, rate) < 0.3 * 0.01);
        assert!(rms(mid) < 0.3 * 0.72, "about one tone left");
    }
}
