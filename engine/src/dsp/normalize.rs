// normalize.rs — peak normalization: one gain for every channel, so the loudest sample reaches the target (dBFS).
use super::{gain, lin2db};

/// Returns the gain applied in dB (0 for silence).
pub fn apply(chans: &mut [Vec<f32>], target_db: f32) -> f32 {
    let peak = chans
        .iter()
        .flat_map(|c| c.iter())
        .fold(0f32, |m, v| m.max(v.abs()));
    if peak <= 1e-9 {
        return 0.0;
    }
    let db = target_db - lin2db(peak);
    gain::apply(chans, db);
    db
}

#[cfg(test)]
mod tests {
    #[test]
    fn peak_reaches_target() {
        let mut x = vec![vec![0.1, -0.25, 0.2], vec![0.05, 0.0, -0.1]];
        super::apply(&mut x, -1.0);
        let peak = x.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
        assert!((20.0 * peak.log10() + 1.0).abs() < 1e-4);
        // the ratio between channels is kept
        assert!((x[1][2] / x[0][1] - 0.4).abs() < 1e-5);
    }

    #[test]
    fn silence_untouched() {
        let mut x = vec![vec![0.0f32; 16]];
        assert_eq!(super::apply(&mut x, 0.0), 0.0);
        assert!(x[0].iter().all(|&v| v == 0.0));
    }
}
