// dynamics.rs — the level controls: a compressor (feed-forward, peak detector linked over the channels, soft knee,
// gain smoothed with separate attack and release) and a look-ahead peak limiter that never lets a sample past its
// ceiling. Both work offline on a whole range, so the limiter's look-ahead costs no latency.

use super::{db2lin, lin2db};

/// The settings of a compressor. Its level is the peak envelope of the loudest channel (rising at once, falling with
/// the release), its gain the static curve of that level, smoothed with the attack and the release.
#[derive(Clone, Copy, Debug)]
pub struct Compressor {
    /// Level where compression starts, dBFS.
    pub threshold: f32,
    /// Input dB above the threshold per output dB (≥ 1).
    pub ratio: f32,
    /// Width of the soft knee, dB (0: hard).
    pub knee: f32,
    /// Time to follow a rise of the level, ms.
    pub attack_ms: f32,
    /// Time to recover after a fall, ms.
    pub release_ms: f32,
    /// Gain added after compression, dB.
    pub makeup: f32,
}

impl Compressor {
    /// Gain reduction (≤ 0 dB) for an input level, with the soft knee.
    pub fn reduction(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold;
        let slope = 1.0 / self.ratio.max(1.0) - 1.0;
        let half = self.knee / 2.0;
        if self.knee > 0.0 && over.abs() <= half {
            slope * (over + half).powi(2) / (2.0 * self.knee)
        } else if over > 0.0 {
            slope * over
        } else {
            0.0
        }
    }

    /// Compresses planar `chans` at `rate` Hz in place.
    pub fn run(&self, chans: &mut [Vec<f32>], rate: f32) {
        let n = chans.first().map_or(0, |c| c.len());
        let coef = |ms: f32| (-1.0 / (ms.max(0.01) * 1e-3 * rate)).exp();
        let (att, rel) = (coef(self.attack_ms), coef(self.release_ms));
        let makeup = db2lin(self.makeup);
        let mut env = 0.0f32; // the peak envelope: up at once, down with the release
        let mut g = 0.0f32; // smoothed reduction, dB
        for i in 0..n {
            let peak = chans.iter().fold(0f32, |m, c| m.max(c[i].abs()));
            env = peak.max(env * rel);
            let target = self.reduction(if env > 1e-9 { lin2db(env) } else { -200.0 });
            // a deeper reduction is reached with the attack, a lighter one with the release
            let k = if target < g { att } else { rel };
            g = target + (g - target) * k;
            let m = db2lin(g) * makeup;
            for c in chans.iter_mut() {
                c[i] *= m;
            }
        }
    }
}

/// Limits planar `chans` at `rate` Hz so that no sample exceeds `ceiling_db` dBFS: the gain each sample needs, the
/// smallest of the next `lookahead_ms`, released exponentially over `release_ms` and ramped down ahead of each peak.
pub fn limit(
    chans: &mut [Vec<f32>],
    rate: f32,
    ceiling_db: f32,
    release_ms: f32,
    lookahead_ms: f32,
) {
    let n = chans.first().map_or(0, |c| c.len());
    if n == 0 {
        return;
    }
    // in f64: near 1, an f32 gain could not creep back to exactly 1 (its steps there are 6e-8)
    let ceiling = db2lin(ceiling_db) as f64;
    let need: Vec<f64> = (0..n)
        .map(|i| {
            let peak = chans.iter().fold(0f32, |m, c| m.max(c[i].abs())) as f64;
            if peak > ceiling {
                ceiling / peak
            } else {
                1.0
            }
        })
        .collect();
    // the smallest gain needed over the look-ahead window (a sliding minimum, O(n))
    let la = ((lookahead_ms * 1e-3 * rate) as usize).max(1);
    let mut g = vec![1.0f64; n];
    let mut q: std::collections::VecDeque<usize> = Default::default();
    for j in (0..n).rev() {
        while q.back().is_some_and(|&b| need[b] >= need[j]) {
            q.pop_back();
        }
        q.push_back(j);
        while q.front().is_some_and(|&f| f > j + la) {
            q.pop_front();
        }
        g[j] = need[q[0]];
    }
    // release: back towards 1 exponentially, never above what is needed
    let settle = |d: f64| if d < 1e-12 { 0.0 } else { d };
    let rel = (-1.0 / (release_ms.max(0.1) as f64 * 1e-3 * rate as f64)).exp();
    for i in 1..n {
        g[i] = g[i].min(1.0 - settle((1.0 - g[i - 1]) * rel));
    }
    // attack: a ramp down over the look-ahead before each drop, never above what was there
    let att = (-1.0 / (la as f64 / 3.0)).exp();
    for i in (0..n - 1).rev() {
        g[i] = g[i].min(1.0 - settle((1.0 - g[i + 1]) * att));
    }
    for c in chans.iter_mut() {
        for (v, gi) in c.iter_mut().zip(&g) {
            if *gi < 1.0 {
                *v = (*v as f64 * gi) as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::PI;

    fn sine(amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * PI * 997.0 * i as f32 / 48000.0).sin())
            .collect()
    }
    fn peak_db(x: &[f32]) -> f32 {
        lin2db(x.iter().fold(0f32, |m, v| m.max(v.abs())))
    }

    #[test]
    fn compressor_static_curve() {
        let c = Compressor {
            threshold: -18.0,
            ratio: 4.0,
            knee: 0.0,
            attack_ms: 5.0,
            release_ms: 100.0,
            makeup: 0.0,
        };
        assert_eq!(c.reduction(-30.0), 0.0);
        assert!(
            (c.reduction(-6.0) + 9.0).abs() < 1e-5,
            "12 dB over at 4:1 → 3 dB over"
        );
        let soft = Compressor { knee: 6.0, ..c };
        assert!(
            soft.reduction(-21.5) == 0.0
                && soft.reduction(-18.0) < 0.0
                && soft.reduction(-18.0) > -1.0
        );
        // a steady sine at −6 dBFS comes out at about −15 dBFS
        let mut x = vec![sine(db2lin(-6.0), 48000)];
        c.run(&mut x, 48000.0);
        let tail = &x[0][24000..];
        assert!((peak_db(tail) + 15.0).abs() < 0.5, "{}", peak_db(tail));
        // below the threshold, untouched
        let mut q = vec![sine(db2lin(-30.0), 4800)];
        let orig = q.clone();
        c.run(&mut q, 48000.0);
        assert_eq!(q, orig);
    }

    #[test]
    fn limiter_holds_its_ceiling() {
        let mut x = vec![sine(0.3, 48000), sine(0.3, 48000)];
        for i in (5000..48000).step_by(7919) {
            x[1][i] = 1.8; // spikes on one channel
        }
        let quiet_before = x[0][1000];
        limit(&mut x, 48000.0, -1.0, 50.0, 5.0);
        let ceiling = db2lin(-1.0);
        assert!(x
            .iter()
            .flatten()
            .all(|v| v.abs() <= ceiling * (1.0 + 1e-6)));
        assert_eq!(x[0][1000], quiet_before, "far from any spike: untouched");
        // both channels get the same gain (the image is kept)
        assert!(
            (x[0][5000] / (0.3 * (2.0 * PI * 997.0 * 5000.0 / 48000.0).sin()) - x[1][5000] / 1.8)
                .abs()
                < 1e-5
        );
    }
}
