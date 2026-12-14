// dsp/silence.rs — the silences of a range found and shortened (the Remove silences effect). A silence is a stretch
// where no channel reaches the threshold, at least a minimum time long: it is cut down to the pause left, the two
// sides joined by a short crossfade taken inside the silence, so every sample of the sound around it is given back
// as it was. The range gets shorter: the only effect that changes a length.

/// The crossfade joining the two sides of a cut, seconds. Twice that is the shortest pause left.
const JOIN: f64 = 0.005;

/// The silences of `chans`: the longest runs `[start, end)` where every channel stays under `thr` (linear
/// amplitude), those at least `min` frames long.
pub fn find(chans: &[Vec<f32>], thr: f32, min: usize) -> Vec<(usize, usize)> {
    let n = chans.iter().map(|c| c.len()).min().unwrap_or(0);
    let quiet = |i: usize| chans.iter().all(|c| c[i].abs() < thr);
    let (mut out, mut start) = (Vec::new(), None);
    for i in 0..=n {
        match (i < n && quiet(i), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if i - s >= min.max(1) {
                    out.push((s, i));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Shortens every silence of `chans` (under `thr_db` dBFS on every channel for `min_s` seconds or more) to `leave_s`
/// seconds, 10 ms at least. Inside the range the pause left is half from each side of the silence, crossfaded over
/// 5 ms; a silence at the very start or end keeps the side that touches the sound. Returns how many were shortened.
pub fn remove(chans: &mut [Vec<f32>], rate: u32, thr_db: f32, min_s: f32, leave_s: f32) -> usize {
    let n = chans.iter().map(|c| c.len()).min().unwrap_or(0);
    let fs = rate as f64;
    let join = ((JOIN * fs).round() as usize).max(1);
    let leave = ((leave_s.max(0.0) as f64 * fs).round() as usize).max(2 * join);
    let min = ((min_s.max(0.0) as f64 * fs).round() as usize).max(1);
    // (first frame cut, first frame kept again, frames crossfaded before the cut)
    let cuts: Vec<(usize, usize, usize)> = find(chans, super::db2lin(thr_db), min)
        .into_iter()
        .filter(|&(s, e)| e - s > leave)
        .map(|(s, e)| match (s == 0, e == n) {
            (true, _) => (0, e - leave, 0),
            (false, true) => (s + leave, n, 0),
            _ => (s + leave / 2, e - (leave - leave / 2), join),
        })
        .collect();
    if cuts.is_empty() {
        return 0;
    }
    for c in chans.iter_mut() {
        let mut out = Vec::with_capacity(n);
        let mut at = 0;
        for &(a, b, x) in &cuts {
            out.extend_from_slice(&c[at..a - x]);
            // the last frames before the cut fade into the last frames of what is cut
            for i in 0..x {
                let w = (i + 1) as f32 / (x + 1) as f32;
                out.push(c[a - x + i] * (1.0 - w) + c[b - x + i] * w);
            }
            at = b;
        }
        out.extend_from_slice(&c[at..n]);
        *c = out;
    }
    cuts.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: u32 = 8000;

    fn tone(n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| 0.5 * (i as f32 * 0.37 + 0.6).sin())
            .collect()
    }

    /// A second of tone, `gap` seconds at `floor`, a second of tone.
    fn spoken(gap: f32, floor: f32) -> Vec<f32> {
        let mut x = tone(8000);
        x.extend((0..(gap * 8000.0) as usize).map(|i| if i % 2 == 0 { floor } else { -floor }));
        x.extend(tone(8000));
        x
    }

    #[test]
    fn a_silence_is_shortened_and_the_sound_around_it_is_untouched() {
        let mut x = vec![spoken(2.0, 0.0)];
        assert_eq!(remove(&mut x, FS, -40.0, 0.5, 0.2), 1);
        // 1 s + 0.2 s + 1 s, to the sample; both tones as they were
        assert_eq!(x[0].len(), 8000 + 1600 + 8000);
        assert_eq!(x[0][..8000], tone(8000)[..]);
        assert_eq!(x[0][9600..], tone(8000)[..]);
        assert!(x[0][8000..9600].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_short_pause_and_a_tone_are_left_as_they_are() {
        // 0.3 s is under the half second asked for
        let mut x = vec![spoken(0.3, 0.0)];
        let before = x.clone();
        assert_eq!(remove(&mut x, FS, -40.0, 0.5, 0.2), 0);
        assert_eq!(x, before);
        // a low tone passes under the threshold at each zero crossing, never for long
        let mut low = vec![(0..16000)
            .map(|i| 0.5 * (i as f32 * 0.016).sin())
            .collect::<Vec<f32>>()];
        let before = low.clone();
        assert_eq!(remove(&mut low, FS, -40.0, 0.05, 0.0), 0);
        assert_eq!(low, before);
    }

    #[test]
    fn the_noise_floor_is_a_silence_and_the_joint_makes_no_step() {
        // a floor at −60 dBFS under a −40 dBFS threshold; the pause left stays within the floor
        let mut x = vec![spoken(1.0, 0.001)];
        assert_eq!(remove(&mut x, FS, -40.0, 0.5, 0.1), 1);
        assert_eq!(x[0].len(), 8000 + 800 + 8000);
        assert!(x[0][8000..8800].iter().all(|v| v.abs() <= 0.001 + 1e-9));
        // above the floor: nothing is a silence
        let mut y = vec![spoken(1.0, 0.001)];
        assert_eq!(remove(&mut y, FS, -70.0, 0.5, 0.1), 0);
    }

    #[test]
    fn the_start_and_the_end_keep_the_pause_beside_the_sound() {
        let mut x = vec![0.0; 8000];
        x.extend(tone(4000));
        x.extend(vec![0.0; 6000]);
        let mut x = vec![x];
        assert_eq!(remove(&mut x, FS, -40.0, 0.5, 0.25), 2);
        assert_eq!(x[0].len(), 2000 + 4000 + 2000);
        assert_eq!(x[0][2000..6000], tone(4000)[..]);
        // a range that is all silence keeps one pause
        let mut z = vec![vec![0.0f32; 8000]];
        assert_eq!(remove(&mut z, FS, -40.0, 0.5, 0.25), 1);
        assert_eq!(z[0].len(), 2000);
    }

    #[test]
    fn every_channel_must_be_quiet_and_all_keep_one_length() {
        let (l, mut r) = (spoken(2.0, 0.0), spoken(2.0, 0.0));
        let mut both = vec![l.clone(), r.clone()];
        assert_eq!(remove(&mut both, FS, -40.0, 0.5, 0.2), 1);
        assert_eq!(both[0].len(), both[1].len());
        // the right channel goes on through the left's pause: no silence
        r[8000..24000].copy_from_slice(&tone(16000));
        let mut one = vec![l, r];
        assert_eq!(remove(&mut one, FS, -40.0, 0.5, 0.2), 0);
        assert_eq!(one[0].len(), 32000);
    }

    #[test]
    fn at_least_ten_milliseconds_are_left() {
        let mut x = vec![spoken(2.0, 0.0)];
        assert_eq!(remove(&mut x, FS, -40.0, 0.5, 0.0), 1);
        assert_eq!(x[0].len(), 8000 + 80 + 8000);
        assert!(x[0].iter().all(|v| v.is_finite()));
    }
}
