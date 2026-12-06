// resample.rs — sample-rate conversion by windowed sinc (Blackman window, 32 zero crossings each side), with the
// cut-off lowered to the smaller Nyquist when going down. Used to paste between files of different rates and to
// feed Opus (48 kHz only). Quality over speed: O(n · 64) multiply-adds per output sample.

const ZEROS: usize = 32;

fn blackman(x: f64) -> f64 {
    // x in [-1, 1]
    let t = core::f64::consts::PI * (x + 1.0);
    0.42 - 0.5 * t.cos() + 0.08 * (2.0 * t).cos()
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// The kernel's weight at distance `d` input samples, for a cut-off `cutoff` (of the input's Nyquist) and `half`
/// taps each side.
fn weight(d: f64, cutoff: f64, half: f64) -> f64 {
    let u = d / half;
    if u.abs() >= 1.0 {
        return 0.0;
    }
    let arg = core::f64::consts::PI * d * cutoff;
    let s = if arg.abs() < 1e-12 {
        1.0
    } else {
        arg.sin() / arg
    };
    s * blackman(u) * cutoff
}

/// Resamples one channel from `from` Hz to `to` Hz.
pub fn channel(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let n_out = ((x.len() as f64) * ratio).round() as usize;
    let cutoff = ratio.min(1.0) * 0.97; // a little below Nyquist, against aliasing
    let half = (ZEROS as f64 / cutoff).ceil() as isize; // taps each side, in input samples
    let taps = 2 * half as usize;
    // output j sits at input position j·down/up: its fraction takes one of `up` values, so when `up` is small (the
    // usual rates: 44.1 → 48 kHz is 160 phases) the kernel is computed once per phase (a polyphase table), normalized
    let g = gcd(from as u64, to as u64);
    let (up, down) = (to as u64 / g, from as u64 / g);
    let table: Option<Vec<f64>> = (up as usize * taps <= 1 << 22).then(|| {
        let mut t = vec![0.0; up as usize * taps];
        for ph in 0..up as usize {
            let frac = ph as f64 / up as f64;
            let row = &mut t[ph * taps..(ph + 1) * taps];
            for (i, w) in row.iter_mut().enumerate() {
                // tap i reads input c − half + 1 + i
                *w = weight(frac + (half - 1 - i as isize) as f64, cutoff, half as f64);
            }
            let sum: f64 = row.iter().sum();
            if sum.abs() > 1e-12 {
                row.iter_mut().for_each(|w| *w /= sum);
            }
        }
        t
    });
    let mut out = Vec::with_capacity(n_out);
    for j in 0..n_out {
        let (c, frac, ph) = {
            let num = j as u64 * down;
            (
                (num / up) as isize,
                (num % up) as f64 / up as f64,
                (num % up) as usize,
            )
        };
        let first = c - half + 1;
        if let Some(t) = &table {
            let row = &t[ph * taps..(ph + 1) * taps];
            let mut acc = 0.0f64;
            if first >= 0 && (first as usize + taps) <= x.len() {
                for (w, v) in row.iter().zip(&x[first as usize..first as usize + taps]) {
                    acc += w * *v as f64;
                }
            } else {
                for (i, w) in row.iter().enumerate() {
                    let k = first + i as isize;
                    if k >= 0 && (k as usize) < x.len() {
                        acc += w * x[k as usize] as f64;
                    }
                }
            }
            out.push(acc as f32);
        } else {
            let mut acc = 0.0f64;
            let mut wsum = 0.0f64;
            for i in 0..taps as isize {
                let k = first + i;
                let w = weight(frac + (half - 1 - i) as f64, cutoff, half as f64);
                wsum += w;
                if k >= 0 && (k as usize) < x.len() {
                    acc += w * x[k as usize] as f64;
                }
            }
            // normalize by the kernel's own sum: a DC input stays exactly DC
            out.push(if wsum.abs() > 1e-12 {
                (acc / wsum) as f32
            } else {
                0.0
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, rate: u32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * core::f64::consts::PI * f * i as f64 / rate as f64).sin() as f32 * 0.5)
            .collect()
    }

    #[test]
    fn sine_survives_44k1_to_48k() {
        let x = sine(1000.0, 44100, 44100);
        let y = channel(&x, 44100, 48000);
        assert_eq!(y.len(), 48000);
        let r = sine(1000.0, 48000, 48000);
        // ignore the edges (the kernel runs past the ends there)
        let err = y[2000..46000]
            .iter()
            .zip(&r[2000..46000])
            .fold(0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(err < 1e-3, "max error {err}");
    }

    #[test]
    fn down_to_16k_removes_what_would_alias() {
        // 1 kHz kept, 12 kHz (above the new Nyquist, 8 kHz) gone instead of folding to 4 kHz
        let x: Vec<f32> = sine(1000.0, 48000, 48000)
            .iter()
            .zip(sine(12000.0, 48000, 48000))
            .map(|(a, b)| a + b)
            .collect();
        let y = channel(&x, 48000, 16000);
        assert_eq!(y.len(), 16000);
        let r = sine(1000.0, 16000, 16000);
        let err = y[1000..15000]
            .iter()
            .zip(&r[1000..15000])
            .fold(0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(err < 2e-3, "max error {err}");
    }

    #[test]
    fn table_and_direct_agree() {
        // 44 100 → 22 051 Hz has 22 051 phases: no table; its neighbour 22 050 has one phase
        let x = sine(440.0, 44100, 8000);
        let a = channel(&x, 44100, 22051);
        let b = channel(&x, 44100, 22050);
        let n = a.len().min(b.len()) / 2;
        let d = (a[n] - sine(440.0, 22051, n + 1)[n])
            .abs()
            .max((b[n] - sine(440.0, 22050, n + 1)[n]).abs());
        assert!(d < 1e-3, "{d}");
    }

    #[test]
    fn dc_stays_dc() {
        let y = channel(&vec![0.25f32; 4000], 48000, 22050);
        assert!(y[200..1600].iter().all(|v| (v - 0.25).abs() < 1e-5));
    }
}
