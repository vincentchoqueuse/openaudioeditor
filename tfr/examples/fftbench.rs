//! Times tfr's FFT (forward, complex, in place) for sizes 2^8 .. 2^16: median ns per transform.
use tfr::complex::C64;
use tfr::fft::Fft;
fn main() {
    for bits in [8u32, 10, 12, 14, 16] {
        let n = 1usize << bits;
        let f = Fft::new(n);
        let mut x: Vec<C64> = (0..n)
            .map(|i| C64::new((i as f64 * 0.37).sin(), (i as f64 * 0.11).cos()))
            .collect();
        let reps = (1 << 22) / n;
        let mut times = Vec::new();
        for _ in 0..7 {
            let t = std::time::Instant::now();
            for _ in 0..reps {
                f.forward(&mut x);
                f.inverse(&mut x);
            }
            times.push(t.elapsed().as_nanos() as f64 / reps as f64 / 2.0);
        }
        times.sort_by(f64::total_cmp);
        println!("{n} {:.0}", times[3]);
    }
}
