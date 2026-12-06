// loudness.rs — loudness as ITU-R BS.1770-4 / EBU R 128 measure it: K-weighting (a high shelf, then a high-pass,
// designed for any sample rate as libebur128 does), mean square in 400 ms blocks every 100 ms, an absolute gate at
// −70 LUFS and a relative gate 10 LU under the ungated loudness. Channel weights: 1, except 1.41 for the 4th and
// 5th channels of a 5-channel signal (the surrounds). And the loudness normalization: one gain to a target, then
// the limiter if the peaks would pass a ceiling.

use super::biquad::Biquad;
use super::{dynamics, gain};
use core::f64::consts::PI;

/// The two K-weighting sections at `rate` Hz.
pub fn k_weighting(rate: f64) -> [Biquad; 2] {
    // pre-filter: a high shelf of about +4 dB above 1.7 kHz (the head)
    let (f0, g, q) = (
        1_681.974_450_955_533,
        3.999_843_853_973_347,
        0.707_175_236_955_419_6,
    );
    let k = (PI * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad::new(
        (vh + vb * k / q + k * k) / a0,
        2.0 * (k * k - vh) / a0,
        (vh - vb * k / q + k * k) / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    );
    // RLB: a high-pass at 38 Hz
    let (f0, q) = (38.135_470_876_024_44, 0.500_327_037_323_877_3);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Biquad::new(
        1.0,
        -2.0,
        1.0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    );
    [shelf, hp]
}

/// Integrated loudness of planar `chans` at `rate` Hz, in LUFS (−inf for silence).
pub fn integrated(chans: &[Vec<f32>], rate: f32) -> f64 {
    let n = chans.first().map_or(0, |c| c.len());
    if n == 0 {
        return f64::NEG_INFINITY;
    }
    let kw = k_weighting(rate as f64);
    let weight = |c: usize| {
        if chans.len() == 5 && (c == 3 || c == 4) {
            1.41
        } else {
            1.0
        }
    };
    // per channel, the K-weighted signal's running sum of squares (prefix sums: any block in O(1))
    let sums: Vec<Vec<f64>> = chans
        .iter()
        .map(|c| {
            let mut y = c.clone();
            kw.iter().for_each(|s| s.run(&mut y));
            let mut acc = vec![0.0; n + 1];
            for (i, v) in y.iter().enumerate() {
                acc[i + 1] = acc[i] + (*v as f64).powi(2);
            }
            acc
        })
        .collect();
    let block = ((0.4 * rate) as usize).clamp(1, n);
    let step = ((0.1 * rate) as usize).max(1);
    let blocks: Vec<f64> = (0..=(n - block) / step)
        .map(|j| {
            let (a, b) = (j * step, j * step + block);
            sums.iter()
                .enumerate()
                .map(|(c, s)| weight(c) * (s[b] - s[a]) / block as f64)
                .sum()
        })
        .collect();
    let lufs = |power: f64| -0.691 + 10.0 * power.log10();
    let mean_above = |gate: f64| {
        let kept: Vec<f64> = blocks.iter().copied().filter(|&p| lufs(p) > gate).collect();
        if kept.is_empty() {
            None
        } else {
            Some(kept.iter().sum::<f64>() / kept.len() as f64)
        }
    };
    let Some(ungated) = mean_above(-70.0) else {
        return f64::NEG_INFINITY;
    };
    mean_above(lufs(ungated) - 10.0).map_or(f64::NEG_INFINITY, lufs)
}

/// Brings planar `chans` at `rate` Hz to `target` LUFS, then limits the peaks to `ceiling_db` dBFS if they would
/// pass it (and corrects once for the loudness the limiter took). Returns the loudness reached.
pub fn normalize(chans: &mut [Vec<f32>], rate: f32, target: f64, ceiling_db: f32) -> f64 {
    for _ in 0..2 {
        let now = integrated(chans, rate);
        if !now.is_finite() {
            return now;
        }
        gain::apply(chans, (target - now) as f32);
        let peak = chans.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
        if peak <= super::db2lin(ceiling_db) {
            break;
        }
        dynamics::limit(chans, rate, ceiling_db, 50.0, 5.0);
    }
    integrated(chans, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f64, amp: f64, rate: f64, secs: f64) -> Vec<f32> {
        (0..(rate * secs) as usize)
            .map(|i| (amp * (2.0 * PI * f * i as f64 / rate).sin()) as f32)
            .collect()
    }

    #[test]
    fn k_weighting_matches_the_standard_at_48k() {
        // the coefficients printed in ITU-R BS.1770-4 (tables 1 and 2)
        let [s, h] = k_weighting(48000.0);
        let want_s = [
            1.535_124_859_586_97,
            -2.691_696_189_406_38,
            1.198_392_810_852_85,
            -1.690_659_293_182_41,
            0.732_480_774_215_85,
        ];
        let want_h = [1.0, -2.0, 1.0, -1.990_047_454_833_98, 0.990_072_250_366_21];
        for (got, want) in s
            .coefs()
            .iter()
            .chain(&h.coefs())
            .zip(want_s.iter().chain(&want_h))
        {
            assert!((got - want).abs() < 1e-8, "{got} vs {want}");
        }
    }

    #[test]
    fn a_full_scale_997_hz_sine_reads_minus_3_lufs_per_channel() {
        // BS.1770-4: a 0 dBFS sine at 997 Hz in one channel reads −3.01 LKFS; in both channels 0
        for rate in [44100.0, 48000.0, 96000.0] {
            let x = sine(997.0, 1.0, rate, 5.0);
            let one = integrated(std::slice::from_ref(&x), rate as f32);
            let two = integrated(&[x.clone(), x], rate as f32);
            assert!((one + 3.01).abs() < 0.03, "{rate}: {one}");
            assert!((two - 0.0).abs() < 0.03, "{rate}: {two}");
        }
    }

    #[test]
    fn gates_ignore_silence() {
        // the same tone with silence around it reads the same (absolute gate)
        let rate = 48000.0;
        let mut x = vec![0.0f32; 96000];
        x.extend(sine(1000.0, 0.1, rate, 3.0));
        x.extend(vec![0.0f32; 96000]);
        let alone = integrated(&[sine(1000.0, 0.1, rate, 3.0)], rate as f32);
        // the blocks across the edges, partly silent, pass the gates and pull it a little: BS.1770's own
        // behaviour (pyloudnorm with the standard's filters, filter_class="DeMan": −23.004 alone, −23.418 padded)
        let padded = integrated(&[x], rate as f32);
        assert!(
            (alone + 23.004).abs() < 0.005 && (padded + 23.418).abs() < 0.005,
            "{alone} {padded}"
        );
        assert_eq!(
            integrated(&[vec![0.0; 48000]], rate as f32),
            f64::NEG_INFINITY
        );
    }

    #[test]
    fn normalize_reaches_the_target_under_the_ceiling() {
        let rate = 48000.0;
        let mut x = vec![sine(440.0, 0.05, rate, 4.0), sine(660.0, 0.05, rate, 4.0)];
        let got = normalize(&mut x, rate as f32, -16.0, -1.0);
        assert!((got + 16.0).abs() < 0.1, "{got}");
        // a loud target: the limiter holds the ceiling, the loudness gets close
        let mut y = vec![sine(440.0, 0.05, rate, 4.0)];
        for i in (1000..y[0].len()).step_by(9000) {
            y[0][i] = 0.9; // spikes
        }
        let got = normalize(&mut y, rate as f32, -9.0, -1.0);
        assert!(y[0]
            .iter()
            .all(|v| v.abs() <= super::super::db2lin(-1.0) * 1.000_01));
        assert!((got + 9.0).abs() < 0.5, "{got}");
    }
}
