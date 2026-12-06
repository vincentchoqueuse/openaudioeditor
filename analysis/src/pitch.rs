//! pYIN for the page (a_pyin): the F0 path of a stretch of sound and its notes, drawn over the spectrogram by the
//! "Pitch and notes" representation (method 12, the worker's own: a spectrogram tile, then this).

use tfr::pitch::{notes, pyin, Pyin};

/// Frames pyin gives for `len` samples with this hop (frames centred on t·hop).
pub fn frames(len: usize, frame: usize, hop: usize) -> usize {
    1 + (len + 2 * (frame / 2) - frame) / hop.max(1)
}

/// # Safety
/// `x` holds `len` f32; `f0` and `vp` hold frames(len, frame, hop) f32; `out_notes` holds 4 × `cap` f32
/// (start frame, end frame, MIDI, median pitch in fractional MIDI); `n_notes` one u32.
/// Returns the number of frames, or −1 if the settings cannot be (fmax > rate / 2, a frame too short for fmin).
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
    f0: *mut f32,
    vp: *mut f32,
    out_notes: *mut f32,
    cap: usize,
    n_notes: *mut u32,
) -> i32 {
    if !(fmin > 0.0 && fmin < fmax && fmax <= rate / 2.0)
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
    let ns = notes(&t, min_note_frames);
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
        let n = frames(x.len(), 2048, 512);
        let (mut f0, mut vp, mut nt, mut k) =
            (vec![0f32; n], vec![0f32; n], vec![0f32; 4 * 8], 0u32);
        let r = unsafe {
            a_pyin(
                x.as_ptr(),
                x.len(),
                rate,
                65.0,
                2000.0,
                2048,
                512,
                5,
                f0.as_mut_ptr(),
                vp.as_mut_ptr(),
                nt.as_mut_ptr(),
                8,
                &mut k,
            )
        };
        assert_eq!(r as usize, n);
        assert!((f0[n / 2] / 440.0 - 1.0).abs() < 0.004, "{}", f0[n / 2]);
        assert_eq!((k, nt[2]), (1, 69.0));
        assert_eq!(
            unsafe {
                a_pyin(
                    x.as_ptr(),
                    x.len(),
                    rate,
                    30.0,
                    2000.0,
                    1024,
                    256,
                    5,
                    f0.as_mut_ptr(),
                    vp.as_mut_ptr(),
                    nt.as_mut_ptr(),
                    8,
                    &mut k,
                )
            },
            -1
        );
    }
}
