//! Several notes at once for the page (a_notes): the notes of a stretch of sound where several sound together (a
//! piano, a guitar), by tfr::multipitch. Drawn over the spectrogram by the "Notes, several at once"
//! representation (method 15, the worker's own, as pYIN's) and written as a MIDI file.

use tfr::multipitch::{transcribe, Multipitch};

/// Values written per note.
pub const PER_NOTE: usize = 6;

/// # Safety
/// `x` holds `len` f32; `out` holds 6 × `cap` f64, per note: its start and end in samples from the start of `x`,
/// its MIDI number, its pitch as fitted (fractional MIDI), its loudest level (dB) and its inharmonicity B; `info`
/// holds 3 f64: the tuning (cents from A4 = 440 Hz), the frames analysed and the notes found (which may be more
/// than `cap`). The notes looked for are `lo` … `hi` (MIDI), a note starts `floor_db` dB under the loudest note
/// around it (negative), `stiff` ≠ 0 fits each note's inharmonicity, `a4` is the A4 the keys are named from in
/// Hz, or 0 for the instrument's own (within a quarter tone of 440 Hz).
/// Returns the notes written (at most `cap`, by start), or −1 if the rate is not positive, the range is not
/// lo ≤ hi ≤ 127, the floor is not a negative number or the A4 is neither 0 nor within an octave of 440 Hz.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_notes(
    x: *const f32,
    len: usize,
    rate: f64,
    lo: u32,
    hi: u32,
    floor_db: f64,
    stiff: u32,
    a4: f64,
    out: *mut f64,
    cap: usize,
    info: *mut f64,
) -> i32 {
    // comparisons that a NaN fails too
    let positive = rate > 0.0 && rate.is_finite();
    let floor = floor_db < 0.0; // a NaN fails it too
    if !positive || lo > hi || hi > 127 || !floor || !crate::pitch::a4_ok(a4) {
        return -1;
    }
    let xs: Vec<f64> = std::slice::from_raw_parts(x, len)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let p = Multipitch {
        lo: lo as u8,
        hi: hi as u8,
        floor_db: floor_db.max(-60.0),
        stiff: stiff != 0,
        a4: (a4 > 0.0).then_some(a4),
        ..Multipitch::new(rate)
    };
    let t = transcribe(&xs, rate, &p);
    std::slice::from_raw_parts_mut(info, 3).copy_from_slice(&[
        t.tuning,
        t.frames as f64,
        t.notes.len() as f64,
    ]);
    let n = t.notes.len().min(cap);
    let notes = std::slice::from_raw_parts_mut(out, n * PER_NOTE);
    for (o, nt) in notes.as_chunks_mut::<PER_NOTE>().0.iter_mut().zip(&t.notes) {
        o.copy_from_slice(&[
            nt.start.min(len) as f64,
            nt.end.min(len) as f64,
            nt.midi as f64,
            nt.pitch,
            nt.level,
            nt.stiffness,
        ]);
    }
    n as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use tfr::signals;

    #[test]
    fn a_chord_through_the_abi() {
        // A3, C♯4 and E4 struck together at 0.2 s (22.05 kHz): three notes, each start within 25 ms
        let rate = 22050.0;
        let mut x = vec![0f32; 26460];
        for (i, m) in [57.0f64, 61.0, 64.0].into_iter().enumerate() {
            let f0 = 440.0 * 2f64.powf((m - 69.0) / 12.0) / rate;
            let s = signals::string(x.len() - 4410, f0, 0.0, 1.5 * rate, 0.3, 7 + i as u64);
            x[4410..]
                .iter_mut()
                .zip(&s)
                .for_each(|(o, v)| *o += *v as f32);
        }
        let (mut out, mut info) = (vec![0f64; PER_NOTE * 64], [0f64; 3]);
        let a4 = std::cell::Cell::new(0.0);
        let call = |x: &[f32], lo, hi, floor, out: &mut [f64], cap, info: &mut [f64; 3]| unsafe {
            a_notes(
                x.as_ptr(),
                x.len(),
                rate,
                lo,
                hi,
                floor,
                1,
                a4.get(),
                out.as_mut_ptr(),
                cap,
                info.as_mut_ptr(),
            )
        };
        let n = call(&x, 45, 88, -20.0, &mut out, 64, &mut info) as usize;
        assert_eq!(n as f64, info[2]);
        assert!(info[0].abs() < 3.0 && info[1] > 0.0, "{info:?}");
        let notes = out[..n * PER_NOTE].as_chunks::<PER_NOTE>().0;
        for m in [57.0, 61.0, 64.0] {
            let found = notes.iter().find(|n| n[2] == m).expect("the note");
            assert!((found[0] / rate - 0.2).abs() < 0.025, "{found:?}");
            assert!(found[1] > found[0] && found[1] <= x.len() as f64);
            assert!((found[3] - m).abs() < 0.05 && found[4].is_finite());
        }
        // no more than the room given; settings that cannot be are refused
        assert_eq!(call(&x, 45, 88, -20.0, &mut out, 1, &mut info), 1);
        assert_eq!(info[2], n as f64);
        assert_eq!(call(&x, 88, 45, -20.0, &mut out, 64, &mut info), -1);
        assert_eq!(call(&x, 45, 200, -20.0, &mut out, 64, &mut info), -1);
        assert_eq!(call(&x, 45, 88, f64::NAN, &mut out, 64, &mut info), -1);
        // told A4 = 466.16 Hz (a semitone up), the same chord is named a semitone down, on a grid 100 cents over
        // 440 Hz's
        a4.set(440.0 * 2f64.powf(1.0 / 12.0));
        let n = call(&x, 45, 88, -20.0, &mut out, 64, &mut info) as usize;
        let named = out[..n * PER_NOTE].as_chunks::<PER_NOTE>().0;
        let keys: Vec<f64> = named.iter().map(|n| n[2]).collect();
        assert!(
            [56.0, 60.0, 63.0].iter().all(|k| keys.contains(k)),
            "{keys:?}"
        );
        assert!((info[0] - 100.0).abs() < 3.0, "{}", info[0]);
        a4.set(30.0);
        assert_eq!(call(&x, 45, 88, -20.0, &mut out, 64, &mut info), -1);
        a4.set(0.0);
        // nothing in silence, nothing in no sound at all
        assert_eq!(
            call(&[0f32; 4000], 21, 108, -20.0, &mut out, 64, &mut info),
            0
        );
        assert_eq!(call(&[], 21, 108, -20.0, &mut out, 64, &mut info), 0);
    }
}
