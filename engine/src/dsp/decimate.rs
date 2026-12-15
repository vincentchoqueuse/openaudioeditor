// decimate.rs — one sample kept in m, with no filter before it: undersampling by hand, to hear and see what folds
// back (the Decimate effect). The buffer keeps its rate and its length: the samples left out are rebuilt from those
// kept, by the ideal interpolation (a sinc, Blackman-windowed over 32 kept samples each side: what the sound is at
// rate / m), by holding each kept sample until the next, or not at all (zeros: the samples alone).

const ZEROS: isize = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rebuild {
    Sinc,
    Hold,
    Zeros,
}

impl Rebuild {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Rebuild::Hold,
            2 => Rebuild::Zeros,
            _ => Rebuild::Sinc,
        }
    }
}

/// The interpolation's weights for each place between two kept samples (phase ph of m): tap i reads the kept
/// sample k0 − ZEROS + 1 + i, at distance ph / m − (i − ZEROS + 1) kept samples.
fn kernel(m: usize) -> Vec<f64> {
    let taps = 2 * ZEROS as usize;
    let mut t = vec![0.0; m * taps];
    for ph in 0..m {
        let row = &mut t[ph * taps..(ph + 1) * taps];
        for (i, w) in row.iter_mut().enumerate() {
            let d = ph as f64 / m as f64 - (i as isize - ZEROS + 1) as f64;
            let u = d / ZEROS as f64;
            let arg = core::f64::consts::PI * d;
            let sinc = if arg.abs() < 1e-12 {
                1.0
            } else {
                arg.sin() / arg
            };
            let blackman = 0.42
                + 0.5 * (core::f64::consts::PI * u).cos()
                + 0.08 * (2.0 * core::f64::consts::PI * u).cos();
            *w = if u.abs() < 1.0 { sinc * blackman } else { 0.0 };
        }
    }
    t
}

/// Keeps the samples 0, m, 2m… of each channel and rebuilds the others from them.
pub fn apply(chans: &mut [Vec<f32>], m: usize, rebuild: Rebuild) {
    if m < 2 {
        return;
    }
    let taps = 2 * ZEROS as usize;
    let table = (rebuild == Rebuild::Sinc).then(|| kernel(m));
    for c in chans.iter_mut() {
        let kept: Vec<f32> = c.iter().step_by(m).copied().collect();
        for (n, v) in c.iter_mut().enumerate() {
            let (k0, ph) = (n / m, n % m);
            if ph == 0 {
                continue; // a sample kept
            }
            *v = match (&table, rebuild) {
                (_, Rebuild::Hold) => kept[k0],
                (Some(t), _) => {
                    // the taps that fall past the ends are left out, and the others share their weight: a
                    // constant stays that constant up to the ends
                    let row = &t[ph * taps..(ph + 1) * taps];
                    let (mut acc, mut sum) = (0.0f64, 0.0f64);
                    for (i, w) in row.iter().enumerate() {
                        let k = k0 as isize - ZEROS + 1 + i as isize;
                        if k >= 0 && (k as usize) < kept.len() {
                            acc += w * kept[k as usize] as f64;
                            sum += w;
                        }
                    }
                    if sum.abs() > 1e-6 {
                        (acc / sum) as f32
                    } else {
                        kept[k0]
                    }
                }
                _ => 0.0,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn tone(n: usize, cycles_per_sample: f64, amp: f64) -> Vec<f32> {
        (0..n)
            .map(|i| (amp * (2.0 * PI * cycles_per_sample * i as f64).sin()) as f32)
            .collect()
    }

    /// The largest gap between two signals away from the ends (where the interpolation lacks samples).
    fn gap(a: &[f32], b: &[f32], margin: usize) -> f32 {
        a[margin..a.len() - margin]
            .iter()
            .zip(&b[margin..])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max)
    }

    // a tone under half the new rate comes back as it was: 1 kHz at 48 kHz, one sample kept in 4 (new rate
    // 12 kHz, half of it 6 kHz), within 1e-4 away from the ends
    #[test]
    fn sinc_gives_back_what_is_under_half_the_new_rate() {
        let x = tone(9600, 1000.0 / 48000.0, 0.5);
        let mut y = vec![x.clone()];
        apply(&mut y, 4, Rebuild::Sinc);
        assert!(gap(&y[0], &x, 4 * 40) < 1e-4, "{}", gap(&y[0], &x, 4 * 40));
    }

    // a tone over it folds back: 9 kHz, with one sample kept in 4 of 48 kHz, is 12 − 9 = 3 kHz, its sign turned
    // (sin 2π·9000·4k/48000 = −sin 2π·3000·4k/48000), at the same amplitude, within 1e-4
    #[test]
    fn sinc_folds_back_what_is_over_it() {
        let mut y = vec![tone(9600, 9000.0 / 48000.0, 0.5)];
        apply(&mut y, 4, Rebuild::Sinc);
        let alias = tone(9600, 3000.0 / 48000.0, -0.5);
        assert!(
            gap(&y[0], &alias, 4 * 40) < 1e-4,
            "{}",
            gap(&y[0], &alias, 4 * 40)
        );
    }

    // the samples kept are never changed, whatever stands between them; hold repeats each until the next; zeros
    // leaves them alone
    #[test]
    fn kept_samples_hold_and_zeros() {
        let x = tone(1001, 0.0137, 0.8);
        for (m, rebuild) in [
            (3, Rebuild::Sinc),
            (3, Rebuild::Hold),
            (5, Rebuild::Zeros),
            (32, Rebuild::Sinc),
        ] {
            let mut y = vec![x.clone()];
            apply(&mut y, m, rebuild);
            assert_eq!(y[0].len(), x.len());
            for n in 0..x.len() {
                match (n % m, rebuild) {
                    (0, _) => assert_eq!(y[0][n], x[n], "kept sample {n}, 1 in {m}, {rebuild:?}"),
                    (_, Rebuild::Hold) => assert_eq!(y[0][n], x[n - n % m]),
                    (_, Rebuild::Zeros) => assert_eq!(y[0][n], 0.0),
                    _ => assert!(y[0][n].is_finite()),
                }
            }
        }
    }

    // a constant stays that constant up to the ends (1e-6), silence stays silence, each channel is done on its own,
    // an empty or very short buffer is harmless, and one in 1 changes nothing
    #[test]
    fn constants_channels_and_short_buffers() {
        let mut y = vec![vec![0.25f32; 500], vec![0.0; 500]];
        apply(&mut y, 7, Rebuild::Sinc);
        assert!(y[0].iter().all(|v| (v - 0.25).abs() < 1e-6));
        assert!(y[1].iter().all(|v| *v == 0.0));
        for rebuild in [Rebuild::Sinc, Rebuild::Hold, Rebuild::Zeros] {
            let mut z = vec![vec![], vec![0.5f32], vec![0.5, -0.5, 0.25]];
            apply(&mut z, 4, rebuild);
            assert_eq!(z[0].len(), 0);
            assert_eq!(z[1], vec![0.5]);
            assert_eq!(z[2][0], 0.5);
            assert!(z[2].iter().all(|v| v.is_finite()));
        }
        let x = tone(300, 0.21, 0.5);
        let mut same = vec![x.clone()];
        apply(&mut same, 1, Rebuild::Hold);
        assert_eq!(same[0], x);
    }

    // the lesson: a sawtooth's harmonics over half the new rate fold back between the others; a low-pass before
    // (here the harmonics under it alone) and nothing does. 441 Hz at 44.1 kHz, one sample kept in 3 (new rate
    // 14.7 kHz, half of it 7350 Hz: harmonic 16). Harmonic 35 (15435 Hz) folds to 735 Hz, 5/3 of the fundamental,
    // where no harmonic is: read there over 99 periods away from the ends, the unfiltered one gives that
    // harmonic's amplitude, 0.3 / 35, within 1e-4, and the band-limited one nothing (under 1e-5)
    #[test]
    fn a_sawtooth_folds_back_unless_filtered_before() {
        let (n, period) = (44100usize, 100.0);
        let saw = |top: usize| -> Vec<f32> {
            (0..n)
                .map(|i| {
                    (1..=top)
                        .map(|k| (2.0 * PI * k as f64 * i as f64 / period).sin() / k as f64)
                        .sum::<f64>() as f32
                        * 0.3
                })
                .collect()
        };
        let between = |x: &[f32]| {
            let (from, len) = (4410, 9900);
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for i in 0..len {
                let a = 2.0 * PI * (5.0 / 3.0) * i as f64 / period;
                re += x[from + i] as f64 * a.cos();
                im += x[from + i] as f64 * a.sin();
            }
            2.0 * (re * re + im * im).sqrt() / len as f64
        };
        let (mut raw, mut filtered) = (vec![saw(49)], vec![saw(15)]);
        apply(&mut raw, 3, Rebuild::Sinc);
        apply(&mut filtered, 3, Rebuild::Sinc);
        assert!(
            (between(&raw[0]) - 0.3 / 35.0).abs() < 1e-4,
            "{}",
            between(&raw[0])
        );
        assert!(between(&filtered[0]) < 1e-5, "{}", between(&filtered[0]));
    }
}
