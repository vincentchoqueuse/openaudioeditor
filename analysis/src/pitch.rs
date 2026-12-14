//! pYIN for the page (a_pyin): the F0 path of a stretch of sound and its notes, drawn over the spectrogram by the
//! "Pitch and notes" representation (method 12, the worker's own: a spectrogram tile, then this).

use tfr::pitch::{notes_at, pyin, tuning, Pyin};

/// An A4 the page may give, in Hz: 0 (to be found), or a pitch within an octave of 440.
pub fn a4_ok(a4: f64) -> bool {
    a4 == 0.0 || (a4 > 220.0 && a4 < 880.0)
}

/// Frames pyin gives for `len` samples with this hop (frames centred on t·hop).
pub fn frames(len: usize, frame: usize, hop: usize) -> usize {
    1 + (len + 2 * (frame / 2) - frame) / hop.max(1)
}

/// # Safety
/// `x` holds `len` f32; `f0` and `vp` hold frames(len, frame, hop) f32; `out_notes` holds 4 × `cap` f32
/// (start frame, end frame, MIDI, median pitch in fractional MIDI re 440 Hz); `n_notes` one u32; `grid` one f64:
/// the tuning of the grid the notes are cut and named on, in cents from A4 = 440 Hz. `a4`: that A4 in Hz, or 0 for
/// the path's own tuning (within a quarter tone of 440 Hz).
/// Returns the number of frames, or −1 if the settings cannot be (fmax > rate / 2, a frame too short for fmin, an
/// A4 that is neither 0 nor within an octave of 440 Hz).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_pyin(
    x: *const f32,
    len: usize,
    rate: f64,
    fmin: f64,
    fmax: f64,
    frame: usize,
    hop: usize,
    min_note_frames: usize,
    a4: f64,
    f0: *mut f32,
    vp: *mut f32,
    out_notes: *mut f32,
    cap: usize,
    n_notes: *mut u32,
    grid: *mut f64,
) -> i32 {
    if !a4_ok(a4)
        || !(fmin > 0.0 && fmin < fmax && fmax <= rate / 2.0)
        || frame < 64
        || hop == 0
        || (rate / fmin).ceil() as usize >= frame
    {
        return -1;
    }
    let xs: Vec<f64> = std::slice::from_raw_parts(x, len)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let mut p = Pyin::new(fmin, fmax, frame);
    p.hop = hop;
    let t = pyin(&xs, rate, &p);
    let n = t.f0.len();
    let (fo, vo) = (
        std::slice::from_raw_parts_mut(f0, n),
        std::slice::from_raw_parts_mut(vp, n),
    );
    for i in 0..n {
        fo[i] = t.f0[i] as f32;
        vo[i] = t.voiced_prob[i] as f32;
    }
    let cents = if a4 > 0.0 {
        1200.0 * (a4 / 440.0).log2()
    } else {
        tuning(&t)
    };
    *grid = cents;
    let ns = notes_at(&t, min_note_frames, 440.0 * 2f64.powf(cents / 1200.0));
    let out = std::slice::from_raw_parts_mut(out_notes, cap * 4);
    for (o, nt) in out.as_chunks_mut::<4>().0.iter_mut().zip(&ns) {
        o.copy_from_slice(&[
            nt.start as f32,
            nt.end as f32,
            nt.midi as f32,
            nt.pitch as f32,
        ]);
    }
    *n_notes = ns.len().min(cap) as u32;
    n as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_through_the_abi() {
        let rate = 44100.0;
        let x: Vec<f32> = (0..22050)
            .map(|i| (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate).sin() as f32 * 0.5)
            .collect();
        // (frames or −1, f0 at the middle, notes, the first note's key and pitch, the grid's tuning)
        let call = |fmin: f64, frame: usize, a4: f64| {
            let n = frames(x.len(), frame, frame / 4);
            let (mut f0, mut vp, mut nt) = (vec![0f32; n], vec![0f32; n], vec![0f32; 4 * 8]);
            let (mut k, mut grid) = (0u32, 9.0f64);
            let r = unsafe {
                a_pyin(
                    x.as_ptr(),
                    x.len(),
                    rate,
                    fmin,
                    2000.0,
                    frame,
                    frame / 4,
                    5,
                    a4,
                    f0.as_mut_ptr(),
                    vp.as_mut_ptr(),
                    nt.as_mut_ptr(),
                    8,
                    &mut k,
                    &mut grid,
                )
            };
            (r, f0[n / 2], k, nt[2], nt[3], grid)
        };
        // 440 Hz: A4, the tuning found within 2 cents of 440
        let (r, f0, k, key, _, grid) = call(65.0, 2048, 0.0);
        assert_eq!(r as usize, frames(x.len(), 2048, 512));
        assert!((f0 / 440.0 - 1.0).abs() < 0.004, "{f0}");
        assert_eq!((k, key), (1, 69.0));
        assert!(grid.abs() < 2.0, "{grid}");
        // told A4 = 415 Hz, the same tone is the key above (A♯4), its pitch still 69 in semitones of 440 Hz
        let (_, _, k, key, pitch, grid) = call(65.0, 2048, 415.0);
        assert_eq!((k, key), (1, 70.0));
        assert!(
            (grid + 101.2).abs() < 0.1 && (pitch - 69.0).abs() < 0.05,
            "{grid} {pitch}"
        );
        // refused: a frame too short for the lowest note, an A4 that cannot be
        assert_eq!(call(30.0, 1024, 0.0).0, -1);
        assert_eq!(call(65.0, 2048, 50.0).0, -1);
        assert_eq!(call(65.0, 2048, f64::NAN).0, -1);
    }
}
