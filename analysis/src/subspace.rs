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

/// The analysis of x for the Spectrum view: m the covariance size (4 ≤ m ≤ len/2), `esprit` the line method
/// (else root-MUSIC). `pseudo` gets the MUSIC pseudospectrum in dB (its peak at 0) at `pseudo.len()` frequencies
/// log-spaced from w0 to π (rad / sample); `lines` 4 values a line (ω, damping, amplitude, phase), at most
/// lines.len() / 4. Returns (the lines' count, r).
pub fn analyse(
    x: &[f64],
    m: usize,
    order_code: u32,
    esprit: bool,
    w0: f64,
    pseudo: &mut [f32],
    lines: &mut [f32],
) -> (usize, usize) {
    let m = m.clamp(4, (x.len() / 2).max(4));
    let order = order(order_code);
    let fb = subspace::model(x, m, order, true);
    let d = fb.noise_sums();
    let k = pseudo.len();
    let mut db: Vec<f64> = (0..k)
        .map(|i| {
            let w = if k > 1 {
                w0 * (std::f64::consts::PI / w0).powf(i as f64 / (k - 1) as f64)
            } else {
                w0
            };
            fb.pseudo_at(&d, w)
        })
        .collect();
    let top = db.iter().cloned().fold(0.0, f64::max).max(1e-300);
    db.iter_mut().for_each(|v| *v = 10.0 * (*v / top).log10());
    pseudo.iter_mut().zip(&db).for_each(|(o, v)| *o = *v as f32);
    // the same dimension for the lines: ESPRIT reads the damping without the forward-backward averaging
    let found: Vec<(f64, f64)> = if esprit {
        let md = subspace::model(x, m, Order::Sinusoids(fb.r / 2), false);
        md.esprit()
    } else {
        fb.root_music().into_iter().map(|(w, _)| (w, 0.0)).collect()
    };
    let ls = subspace::amplitudes(x, &found);
    let cap = lines.len() / 4;
    for (o, l) in lines
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(ls.iter().take(cap))
    {
        o.copy_from_slice(&[
            l.omega as f32,
            l.damping as f32,
            l.amplitude as f32,
            l.phase as f32,
        ]);
    }
    (ls.len().min(cap), fb.r)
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
            let (n, r) = analyse(&x, 32, 0, esprit, 0.01, &mut ps, &mut ls);
            assert_eq!((n, r), (2, 4));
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
}
