//! How concentrated a time-frequency representation is: the Rényi entropy (Baraniuk, Flandrin,
//! Janssen & Michel 2001), in bits. Lower is more concentrated; comparing methods on the same signal and grid.

/// Rényi entropy of order `alpha` (≠ 1, typically 3) of a non-negative distribution, normalized to unit sum.
pub fn renyi(values: &[f64], alpha: f64) -> f64 {
    let total: f64 = values.iter().filter(|v| **v > 0.0).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let s: f64 = values
        .iter()
        .filter(|v| **v > 0.0)
        .map(|v| (v / total).powf(alpha))
        .sum();
    s.log2() / (1.0 - alpha)
}

#[cfg(test)]
mod tests {
    #[test]
    fn uniform_and_peak() {
        assert!((super::renyi(&[1.0; 1024], 3.0) - 10.0).abs() < 1e-9); // log2(1024)
        let mut p = vec![0.0; 1024];
        p[3] = 5.0;
        assert!(super::renyi(&p, 3.0).abs() < 1e-12);
    }
}
