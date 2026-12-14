//! Tempo and beats for the page (a_beats): the tempo of a stretch of sound and the samples its beats fall on, drawn
//! as a grid over the time views (the Markers tab's Tempo).

use tfr::beat::{track, Beat};

/// # Safety
/// `x` holds `len` f32; `out_beats` holds `cap` u32 (the beats, in samples from the start of `x`, rising); `out`
/// holds 2 f64: the tempo the beats were sought at and the tempo of the beats found, beats per minute (0: none).
/// Returns the number of beats written (at most `cap`), or −1 if the frame is not a power of two ≥ 64, the hop is
/// 0 or the rate is not positive.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_beats(
    x: *const f32,
    len: usize,
    rate: f64,
    frame: usize,
    hop: usize,
    start_bpm: f64,
    out_beats: *mut u32,
    cap: usize,
    out: *mut f64,
) -> i32 {
    // a comparison that a NaN fails too
    let positive = |v: f64| v > 0.0 && v.is_finite();
    if !frame.is_power_of_two() || frame < 64 || hop == 0 || !positive(rate) || !positive(start_bpm)
    {
        return -1;
    }
    let xs: Vec<f64> = std::slice::from_raw_parts(x, len)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let mut p = Beat::new(frame, hop);
    p.start_bpm = start_bpm;
    let r = track(&xs, rate, &p);
    std::slice::from_raw_parts_mut(out, 2).copy_from_slice(&[r.tempo, r.bpm]);
    let n = r.beats.len().min(cap);
    let beats = std::slice::from_raw_parts_mut(out_beats, n);
    for (o, b) in beats.iter_mut().zip(&r.beats) {
        *o = (b * hop).min(len) as u32;
    }
    n as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_track_through_the_abi() {
        // a click (a few samples of alternating sign) every half second at 44.1 kHz: 120 beats per minute
        let rate = 44100.0;
        let mut x = vec![0f32; 44100 * 12];
        for k in 0..23 {
            for i in 0..64 {
                x[11025 + k * 22050 + i] =
                    if i % 2 == 0 { 0.7 } else { -0.7 } * (1.0 - i as f32 / 64.0);
            }
        }
        let (mut beats, mut out) = (vec![0u32; 64], [0f64; 2]);
        let call = |frame: usize, hop: usize, beats: &mut [u32], out: &mut [f64; 2]| unsafe {
            a_beats(
                x.as_ptr(),
                x.len(),
                rate,
                frame,
                hop,
                120.0,
                beats.as_mut_ptr(),
                beats.len(),
                out.as_mut_ptr(),
            )
        };
        let n = call(2048, 512, &mut beats, &mut out) as usize;
        assert!((20..=23).contains(&n), "{n} beats");
        assert!((out[1] / 120.0 - 1.0).abs() < 0.005, "{} BPM", out[1]);
        assert!((out[0] / 120.0 - 1.0).abs() < 0.04, "{} BPM", out[0]);
        // each beat within two hops of a click
        for b in &beats[..n] {
            let d = (*b as i64 - 11025).rem_euclid(22050);
            assert!(d.min(22050 - d) <= 1024, "a beat at sample {b}");
        }
        // no more than the room given; settings that cannot be
        assert_eq!(call(2048, 512, &mut beats[..4], &mut out), 4);
        assert_eq!(call(2000, 512, &mut beats, &mut out), -1);
        assert_eq!(call(2048, 0, &mut beats, &mut out), -1);
    }
}
