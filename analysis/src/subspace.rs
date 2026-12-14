//! The subspace methods for the page: their parameters packed in a tile's `p`, and the high-resolution analysis of a
//! selection for the Spectrum view (a_subspace): the MUSIC pseudospectrum on a log frequency grid, the lines found
//! by root-MUSIC or ESPRIT with their amplitudes, and the signal subspace's dimension.

use tfr::subspace::{self, Order};

/// The order of a code: 0 MDL, 1 AIC, k ≥ 2 → k − 1 sinusoids.
pub fn order(code: u32) -> Order {
    match code {
        0 => Order::Mdl,
        1 => Order::Aic,
        k => Order::Sinusoids(k as usize - 1),
    }
}

/// (m, order) from a tile's p = m + 256 × order code.
pub fn unpack(p: f64) -> (usize, Order) {
    let p = p.max(0.0) as u32;
    (((p % 256) as usize).max(4), order(p / 256))
}

/// What [`analyse`] found: the lines written, the lines of the model (as `r` = 2 × them, the dimension of a signal
/// subspace), the stretch of x they are fitted on (the amplitudes are those at its first sample) and the
/// decimation of the bands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub lines: usize,
    pub r: usize,
    pub start: usize,
    pub len: usize,
    pub d: usize,
}

/// What [`analyse`] is asked: m the covariance size of a band (4 ≤ m ≤ half its signal), the order's code
/// ([`order`]), `esprit` the line method (else root-MUSIC), d the decimation of the bands (a power of two; less
/// when x is short, 1: on x itself), w0 where the pseudospectrum's grid starts (rad / sample).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    pub m: usize,
    pub order: u32,
    pub esprit: bool,
    pub d: usize,
    pub w0: f64,
}

/// The analysis of x for the Spectrum view, band by band (`tfr::subspace::banded`). `pseudo` gets the MUSIC
/// pseudospectrum in dB (its peak at 0) at `pseudo.len()` frequencies log-spaced from w0 to π (rad / sample);
/// `lines` 4 values a line (ω, damping, amplitude, phase), by frequency, the strongest lines.len() / 4 when there
/// are more.
pub fn analyse(x: &[f64], ask: Ask, pseudo: &mut [f32], lines: &mut [f32]) -> Found {
    let w0 = ask.w0;
    let b = subspace::banded(x, ask.m.max(4), order(ask.order), ask.esprit, ask.d);
    let k = pseudo.len();
    let mut db: Vec<f64> = (0..k)
        .map(|i| {
            let w = if k > 1 {
                w0 * (std::f64::consts::PI / w0).powf(i as f64 / (k - 1) as f64)
            } else {
                w0
            };
            b.pseudo_at(w)
        })
        .collect();
    let top = db.iter().cloned().fold(0.0, f64::max).max(1e-300);
    db.iter_mut().for_each(|v| *v = 10.0 * (*v / top).log10());
    pseudo.iter_mut().zip(&db).for_each(|(o, v)| *o = *v as f32);
    let cap = lines.len() / 4;
    let mut ls = b.lines.clone();
    if ls.len() > cap {
        ls.sort_by(|p, q| q.amplitude.total_cmp(&p.amplitude));
        ls.truncate(cap);
        ls.sort_by(|p, q| p.omega.total_cmp(&q.omega));
    }
    for (o, l) in lines.as_chunks_mut::<4>().0.iter_mut().zip(&ls) {
        o.copy_from_slice(&[
            l.omega as f32,
            l.damping as f32,
            l.amplitude as f32,
            l.phase as f32,
        ]);
    }
    Found {
        lines: ls.len(),
        r: 2 * b.lines.len(),
        start: b.start,
        len: b.len,
        d: b.d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tones_through_the_spectrum_analysis() {
        let x: Vec<f64> = (0..4096)
            .map(|t| (0.5 * t as f64).cos() + 0.25 * (1.5 * t as f64 + 1.0).cos())
            .collect();
        for esprit in [false, true] {
            let (mut ps, mut ls) = (vec![0f32; 512], vec![0f32; 40]);
            let ask = Ask {
                m: 32,
                order: 0,
                esprit,
                d: 1,
                w0: 0.01,
            };
            let f = analyse(&x, ask, &mut ps, &mut ls);
            assert_eq!((f.lines, f.r, f.start, f.len, f.d), (2, 4, 0, 4096, 1));
            assert!(
                (ls[0] - 0.5).abs() < 1e-4 && (ls[2] - 1.0).abs() < 1e-3,
                "{:?}",
                &ls[..8]
            );
            assert!(
                (ls[4] - 1.5).abs() < 1e-4 && (ls[6] - 0.25).abs() < 1e-3,
                "{:?}",
                &ls[..8]
            );
            assert!(ps.iter().all(|v| v.is_finite() && *v <= 1e-6));
        }
        assert_eq!(unpack(32.0 + 256.0 * 4.0), (32, Order::Sinusoids(3)));
    }

    #[test]
    fn the_partials_of_a_note_at_an_audio_rate() {
        // six partials of 147 Hz at 44.1 kHz, 1/k: in bands decimated by 8, each within 0.1 Hz and 0.1 dB; the
        // pseudospectrum's highest point is on a partial; more lines than the room for them: the strongest
        let w = |f: f64| 2.0 * std::f64::consts::PI * f / 44100.0;
        let mut seed = 7u64;
        let mut noise = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0
        };
        let x: Vec<f64> = (0..16384)
            .map(|t| {
                (1..=6)
                    .map(|k| (w(147.0 * k as f64) * t as f64 + k as f64).cos() * 0.3 / k as f64)
                    .sum::<f64>()
                    + 1e-3 * noise()
            })
            .collect();
        for esprit in [false, true] {
            let (mut ps, mut ls) = (vec![0f32; 1024], vec![0f32; 4 * 64]);
            let ask = Ask {
                m: 64,
                order: 0,
                esprit,
                d: 8,
                w0: w(20.0),
            };
            let f = analyse(&x, ask, &mut ps, &mut ls);
            assert_eq!((f.start, f.len, f.d), (2048, 12288, 8));
            let strong: Vec<&[f32]> = ls[..4 * f.lines]
                .chunks(4)
                .filter(|l| l[2] > 0.3e-3)
                .collect();
            assert_eq!(strong.len(), 6, "{:?}", &ls[..4 * f.lines]);
            for (k, l) in strong.iter().enumerate() {
                let k = (k + 1) as f64;
                assert!((l[0] as f64 - w(147.0 * k)).abs() < w(0.1), "{l:?}");
                assert!(
                    (20.0 * (l[2] as f64 * k / 0.3).log10()).abs() < 0.1,
                    "{l:?}"
                );
            }
            let peak = (0..1024).max_by(|&a, &b| ps[a].total_cmp(&ps[b])).unwrap();
            let at = w(20.0) * (std::f64::consts::PI / w(20.0)).powf(peak as f64 / 1023.0);
            let k = (at / w(147.0)).round();
            assert!(
                (1.0..=6.0).contains(&k) && (at - k * w(147.0)).abs() < w(2.0),
                "{at}"
            );
            let mut few = vec![0f32; 4 * 3];
            let g = analyse(&x, ask, &mut ps, &mut few);
            assert_eq!((g.lines, g.r), (3, f.r));
            for (k, l) in few.chunks(4).enumerate() {
                assert!((l[0] as f64 - w(147.0 * (k + 1) as f64)).abs() < w(0.1));
            }
        }
    }
}
