//! The display grid of a tile: a time range [t0, t1) in samples split into columns, and a frequency axis
//! (linear, log or mel, between fmin and fmax in Hz) split into rows, row 0 at the top.

use core::f64::consts::PI;

/// How frequencies are spaced along the axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// Equal steps in Hz.
    Linear,
    /// Equal ratios (octaves).
    Log,
    /// Equal steps in mel, as the ear spaces pitch.
    Mel,
}

fn mel(f: f64) -> f64 {
    2595.0 * (1.0 + f / 700.0).log10()
}
fn imel(m: f64) -> f64 {
    700.0 * (10f64.powf(m / 2595.0) - 1.0)
}

/// A frequency axis: its scale and range in Hz (fmin > 0 for `Log`).
#[derive(Clone, Copy, Debug)]
pub struct FreqAxis {
    /// Spacing.
    pub scale: Scale,
    /// Bottom of the axis, Hz.
    pub fmin: f64,
    /// Top of the axis, Hz.
    pub fmax: f64,
}

impl FreqAxis {
    /// Hz at position u ∈ [0, 1] (bottom to top).
    pub fn at(&self, u: f64) -> f64 {
        match self.scale {
            Scale::Linear => self.fmin + u * (self.fmax - self.fmin),
            Scale::Log => self.fmin * (self.fmax / self.fmin).powf(u),
            Scale::Mel => imel(mel(self.fmin) + u * (mel(self.fmax) - mel(self.fmin))),
        }
    }
    /// Position u of `f` Hz (may fall outside [0, 1]).
    pub fn pos(&self, f: f64) -> f64 {
        match self.scale {
            Scale::Linear => (f - self.fmin) / (self.fmax - self.fmin),
            Scale::Log => {
                if f <= 0.0 {
                    f64::NEG_INFINITY
                } else {
                    (f / self.fmin).ln() / (self.fmax / self.fmin).ln()
                }
            }
            Scale::Mel => (mel(f) - mel(self.fmin)) / (mel(self.fmax) - mel(self.fmin)),
        }
    }
}

/// A tile's grid.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    /// Start of the time range, in samples.
    pub t0: f64,
    /// End of the time range (excluded), in samples.
    pub t1: f64,
    /// Number of columns.
    pub cols: usize,
    /// Number of rows.
    pub rows: usize,
    /// Sample rate (Hz), to place rad / sample on the axis.
    pub rate: f64,
    /// The frequency axis.
    pub axis: FreqAxis,
}

impl Grid {
    /// Column of time t (samples), if inside.
    pub fn col(&self, t: f64) -> Option<usize> {
        let c = ((t - self.t0) / (self.t1 - self.t0) * self.cols as f64).floor();
        (c >= 0.0 && c < self.cols as f64).then_some(c as usize)
    }
    /// Row of ω (rad / sample), if inside (row 0 = top).
    pub fn row(&self, omega: f64) -> Option<usize> {
        let u = self.axis.pos(omega * self.rate / (2.0 * PI));
        let r = ((1.0 - u) * self.rows as f64).floor();
        (r >= 0.0 && r < self.rows as f64).then_some(r as usize)
    }
    /// The band of row r in Hz: (low, high).
    pub fn band(&self, r: usize) -> (f64, f64) {
        let hi = 1.0 - r as f64 / self.rows as f64;
        let lo = 1.0 - (r + 1) as f64 / self.rows as f64;
        (self.axis.at(lo), self.axis.at(hi))
    }
    /// The centre frequency of row r, in rad / sample.
    pub fn centre_omega(&self, r: usize) -> f64 {
        let u = 1.0 - (r as f64 + 0.5) / self.rows as f64;
        self.axis.at(u) * 2.0 * PI / self.rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_invert() {
        for scale in [Scale::Linear, Scale::Log, Scale::Mel] {
            let a = FreqAxis {
                scale,
                fmin: 30.0,
                fmax: 20000.0,
            };
            for u in [0.0, 0.25, 0.5, 0.9, 1.0] {
                assert!((a.pos(a.at(u)) - u).abs() < 1e-12, "{scale:?}");
            }
        }
        let g = Grid {
            t0: 100.0,
            t1: 200.0,
            cols: 10,
            rows: 4,
            rate: 48000.0,
            axis: FreqAxis {
                scale: Scale::Linear,
                fmin: 0.0,
                fmax: 24000.0,
            },
        };
        assert_eq!(g.col(100.0), Some(0));
        assert_eq!(g.col(199.9), Some(9));
        assert_eq!(g.col(200.0), None);
        assert_eq!(g.row(PI * 0.99), Some(0)); // just under Nyquist: top row
        assert_eq!(g.row(0.01), Some(3));
    }
}
