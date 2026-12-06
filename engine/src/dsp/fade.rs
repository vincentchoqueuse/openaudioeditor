// fade.rs — fade in / fade out over the whole buffer, with three curves:
// linear (g = t), log (a straight line in dB from −60 dB, then to 0: sounds even to the ear) and S-curve
// (raised cosine: smooth at both ends).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Linear = 0,
    Log = 1,
    S = 2,
}

impl Curve {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Curve::Log,
            2 => Curve::S,
            _ => Curve::Linear,
        }
    }

    /// Gain at t in [0, 1], 0 at t = 0 and 1 at t = 1.
    pub fn gain(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Linear => t,
            Curve::Log => (10f32.powf(3.0 * t) - 1.0) / 999.0, // −60 dB … 0 dB, pinned to 0 at t = 0
            Curve::S => 0.5 - 0.5 * (core::f32::consts::PI * t).cos(),
        }
    }
}

/// `fade_in`: silence to full; otherwise full to silence.
pub fn apply(chans: &mut [Vec<f32>], fade_in: bool, curve: Curve) {
    let n = chans.first().map_or(0, |c| c.len());
    if n == 0 {
        return;
    }
    let last = (n.max(2) - 1) as f32;
    for c in chans.iter_mut() {
        for (i, v) in c.iter_mut().enumerate() {
            let t = i as f32 / last;
            *v *= curve.gain(if fade_in { t } else { 1.0 - t });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_are_exact() {
        for curve in [Curve::Linear, Curve::Log, Curve::S] {
            let mut x = vec![vec![1.0f32; 101]];
            apply(&mut x, true, curve);
            assert_eq!(x[0][0], 0.0);
            assert!((x[0][100] - 1.0).abs() < 1e-6);
            assert!(
                x[0].windows(2).all(|w| w[1] >= w[0]),
                "{curve:?} is monotonic"
            );
            let mut y = vec![vec![1.0f32; 101]];
            apply(&mut y, false, curve);
            assert!((y[0][0] - 1.0).abs() < 1e-6 && y[0][100] == 0.0);
        }
    }
}
