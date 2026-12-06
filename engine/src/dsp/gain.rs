// gain.rs — a constant gain in dB.
use super::db2lin;

pub fn apply(chans: &mut [Vec<f32>], db: f32) {
    let g = db2lin(db);
    for c in chans.iter_mut() {
        for v in c.iter_mut() {
            *v *= g;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn minus_six_db_halves() {
        let mut x = vec![vec![1.0f32; 8], vec![-0.5; 8]];
        super::apply(&mut x, -6.0206);
        assert!((x[0][3] - 0.5).abs() < 1e-4 && (x[1][7] + 0.25).abs() < 1e-4);
    }
}
