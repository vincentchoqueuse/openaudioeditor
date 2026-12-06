// stereo.rs — what the two first channels carry: one of them on both, swapped, their mix, or their side (what is not
// in the centre) on both; then the stereo width (mid / side: the side scaled) and the balance. And the pair made one
// signal (`to_mono`): their mix, one of them, or their difference, which takes out what is in the centre (as a voice
// or a lead mixed there), its bass kept if asked. A mono sound, and the channels past the second, are left as they are.

use super::design;

/// Which signal the pair carries, before the width and the balance.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    /// Left and right as they are.
    Both,
    /// The left channel on both.
    Left,
    /// The right channel on both.
    Right,
    /// Left and right exchanged.
    Swap,
    /// Their mean on both: mono, still two channels.
    Mono,
    /// Half their difference on both: only what is not in the centre, heard in mono.
    Side,
}

impl Source {
    pub fn from_u32(v: u32) -> Self {
        [
            Self::Both,
            Self::Left,
            Self::Right,
            Self::Swap,
            Self::Mono,
            Self::Side,
        ][(v as usize).min(5)]
    }
}

/// `width`: the side scaled (0 mono, 1 as it is, 2 twice as wide); `balance` in [−1, 1]: −1 only the left, 1 only
/// the right (the other side attenuated, the near one untouched).
pub fn apply(chans: &mut [Vec<f32>], source: Source, width: f32, balance: f32) {
    let [l, r, ..] = chans else { return };
    let (gl, gr) = ((1.0 - balance).min(1.0), (1.0 + balance).min(1.0));
    for (a, b) in l.iter_mut().zip(r.iter_mut()) {
        let (x, y) = match source {
            Source::Both => (*a, *b),
            Source::Left => (*a, *a),
            Source::Right => (*b, *b),
            Source::Swap => (*b, *a),
            Source::Mono => {
                let m = 0.5 * (*a + *b);
                (m, m)
            }
            Source::Side => {
                let s = 0.5 * (*a - *b);
                (s, s)
            }
        };
        let (m, s) = (0.5 * (x + y), 0.5 * (x - y) * width);
        *a = (m + s) * gl;
        *b = (m - s) * gr;
    }
}

/// What `to_mono` makes of the pair.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mono {
    /// Their mean.
    Mix,
    /// The left channel.
    Left,
    /// The right channel.
    Right,
    /// Half their difference: what is panned in the centre (identical on both) cancels out.
    Difference,
}

impl Mono {
    pub fn from_u32(v: u32) -> Self {
        [Self::Mix, Self::Left, Self::Right, Self::Difference][(v as usize).min(3)]
    }
}

/// The pair made one signal, on both channels. With `Difference`, `bass` Hz (> 0): the mix below it is added back
/// (a Butterworth low-pass of order 4, zero-phase), since a mix's bass and kick sit in the centre too.
pub fn to_mono(chans: &mut [Vec<f32>], mode: Mono, bass: f64, rate: f64) {
    let [l, r, ..] = chans else { return };
    let mut out: Vec<f64> = l
        .iter()
        .zip(r.iter())
        .map(|(&a, &b)| {
            let (a, b) = (a as f64, b as f64);
            match mode {
                Mono::Mix => 0.5 * (a + b),
                Mono::Left => a,
                Mono::Right => b,
                Mono::Difference => 0.5 * (a - b),
            }
        })
        .collect();
    if mode == Mono::Difference && bass > 0.0 && bass < 0.5 * rate {
        let mut mid: Vec<f64> = l
            .iter()
            .zip(r.iter())
            .map(|(&a, &b)| 0.5 * (a as f64 + b as f64))
            .collect();
        let zpk = design::iir::iirfilter(
            design::Iir::Butterworth,
            4,
            design::Band::Lowpass,
            &[bass / (0.5 * rate)],
            0.0,
            0.0,
        );
        design::filter::sosfiltfilt(&design::iir::zpk2sos(&zpk), &mut mid);
        out.iter_mut().zip(mid).for_each(|(o, m)| *o += m);
    }
    for (v, (a, b)) in out.into_iter().zip(l.iter_mut().zip(r.iter_mut())) {
        *a = v as f32;
        *b = v as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> Vec<Vec<f32>> {
        vec![vec![1.0, 0.5], vec![0.25, -0.5]]
    }

    fn run(source: Source, width: f32, balance: f32) -> Vec<Vec<f32>> {
        let mut c = pair();
        apply(&mut c, source, width, balance);
        c
    }

    #[test]
    fn each_source_carries_what_it_says() {
        assert_eq!(run(Source::Both, 1.0, 0.0), pair());
        assert_eq!(
            run(Source::Left, 1.0, 0.0),
            vec![vec![1.0, 0.5], vec![1.0, 0.5]]
        );
        assert_eq!(
            run(Source::Right, 1.0, 0.0),
            vec![vec![0.25, -0.5], vec![0.25, -0.5]]
        );
        assert_eq!(
            run(Source::Swap, 1.0, 0.0),
            vec![vec![0.25, -0.5], vec![1.0, 0.5]]
        );
        assert_eq!(
            run(Source::Mono, 1.0, 0.0),
            vec![vec![0.625, 0.0], vec![0.625, 0.0]]
        );
        assert_eq!(
            run(Source::Side, 1.0, 0.0),
            vec![vec![0.375, 0.5], vec![0.375, 0.5]]
        );
    }

    #[test]
    fn width_and_balance() {
        assert_eq!(
            run(Source::Both, 0.0, 0.0),
            run(Source::Mono, 1.0, 0.0),
            "no width is mono"
        );
        let wide = run(Source::Both, 2.0, 0.0);
        assert_eq!(
            wide,
            vec![vec![1.375, 1.0], vec![-0.125, -1.0]],
            "the side doubled, the mid kept"
        );
        let left = run(Source::Both, 1.0, -1.0);
        assert_eq!(
            left,
            vec![vec![1.0, 0.5], vec![0.0, 0.0]],
            "all to the left: the right silent"
        );
        let mut mono = vec![vec![0.3f32, -0.2]];
        apply(&mut mono, Source::Side, 2.0, 0.5);
        assert_eq!(mono, vec![vec![0.3, -0.2]], "a mono sound is left as it is");
    }

    #[test]
    fn to_mono_mix_one_or_difference() {
        let run = |m: Mono| {
            let mut c = pair();
            to_mono(&mut c, m, 0.0, 48000.0);
            c
        };
        assert_eq!(run(Mono::Mix), vec![vec![0.625, 0.0], vec![0.625, 0.0]]);
        assert_eq!(run(Mono::Left), vec![vec![1.0, 0.5], vec![1.0, 0.5]]);
        assert_eq!(run(Mono::Right), vec![vec![0.25, -0.5], vec![0.25, -0.5]]);
        assert_eq!(
            run(Mono::Difference),
            vec![vec![0.375, 0.5], vec![0.375, 0.5]]
        );
        let mut mono = vec![vec![0.3f32, -0.2]];
        to_mono(&mut mono, Mono::Difference, 0.0, 48000.0);
        assert_eq!(mono, vec![vec![0.3, -0.2]], "a mono sound is left as it is");
    }

    #[test]
    fn the_difference_takes_out_the_centre_and_keeps_its_bass_if_asked() {
        // a voice in the centre (1 kHz on both), a guitar on the left (3 kHz), a bass in the centre (60 Hz)
        let fs = 48000.0;
        let tone = |f: f64, i: usize| (2.0 * std::f64::consts::PI * f * i as f64 / fs).sin() as f32;
        let n = 48000;
        let l: Vec<f32> = (0..n)
            .map(|i| 0.5 * tone(1000.0, i) + 0.3 * tone(3000.0, i) + 0.4 * tone(60.0, i))
            .collect();
        let r: Vec<f32> = (0..n)
            .map(|i| 0.5 * tone(1000.0, i) + 0.4 * tone(60.0, i))
            .collect();
        let amp = |x: &[f32], f: f64| {
            let (mut c, mut s) = (0.0, 0.0);
            for (i, &v) in x.iter().enumerate().take(n - 4800).skip(4800) {
                let w = 2.0 * std::f64::consts::PI * f * i as f64 / fs;
                c += v as f64 * w.cos();
                s += v as f64 * w.sin();
            }
            2.0 * (c * c + s * s).sqrt() / (n - 9600) as f64
        };
        let mut c = vec![l.clone(), r.clone()];
        to_mono(&mut c, Mono::Difference, 0.0, fs);
        assert!(amp(&c[0], 1000.0) < 1e-4, "the voice is gone");
        assert!(amp(&c[0], 60.0) < 1e-4, "the bass too");
        assert!(
            (amp(&c[0], 3000.0) - 0.15).abs() < 1e-3,
            "the guitar stays, halved"
        );
        let mut c = vec![l, r];
        to_mono(&mut c, Mono::Difference, 150.0, fs);
        assert!(amp(&c[0], 1000.0) < 2e-3, "the voice still gone");
        assert!(
            (amp(&c[0], 60.0) - 0.4).abs() < 0.02,
            "the bass kept: {}",
            amp(&c[0], 60.0)
        );
        assert_eq!(c[0], c[1]);
    }
}
