// inst.rs — a_inst: the instantaneous amplitude and frequency of a stretch of signal (tfr::demod), as a view draws
// them: per screen column, the (band-passed) signal's min and max, the amplitude's max, and the mean frequency
// weighted by the energy. Method 0: the analytic signal (Hilbert); 1: the Teager-Kaiser operator (DESA-1). A band
// [lo, hi] (cycles / sample, within 0..0.5) picks one component first; the whole band leaves the signal as it is.

use core::f64::consts::PI;
use tfr::demod;

/// A column holds no frequency when its mean energy is this far under the stretch's peak (80 dB).
const SILENCE: f64 = 1e-8;

/// The view of `x` from sample `off` for `len` samples, on `bins` columns → `bins × 4` values: the signal's min
/// and max, the amplitude's max, the frequency in cycles / sample (NaN where the column is silent or the method
/// undefined); then the stretch's peak amplitude. `x` is wider than the view so its ends, less sure, stay outside.
pub fn summary(
    x: &[f64],
    method: u32,
    lo: f64,
    hi: f64,
    off: usize,
    len: usize,
    bins: usize,
) -> (Vec<f32>, f64) {
    let (lo, hi) = (lo.clamp(0.0, 0.5), hi.clamp(0.0, 0.5));
    let banded = (lo > 0.0 || hi < 0.5) && hi > lo;
    let (sig, amp, omega) = if method == 1 {
        let s: Vec<f64> = if banded {
            demod::band_analytic(x, 2.0 * PI * lo, 2.0 * PI * hi)
                .iter()
                .map(|z| z.re)
                .collect()
        } else {
            x.to_vec()
        };
        let (a, w) = demod::desa1(&s);
        (s, a, w)
    } else {
        let z = if banded {
            demod::band_analytic(x, 2.0 * PI * lo, 2.0 * PI * hi)
        } else {
            tfr::emd::analytic(x)
        };
        let (a, w) = demod::polar(&z);
        (z.iter().map(|v| v.re).collect(), a, w)
    };
    let (a, b) = (off.min(x.len()), (off + len).min(x.len()));
    let len = b - a;
    let peak = amp[a..b]
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |m, &v| m.max(v));
    let mut out = vec![0.0f32; bins * 4];
    for j in 0..bins {
        let i0 = a + j * len / bins.max(1);
        let i1 = (a + (j + 1) * len / bins.max(1)).max(i0 + 1).min(b);
        let (mut s_lo, mut s_hi, mut env) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
        let (mut num, mut den, mut count) = (0.0, 0.0, 0usize);
        for i in i0..i1 {
            s_lo = s_lo.min(sig[i]);
            s_hi = s_hi.max(sig[i]);
            if amp[i].is_finite() && omega[i].is_finite() {
                env = env.max(amp[i]);
                let e = amp[i] * amp[i];
                num += e * omega[i].abs();
                den += e;
                count += 1;
            }
        }
        let o = &mut out[4 * j..4 * j + 4];
        if i1 > i0 {
            o[0] = s_lo as f32;
            o[1] = s_hi as f32;
        }
        o[2] = env as f32;
        o[3] = if count > 0 && den > SILENCE * peak * peak * count as f64 && den > 0.0 {
            (num / den / (2.0 * PI)) as f32
        } else {
            f32::NAN
        };
    }
    (out, peak)
}

/// [`summary`] of the `n` samples at `x` → `bins × 4` f32 at `out` and the peak amplitude at `peak`. Returns 0, or
/// -1 when there is nothing to draw (no sample, no column).
///
/// # Safety
/// `x` must hold `n` f32, `out` `bins × 4` f32 and `peak` one f32.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_inst(
    x: *const f32,
    n: usize,
    method: u32,
    lo: f64,
    hi: f64,
    off: usize,
    len: usize,
    bins: usize,
    out: *mut f32,
    peak: *mut f32,
) -> i32 {
    if n == 0 || bins == 0 || len == 0 || off >= n {
        return -1;
    }
    let x: Vec<f64> = std::slice::from_raw_parts(x, n)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let (v, p) = summary(&x, method, lo, hi, off, len, bins);
    std::slice::from_raw_parts_mut(out, bins * 4).copy_from_slice(&v);
    *peak = p as f32;
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_reads_its_amplitude_and_frequency_in_every_column() {
        // 0.5·cos at 1/16 cycle per sample (on a bin of 4096): every column says ±0.5, 0.5 and 1/16, both methods
        let x: Vec<f64> = (0..4096)
            .map(|t| 0.5 * (2.0 * PI * t as f64 / 16.0).cos())
            .collect();
        for method in [0, 1] {
            let (v, peak) = summary(&x, method, 0.0, 0.5, 512, 3072, 96);
            assert!((peak - 0.5).abs() < 1e-6, "{method}: {peak}");
            for c in v.chunks(4) {
                assert!(
                    (c[0] + 0.5).abs() < 1e-6 && (c[1] - 0.5).abs() < 1e-6,
                    "{c:?}"
                );
                assert!(
                    (c[2] - 0.5).abs() < 1e-6 && (c[3] - 1.0 / 16.0).abs() < 1e-6,
                    "{c:?}"
                );
            }
        }
    }

    #[test]
    fn a_band_keeps_one_tone_and_silence_has_no_frequency() {
        // two tones, the band around the second: its amplitude and frequency, the signal drawn being it alone
        let x: Vec<f64> = (0..4096)
            .map(|t| t as f64)
            .map(|t| 0.5 * (2.0 * PI * t / 16.0).cos() + 0.25 * (2.0 * PI * t / 4.0).cos())
            .collect();
        for method in [0, 1] {
            let (v, peak) = summary(&x, method, 0.2, 0.3, 512, 3072, 32);
            assert!((peak - 0.25).abs() < 1e-6);
            assert!(v
                .chunks(4)
                .all(|c| (c[1] - 0.25).abs() < 1e-6 && (c[3] - 0.25).abs() < 1e-6));
        }
        // silence: no frequency; more columns than samples: each still filled
        let (v, peak) = summary(&[0.0; 256], 0, 0.0, 0.5, 0, 256, 16);
        assert!(peak == 0.0 && v.chunks(4).all(|c| c[3].is_nan() && c[2] == 0.0));
        let (v, _) = summary(&x, 0, 0.0, 0.5, 100, 8, 32);
        assert!(v.chunks(4).all(|c| c[3].is_finite() && c[1] >= c[0]));
        assert!(v.iter().all(|c| !c.is_infinite()));
    }
}
