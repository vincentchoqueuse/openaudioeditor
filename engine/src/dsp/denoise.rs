// denoise.rs — spectral noise reduction, with nothing to point at: the noise is estimated from the signal itself.
//
// STFT with a √Hann window (about 43 ms, 75 % overlap), so analysis and synthesis windows multiply to a Hann and
// the overlap-add gives the signal back exactly when nothing is changed. Per bin:
// - the noise power is the minimum, over about 1.5 s around each frame, of the power smoothed in time, times a
//   bias correction (minimum statistics, Martin 2001; offline, so the window is centred);
// - the gain is Wiener's, ξ / (1 + ξ), with the a priori SNR ξ from the decision-directed rule (Ephraim & Malah
//   1984), which keeps the residual noise smooth instead of "musical"; it is smoothed across three bins and
//   floored at the reduction asked for (the noise is turned down by that much, never removed to silence).
// Or, the classic way, the noise is learnt on a sample (`run_with`): parts of the sound that are noise alone, the
// mean power per bin of their frames, the same for the whole range.

use tfr::complex::C64;
use tfr::fft::Fft;

/// The settings of the denoiser.
#[derive(Clone, Copy, Debug)]
pub struct Denoise {
    /// How much the noise is turned down, dB (0: nothing changes).
    pub reduction_db: f32,
    /// Added to the noise estimate, dB: more removes more (and risks the signal), less keeps more.
    pub sensitivity_db: f32,
    /// 0 … 1: the decision-directed smoothing, from 0.9 (follows fast, more residual) to 0.995 (very smooth).
    pub smoothing: f32,
    /// Where the noise is learnt: the quietest tenth of the whole range (steady noise; a held note is kept as long
    /// as it does not last the whole range), or the quietest moments of the 1.5 s around (noise that changes; a
    /// note held that long is taken for noise).
    pub follow: bool,
}

/// Frame length for a sample rate: the power of two at or below 43 ms (2048 at 48 kHz).
fn frame_len(rate: f32) -> usize {
    let n = ((0.043 * rate) as usize).max(2);
    (1usize << (usize::BITS - 1 - n.leading_zeros())).clamp(256, 8192)
}

/// The √Hann analysis / synthesis window (periodic): its square is a Hann, whose copies every len / 4 sum to 2.
fn sqrt_hann(len: usize) -> Vec<f64> {
    (0..len)
        .map(|i| (0.5 - 0.5 * (2.0 * core::f64::consts::PI * i as f64 / len as f64).cos()).sqrt())
        .collect()
}

/// The power spectrum (bins 0 … len/2) of `len` samples of `x` from `start` (zeros outside), through `win`.
fn power_at(x: &[f32], start: isize, win: &[f64], fft: &Fft, buf: &mut [C64]) -> Vec<f32> {
    frame_at(x, start, win, fft, buf);
    buf[..win.len() / 2 + 1]
        .iter()
        .map(|v| v.norm_sqr() as f32)
        .collect()
}

/// The spectrum of `len` samples of `x` from `start` (zeros outside) through `win`, into `buf`.
fn frame_at(x: &[f32], start: isize, win: &[f64], fft: &Fft, buf: &mut [C64]) {
    for (i, (b, w)) in buf.iter_mut().zip(win).enumerate() {
        let v = usize::try_from(start + i as isize)
            .ok()
            .and_then(|t| x.get(t))
            .copied()
            .unwrap_or(0.0);
        *b = C64::new(v as f64 * w, 0.0);
    }
    fft.forward(buf);
}

/// The noise power per bin of `x` at `rate` Hz, for every `len`-sample frame (one every len / 4): learnt on
/// frames one `len` apart and wholly inside the signal (the ends, partly zeros, would read as the quietest), with
/// minimum statistics over ±0.75 s (`follow`) or the quantile of the whole range.
fn estimate(x: &[f32], rate: f32, len: usize, follow: bool, scale: f64) -> Vec<Vec<f64>> {
    let n = x.len();
    let hop = len / 4;
    let frames = (n + len - hop).div_ceil(hop);
    let fft = Fft::cached(len);
    let win = sqrt_hann(len);
    let mut buf = vec![C64::ZERO; len];
    // the frames learnt on: one every len, inside the signal (else the whole signal, zero-padded, as one)
    let probes: Vec<isize> = if n >= len {
        (0..=(n - len) / len).map(|j| (j * len) as isize).collect()
    } else {
        vec![0]
    };
    let power: Vec<Vec<f64>> = probes
        .iter()
        .map(|&s| {
            power_at(x, s, &win, &fft, &mut buf)
                .into_iter()
                .map(f64::from)
                .collect()
        })
        .collect();
    let per_probe: Vec<Vec<f64>> = if follow {
        let half = ((0.75 * rate) as usize / len).max(1);
        noise_floor(&power, half, BIAS * scale)
    } else {
        vec![noise_quantile(&power, BIAS_Q10 * scale)]
    };
    // frame j (starting at j·hop − (len − hop)) takes the estimate of the probe nearest its centre
    (0..frames)
        .map(|j| {
            let centre = (j * hop) as isize - (len - hop) as isize + (len / 2) as isize;
            let p = ((centre - (len / 2) as isize).max(0) as usize / len).min(per_probe.len() - 1);
            per_probe[if follow { p } else { 0 }].clone()
        })
        .collect()
}

/// The noise power per bin and frame: power smoothed in time, its minimum over ±`half` frames, times `bias`.
#[allow(clippy::needless_range_loop)] // [frame][bin] tables, walked by bin then frame
pub fn noise_floor(power: &[Vec<f64>], half: usize, bias: f64) -> Vec<Vec<f64>> {
    let frames = power.len();
    let bins = power.first().map_or(0, |p| p.len());
    let mut smooth = vec![vec![0.0; bins]; frames];
    for k in 0..bins {
        let mut s = power.first().map_or(0.0, |p| p[k]);
        for t in 0..frames {
            s = 0.8 * s + 0.2 * power[t][k];
            smooth[t][k] = s;
        }
    }
    // sliding minimum over [t − half, t + half], per bin (a monotone deque: O(frames))
    let mut out = vec![vec![0.0; bins]; frames];
    let mut q = std::collections::VecDeque::new();
    for k in 0..bins {
        q.clear();
        let mut next = 0;
        for t in 0..frames {
            while next < frames && next <= t + half {
                while q
                    .back()
                    .is_some_and(|&b: &usize| smooth[b][k] >= smooth[next][k])
                {
                    q.pop_back();
                }
                q.push_back(next);
                next += 1;
            }
            while q.front().is_some_and(|&f| f + half < t) {
                q.pop_front();
            }
            out[t][k] = smooth[q[0]][k] * bias;
        }
    }
    out
}

/// The minimum over ±0.75 s of the smoothed power reads low; this brings it back to the mean (measured on white
/// noise, see the test).
const BIAS: f64 = 1.83;
/// The same for the 10 % quantile of the smoothed power over the whole range.
const BIAS_Q10: f64 = 1.63;
const QUANTILE: f64 = 0.1;

/// The noise power per bin, the same for every frame: the `QUANTILE` of the power smoothed in time, times `bias`.
pub fn noise_quantile(power: &[Vec<f64>], bias: f64) -> Vec<f64> {
    let frames = power.len();
    let bins = power.first().map_or(0, |p| p.len());
    (0..bins)
        .map(|k| {
            let mut s = power.first().map_or(0.0, |p| p[k]);
            let mut v: Vec<f64> = power
                .iter()
                .map(|p| {
                    s = 0.8 * s + 0.2 * p[k];
                    s
                })
                .collect();
            let i = ((frames as f64 * QUANTILE) as usize).min(frames.saturating_sub(1));
            *v.select_nth_unstable_by(i, |a, b| a.total_cmp(b)).1 * bias
        })
        .collect()
}

/// The noise power per bin learnt on a sample: the mean over the frames (every len / 4) lying wholly inside each
/// part; a part shorter than a frame counts as one frame, zero-padded and scaled up to make up for the zeros.
pub fn sample_power(parts: &[&[f32]], len: usize) -> Vec<f64> {
    let fft = Fft::cached(len);
    let win = sqrt_hann(len);
    let mut buf = vec![C64::ZERO; len];
    let mut acc = vec![0.0f64; len / 2 + 1];
    let mut frames = 0.0f64;
    for x in parts.iter().filter(|x| !x.is_empty()) {
        let starts: Vec<(usize, f64)> = if x.len() >= len {
            (0..=(x.len() - len) / (len / 4))
                .map(|j| (j * len / 4, 1.0))
                .collect()
        } else {
            // the window's energy over the part's samples only
            let full: f64 = win.iter().map(|w| w * w).sum();
            let part: f64 = win[..x.len()].iter().map(|w| w * w).sum::<f64>().max(1e-12);
            vec![(0, full / part)]
        };
        for (s, k) in starts {
            for (a, p) in acc
                .iter_mut()
                .zip(power_at(x, s as isize, &win, &fft, &mut buf))
            {
                *a += p as f64 * k;
            }
            frames += 1.0;
        }
    }
    acc.iter().map(|a| a / frames.max(1.0)).collect()
}

impl Denoise {
    /// Denoises planar `chans` at `rate` Hz in place, each channel on its own.
    pub fn run(&self, chans: &mut [Vec<f32>], rate: f32) {
        self.run_with(chans, rate, None);
    }

    /// As [`Denoise::run`], the noise learnt on `sample` when given: parts of noise alone, \[part\]\[channel\]
    /// (a part with fewer channels lends its first to the others).
    pub fn run_with(&self, chans: &mut [Vec<f32>], rate: f32, sample: Option<&[Vec<Vec<f32>>]>) {
        let len = frame_len(rate);
        for (c, x) in chans.iter_mut().enumerate() {
            let learnt = sample.map(|parts| {
                let of: Vec<&[f32]> = parts
                    .iter()
                    .filter_map(|p| p.get(c).or(p.first()).map(|v| v.as_slice()))
                    .collect();
                sample_power(&of, len)
            });
            self.channel(x, rate, learnt);
        }
    }

    fn channel(&self, x: &mut [f32], rate: f32, learnt: Option<Vec<f64>>) {
        let n = x.len();
        if n == 0 || self.reduction_db <= 0.0 {
            return;
        }
        let len = frame_len(rate);
        let hop = len / 4;
        let bins = len / 2 + 1;
        let sens = 10f64.powf(self.sensitivity_db as f64 / 10.0);
        let noise = match learnt {
            Some(p) => {
                let p: Vec<f64> = p.iter().map(|v| v * sens).collect();
                vec![p; (n + len - hop).div_ceil(hop)]
            }
            None => estimate(x, rate, len, self.follow, sens),
        };
        let fft = Fft::cached(len);
        let win = sqrt_hann(len);
        let floor = 10f64.powf(-self.reduction_db as f64 / 20.0);
        let a = 0.9 + 0.095 * self.smoothing.clamp(0.0, 1.0) as f64;
        // frames every len / 4 from −len + hop, so that every sample is under four of them; their spectra are
        // computed two at a time (two real frames share one complex FFT, both ways) and never all kept
        let mut prev = vec![0.0f64; bins]; // G²·|X|² of the previous frame
        let mut out = vec![0.0f64; n];
        let mut norm = vec![0.0f64; n];
        let (mut raw, mut g) = (vec![0.0f64; bins], vec![0.0f64; bins]);
        let (mut ra, mut rb) = (vec![0.0f64; len], vec![0.0f64; len]);
        let (mut fa, mut fb) = (vec![C64::ZERO; bins], vec![C64::ZERO; bins]);
        let mut buf = vec![C64::ZERO; len];
        let start = |j: usize| (j * hop) as isize - (len - hop) as isize;
        let fill = |r: &mut [f64], s: isize| {
            for (i, (v, w)) in r.iter_mut().zip(&win).enumerate() {
                *v = usize::try_from(s + i as isize)
                    .ok()
                    .and_then(|t| x.get(t))
                    .map_or(0.0, |&u| u as f64 * w);
            }
        };
        let mut gains = |f: &mut [C64], nk: &[f64]| {
            for k in 0..bins {
                let pw = f[k].norm_sqr();
                let nn = nk[k].max(1e-30);
                let xi = a * prev[k] / nn + (1.0 - a) * (pw / nn - 1.0).max(0.0);
                raw[k] = xi / (1.0 + xi);
            }
            // across three bins, then the floor
            for k in 0..bins {
                let (lo, hi) = (raw[k.saturating_sub(1)], raw[(k + 1).min(bins - 1)]);
                g[k] = (0.25 * lo + 0.5 * raw[k] + 0.25 * hi).max(floor);
                prev[k] = g[k] * g[k] * f[k].norm_sqr();
                f[k] = f[k].scale(g[k]);
            }
        };
        for j in (0..noise.len()).step_by(2) {
            let pair = j + 1 < noise.len();
            fill(&mut ra, start(j));
            if pair {
                fill(&mut rb, start(j + 1));
            } else {
                rb.fill(0.0);
            }
            fft.two_real(&ra, &rb, &mut buf, &mut fa, &mut fb);
            gains(&mut fa, &noise[j]);
            if pair {
                gains(&mut fb, &noise[j + 1]);
            }
            // back: the spectrum of a + i·b, both Hermitian, gives a in the real part and b in the imaginary one
            for k in 0..len {
                let (a_k, b_k) = if k < bins {
                    (fa[k], fb[k])
                } else {
                    (fa[len - k].conj(), fb[len - k].conj())
                };
                buf[k] = a_k + C64::I * if pair { b_k } else { C64::ZERO };
            }
            fft.inverse(&mut buf);
            for (jj, part) in [(j, 0), (j + 1, 1)]
                .into_iter()
                .take(if pair { 2 } else { 1 })
            {
                let s = start(jj);
                for (i, (b, w)) in buf.iter().zip(&win).enumerate() {
                    if let Ok(t) = usize::try_from(s + i as isize) {
                        if t < n {
                            out[t] += if part == 0 { b.re } else { b.im } * w;
                            norm[t] += w * w;
                        }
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

    /// A reproducible white noise (xorshift), uniform: variance amp² / 3.
    fn noise(n: usize, amp: f32, seed: u64) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                amp * ((s >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0)
            })
            .collect()
    }
    fn tone(f: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * core::f32::consts::PI * f * i as f32 / 48000.0).sin())
            .collect()
    }
    fn db(x: &[f32]) -> f32 {
        10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10()
    }

    #[test]
    fn the_noise_estimate_reads_white_noise_right() {
        // the noise estimate of white noise should be its mean power per bin (within 1 dB), both ways
        let x = noise(48000 * 8, 0.1, 1);
        let len = frame_len(48000.0);
        let (fft, win) = (Fft::cached(len), sqrt_hann(len));
        let mut buf = vec![C64::ZERO; len];
        let m = x.len() / len;
        let frames: Vec<Vec<f32>> = (0..m)
            .map(|j| power_at(&x, (j * len) as isize, &win, &fft, &mut buf))
            .collect();
        let mean: f64 = (100..900)
            .map(|k| frames.iter().map(|p| p[k] as f64).sum::<f64>() / m as f64)
            .sum::<f64>()
            / 800.0;
        for follow in [false, true] {
            let est = estimate(&x, 48000.0, len, follow, 1.0);
            let mid = &est[est.len() / 2];
            let got = (100..900).map(|k| mid[k]).sum::<f64>() / 800.0;
            let off = 10.0 * (got / mean).log10();
            assert!(off.abs() < 1.0, "follow {follow}: off by {off} dB");
        }
    }

    #[test]
    fn nothing_asked_nothing_changed() {
        let x = [tone(440.0, 0.3, 48000), noise(48000, 0.05, 2)].concat();
        let mut y = vec![x.clone()];
        Denoise {
            reduction_db: 0.0,
            sensitivity_db: 0.0,
            smoothing: 0.5,
            follow: false,
        }
        .run(&mut y, 48000.0);
        assert_eq!(y[0], x);
        // a gain of 1 everywhere (a floor at 0 dB is impossible, so: an enormous floor) gives the signal back
        let mut z = vec![x.clone()];
        Denoise {
            reduction_db: 1e-6,
            sensitivity_db: 0.0,
            smoothing: 0.5,
            follow: false,
        }
        .run(&mut z, 48000.0);
        let err = z[0]
            .iter()
            .zip(&x)
            .fold(0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(err < 1e-4, "reconstruction error {err}");
    }

    #[test]
    fn noise_goes_down_the_tone_stays() {
        let n = 48000 * 4;
        let hiss = noise(n, 0.03, 3);
        // 1 s of noise alone, then the tone over the noise
        let t = tone(1000.0, 0.3, n);
        let x: Vec<f32> = hiss
            .iter()
            .zip(&t)
            .enumerate()
            .map(|(i, (h, s))| h + if i >= 48000 { *s } else { 0.0 })
            .collect();
        let mut y = vec![x.clone()];
        Denoise {
            reduction_db: 18.0,
            sensitivity_db: 0.0,
            smoothing: 0.7,
            follow: false,
        }
        .run(&mut y, 48000.0);
        let quiet_before = db(&x[6000..42000]);
        let quiet_after = db(&y[0][6000..42000]);
        assert!(
            quiet_before - quiet_after > 12.0,
            "noise only: {quiet_before} → {quiet_after} dB"
        );
        // the tone: its level kept within 1 dB, the noise around it lower
        let tone_part = &y[0][96000..180000];
        let residual: Vec<f32> = tone_part
            .iter()
            .zip(&t[96000..180000])
            .map(|(a, b)| a - b)
            .collect();
        assert!((db(tone_part) - db(&t[96000..180000])).abs() < 1.0);
        assert!(
            db(&residual) < db(&hiss[96000..180000]) - 6.0,
            "the noise under the tone is reduced too"
        );
    }
}

#[cfg(test)]
mod sample {
    use super::*;

    fn noise(n: usize, amp: f32, seed: u64) -> Vec<f32> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((s >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 2.0 * amp
            })
            .collect()
    }
    fn db(x: &[f32]) -> f32 {
        10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10()
    }

    #[test]
    fn learnt_on_a_sample_the_noise_goes_down_and_a_held_tone_stays() {
        // a tone held over the whole range (the quantile estimate would take it for noise), noise everywhere; the
        // sample: noise alone, recorded elsewhere
        let n = 48000 * 3;
        let hiss = noise(n, 0.03, 7);
        let tone: Vec<f32> = (0..n)
            .map(|i| 0.2 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48000.0).sin())
            .collect();
        let x: Vec<f32> = hiss.iter().zip(&tone).map(|(a, b)| a + b).collect();
        let sample = vec![vec![noise(24000, 0.03, 8)]];
        let mut y = vec![x.clone()];
        let d = Denoise {
            reduction_db: 18.0,
            sensitivity_db: 0.0,
            smoothing: 0.7,
            follow: false,
        };
        d.run_with(&mut y, 48000.0, Some(&sample));
        let residual: Vec<f32> = y[0][24000..120000]
            .iter()
            .zip(&tone[24000..120000])
            .map(|(a, b)| a - b)
            .collect();
        assert!(
            db(&residual) < db(&hiss[24000..120000]) - 10.0,
            "noise: {} → {}",
            db(&hiss[24000..120000]),
            db(&residual)
        );
        assert!(
            (db(&y[0][24000..120000]) - db(&tone[24000..120000])).abs() < 0.5,
            "the tone kept"
        );
        // a part shorter than a frame still gives the right level
        let short = sample_power(&[&sample[0][0][..1000]], 2048);
        let long = sample_power(&[&sample[0][0][..]], 2048);
        let (s, l): (f64, f64) = (short.iter().sum(), long.iter().sum());
        assert!((s / l - 1.0).abs() < 0.25, "{s} vs {l}");
    }
}

#[cfg(test)]
mod timing {
    #[test]
    #[ignore]
    fn five_minutes_stereo() {
        let n = 48000 * 300;
        let mut x = vec![
            (0..n)
                .map(|i| ((i * 7919 % 1000) as f32 / 1000.0 - 0.5) * 0.1)
                .collect::<Vec<f32>>();
            2
        ];
        let t = std::time::Instant::now();
        super::Denoise {
            reduction_db: 12.0,
            sensitivity_db: 0.0,
            smoothing: 0.6,
            follow: false,
        }
        .run(&mut x, 48000.0);
        eprintln!("5 min stereo: {:?}", t.elapsed());
    }
}
