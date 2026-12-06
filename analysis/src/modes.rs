// modes.rs — the a_* C ABI of the empirical mode decomposition (tfr::emd): the modes of a stretch of signal, their
// estimated work beforehand, a summary per mode (level and mean instantaneous frequency), and the Hilbert-Huang
// spectrum of the modes on a view's grid. The worker keeps the modes of the visible range and draws from them.
//
// Settings as codes: `kind` 0 EMD, 1 EEMD, 2 CEEMDAN; `sift` 0 Rilling et al.'s criterion, 1 a fixed number `k` of
// siftings, 2 Huang's S-number `k`; `max_modes` 0 for as many as the signal has; `trials` and `noise` (ε, relative
// to the signal's standard deviation) for the noise-assisted kinds, their noises seeded (the same modes each time).

use crate::{grid, levels};
use tfr::emd::{self, Emd, Modes, Stop};

/// The noises' seed: a decomposition is deterministic.
const SEED: u64 = 0x0A0E_D170;

/// The decomposition of these settings.
pub fn emd(sift: u32, k: u32, max_modes: u32) -> Emd {
    let k = k.clamp(1, 1000) as usize;
    let stop = match sift {
        0 => Stop::RILLING,
        2 => Stop::SNumber(k),
        _ => Stop::Fixed(k),
    };
    Emd {
        stop,
        max_modes: max_modes as usize,
        // Rilling's criterion may never be met on noise: bounded (emd.m's MAXITERATIONS is 2000)
        max_siftings: 400,
        ..Emd::default()
    }
}

/// The modes of `x`.
pub fn decompose(
    x: &[f64],
    kind: u32,
    sift: u32,
    k: u32,
    max_modes: u32,
    trials: u32,
    noise: f64,
) -> Modes {
    let e = emd(sift, k, max_modes);
    let trials = trials.clamp(1, 1000) as usize;
    let noise = noise.clamp(1e-4, 4.0);
    match kind {
        1 => e.eemd(x, trials, noise, SEED),
        2 => e.ceemdan(x, trials, noise, SEED),
        _ => e.decompose(x),
    }
}

/// The work of a decomposition, in samples × siftings (the unit the worker times): about log2(n) − 1 modes of
/// `k` siftings (Rilling's criterion: 30 on average, more on noise), times the trials (CEEMDAN: twice, the
/// noises' own decompositions and then the local means).
pub fn work(n: usize, kind: u32, sift: u32, k: u32, max_modes: u32, trials: u32) -> f64 {
    let n = n.max(2) as f64;
    let mut modes = n.log2() - 1.0;
    if max_modes > 0 {
        modes = modes.min(max_modes as f64);
    }
    let siftings = match sift {
        0 => 30.0,
        2 => k as f64 + 4.0,
        _ => k as f64,
    };
    let trials = trials.max(1) as f64;
    let factor = match kind {
        1 => trials,
        2 => 2.0 * trials + 1.0,
        _ => 1.0,
    };
    n * modes * siftings * factor
}

/// The modes of `n` samples at `x` (see the module's codes): `rows` (the IMFs, then the residue) of `n` f32,
/// allocated here (the caller frees them with a_free(ptr, rows * n * 4)); their count written at `rows`.
///
/// # Safety
/// `x` must hold `n` f32 and `rows` one u32.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_emd(
    x: *const f32,
    n: usize,
    kind: u32,
    sift: u32,
    k: u32,
    max_modes: u32,
    trials: u32,
    noise: f64,
    rows: *mut u32,
) -> *mut f32 {
    let xs: Vec<f64> = std::slice::from_raw_parts(x, n)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let m = decompose(&xs, kind, sift, k, max_modes, trials, noise);
    let mut out: Vec<f32> = m
        .imfs
        .iter()
        .chain(std::iter::once(&m.residue))
        .flatten()
        .map(|&v| v as f32)
        .collect();
    *rows = (m.imfs.len() + 1) as u32;
    out.shrink_to_fit();
    let ptr = out.as_mut_ptr();
    std::mem::forget(out);
    ptr
}

/// The estimated work of a_emd with these settings (see `work`).
#[no_mangle]
pub extern "C" fn a_emd_work(
    n: usize,
    kind: u32,
    sift: u32,
    k: u32,
    max_modes: u32,
    trials: u32,
) -> f64 {
    work(n, kind, sift, k, max_modes, trials)
}

/// A summary of each of `rows` modes of `n` samples at `modes`, from sample `a` for `len` samples (the visible part):
/// its RMS level, then its mean instantaneous frequency in Hz (weighted by the instantaneous energy, over the whole
/// mode; 0 for the last row, the residue) → 2 × rows f32 at `out`.
///
/// # Safety
/// `modes` must hold `rows * n` f32 and `out` 2 × rows f32.
#[no_mangle]
pub unsafe extern "C" fn a_emd_info(
    modes: *const f32,
    rows: usize,
    n: usize,
    a: usize,
    len: usize,
    rate: f64,
    out: *mut f32,
) {
    let all = std::slice::from_raw_parts(modes, rows * n);
    let o = std::slice::from_raw_parts_mut(out, 2 * rows);
    let (a, b) = (a.min(n), (a + len).min(n));
    for r in 0..rows {
        let m: Vec<f64> = all[r * n..(r + 1) * n].iter().map(|&v| v as f64).collect();
        let visible = &m[a..b];
        let rms = (visible.iter().map(|v| v * v).sum::<f64>() / visible.len().max(1) as f64).sqrt();
        let hz = if r + 1 == rows {
            0.0
        } else {
            let (amp, omega) = emd::instantaneous(&m);
            let (mut num, mut den) = (0.0, 0.0);
            for (e, w) in amp[a..b].iter().map(|v| v * v).zip(&omega[a..b]) {
                num += e * w.max(0.0);
                den += e;
            }
            if den > 0.0 {
                num / den * rate / (2.0 * core::f64::consts::PI)
            } else {
                0.0
            }
        };
        o[2 * r] = rms as f32;
        o[2 * r + 1] = hz as f32;
    }
}

/// The Hilbert-Huang spectrum of `rows` IMFs (the residue left out) of `n` samples at `modes`, whose first sample is
/// at time `start` (samples), on the grid of [t0, t1) × the frequency axis (as a_tile) → `height * cols` levels at
/// `out` (0..255 between floor_db and top_db; row 0 = top). Returns 0, or -1 on a bad grid.
///
/// # Safety
/// `modes` must hold `rows * n` f32 and `out` `height * cols` bytes.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_hht(
    modes: *const f32,
    rows: usize,
    n: usize,
    start: f64,
    t0: f64,
    t1: f64,
    cols: usize,
    rate: f64,
    height: usize,
    fmin: f64,
    fmax: f64,
    scale: u32,
    floor_db: f32,
    top_db: f32,
    out: *mut u8,
) -> i32 {
    if cols == 0 || height == 0 || t1 <= t0 {
        return -1;
    }
    let all = std::slice::from_raw_parts(modes, rows * n);
    let imfs: Vec<Vec<f64>> = all
        .chunks_exact(n.max(1))
        .map(|m| m.iter().map(|&v| v as f64).collect())
        .collect();
    let g = grid(t0, t1, cols, height, rate, fmin, fmax, scale, 4096);
    let energy = emd::hilbert_spectrum(&imfs, start, &g);
    levels(
        &energy,
        floor_db,
        top_db,
        std::slice::from_raw_parts_mut(out, cols * height),
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_their_spectrum_through_the_abi() {
        // two tones a decade apart at 8 kHz: two modes at their frequencies, then their HHT rows
        let (n, rate) = (8000, 8000.0);
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / rate;
                (0.5 * (2.0 * core::f64::consts::PI * 1000.0 * t).sin()
                    + 0.3 * (2.0 * core::f64::consts::PI * 100.0 * t).sin()) as f32
            })
            .collect();
        let mut rows = 0u32;
        let ptr = unsafe { a_emd(x.as_ptr(), n, 0, 1, 10, 0, 1, 0.2, &mut rows) };
        let rows = rows as usize;
        let modes = unsafe { std::slice::from_raw_parts(ptr, rows * n) }.to_vec();
        unsafe { crate::a_free(ptr as *mut u8, rows * n * 4) };
        let back: Vec<f32> = (0..n)
            .map(|i| (0..rows).map(|r| modes[r * n + i]).sum())
            .collect();
        assert!(x.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-5));
        let mut info = vec![0f32; 2 * rows];
        unsafe { a_emd_info(modes.as_ptr(), rows, n, 1000, 6000, rate, info.as_mut_ptr()) };
        assert!(
            (info[1] - 1000.0).abs() < 10.0 && (info[0] - 0.5 / 2f32.sqrt()).abs() < 0.01,
            "{info:?}"
        );
        assert!((info[3] - 100.0).abs() < 5.0, "{info:?}");
        let (cols, h) = (20, 80);
        let mut out = vec![0u8; cols * h];
        let r = unsafe {
            a_hht(
                modes.as_ptr(),
                rows - 1,
                n,
                0.0,
                0.0,
                n as f64,
                cols,
                rate,
                h,
                0.0,
                4000.0,
                0,
                -60.0,
                0.0,
                out.as_mut_ptr(),
            )
        };
        assert_eq!(r, 0);
        let row = |f: f64| ((1.0 - f / 4000.0) * h as f64).floor() as usize;
        for c in 3..cols - 3 {
            assert!(
                out[row(1000.0) * cols + c] > 200 && out[row(100.0) * cols + c] > 180,
                "column {c}"
            );
        }
        assert!(work(48000, 2, 1, 10, 0, 20) > 40.0 * work(48000, 0, 1, 10, 0, 1));
    }
}
