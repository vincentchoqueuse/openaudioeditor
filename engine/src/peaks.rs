// peaks.rs — a min/max pyramid of one channel, for drawing waveforms at any zoom without scanning every sample:
// level 0 holds (min, max) per 256 frames, each next level per 4 bins of the one below. `minmax` answers any range
// from the coarsest bins that fit inside it, and the raw samples at the edges.

pub const BASE: usize = 256;
pub const FACTOR: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Pyramid {
    /// levels[l][i] = (min, max) of frames [i * BASE * FACTOR^l, (i + 1) * BASE * FACTOR^l)
    pub levels: Vec<Vec<(f32, f32)>>,
}

impl Pyramid {
    pub fn build(x: &[f32]) -> Self {
        let mut levels = Vec::new();
        let base: Vec<(f32, f32)> = x
            .chunks(BASE)
            .map(|c| {
                c.iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                        (lo.min(v), hi.max(v))
                    })
            })
            .collect();
        levels.push(base);
        while levels.last().map_or(0, |l| l.len()) > 1 {
            let prev = levels.last().unwrap();
            let next: Vec<(f32, f32)> = prev
                .chunks(FACTOR)
                .map(|c| {
                    c.iter()
                        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(a, b)| {
                            (lo.min(a), hi.max(b))
                        })
                })
                .collect();
            levels.push(next);
        }
        Self { levels }
    }

    fn bin(l: usize) -> usize {
        BASE * FACTOR.pow(l as u32)
    }

    /// (min, max) of x[a..b). `x` is the channel the pyramid was built from.
    pub fn minmax(&self, x: &[f32], a: usize, b: usize) -> (f32, f32) {
        let b = b.min(x.len());
        if a >= b {
            return (0.0, 0.0);
        }
        let mut acc = (f32::INFINITY, f32::NEG_INFINITY);
        self.range(x, a, b, &mut acc);
        acc
    }

    fn range(&self, x: &[f32], a: usize, b: usize, acc: &mut (f32, f32)) {
        if a >= b {
            return;
        }
        // the coarsest level with at least one whole bin inside [a, b)
        let mut level = None;
        for l in (0..self.levels.len()).rev() {
            let n = Self::bin(l);
            if a.div_ceil(n) * n + n <= b {
                level = Some(l);
                break;
            }
        }
        match level {
            None => {
                for &v in &x[a..b] {
                    acc.0 = acc.0.min(v);
                    acc.1 = acc.1.max(v);
                }
            }
            Some(l) => {
                let n = Self::bin(l);
                let (i0, i1) = (a.div_ceil(n), b / n);
                for &(lo, hi) in &self.levels[l][i0..i1] {
                    acc.0 = acc.0.min(lo);
                    acc.1 = acc.1.max(hi);
                }
                self.range(x, a, i0 * n, acc);
                self.range(x, i1 * n, b, acc);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute(x: &[f32], a: usize, b: usize) -> (f32, f32) {
        x[a..b]
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            })
    }

    #[test]
    fn matches_brute_force() {
        let x: Vec<f32> = (0..200_000)
            .map(|i| ((i as f32) * 0.0137).sin() * (1.0 + (i % 977) as f32 / 977.0))
            .collect();
        let p = Pyramid::build(&x);
        let mut seed = 12345u64;
        for _ in 0..500 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let a = (seed >> 33) as usize % x.len();
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let b = a + 1 + (seed >> 33) as usize % (x.len() - a);
            assert_eq!(p.minmax(&x, a, b), brute(&x, a, b), "range {a}..{b}");
        }
    }
}
