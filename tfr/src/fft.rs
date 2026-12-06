//! FFTs in f64. [`Fft`]: an iterative complex FFT of any power-of-two size: bit reversal, the first two stages
//! fused without a multiplication (twiddles 1 and ∓i), then the stages two by two (radix 2², half the passes over
//! the data), each with its twiddles stored contiguously for its own stage (no strided reads), and a table of the
//! conjugates for the inverse. [`RealFft`]: the spectrum of a real sequence of n points from a complex FFT of n / 2
//! and one pass, and back. Plus the packing trick: two real sequences with one complex FFT ([`Fft::two_real`]):
//! every STFT variant the reassignment needs (h, t·h, h′, …) is real-windowed, so they go through it two by two.

use crate::complex::C64;

/// A planned FFT of one size.
#[derive(Clone, Debug)]
pub struct Fft {
    /// Its size, a power of two.
    pub n: usize,
    /// The twiddles of each stage, one after the other: the stage of half-size h at h − 1, W_{2h}^k for k < h.
    fw: Vec<C64>,
    /// Their conjugates (the inverse).
    bw: Vec<C64>,
    rev: Vec<u32>,
}

/// z · (−i) (forward) or z · i (inverse).
#[inline(always)]
fn quarter(z: C64, inverse: bool) -> C64 {
    if inverse {
        C64::new(-z.im, z.re)
    } else {
        C64::new(z.im, -z.re)
    }
}

thread_local! {
    static PLANS: core::cell::RefCell<Vec<std::rc::Rc<Fft>>> = const { core::cell::RefCell::new(Vec::new()) };
    static REAL_PLANS: core::cell::RefCell<Vec<std::rc::Rc<RealFft>>> = const { core::cell::RefCell::new(Vec::new()) };
}

impl Fft {
    /// The plan of `n` points, made once per thread and kept (as FFTW's and pocketfft's caches): making a plan
    /// costs about as much as a transform.
    pub fn cached(n: usize) -> std::rc::Rc<Fft> {
        PLANS.with(|p| {
            let mut p = p.borrow_mut();
            if let Some(f) = p.iter().find(|f| f.n == n) {
                return f.clone();
            }
            let f = std::rc::Rc::new(Fft::new(n));
            p.push(f.clone());
            f
        })
    }

    /// An FFT of `n` points.
    ///
    /// # Panics
    /// If `n` is not a power of two ≥ 2.
    pub fn new(n: usize) -> Self {
        assert!(
            n.is_power_of_two() && n >= 2,
            "FFT size must be a power of two ≥ 2, got {n}"
        );
        let bits = n.trailing_zeros();
        let rev = (0..n as u32)
            .map(|i| i.reverse_bits() >> (32 - bits))
            .collect();
        // the last stage's twiddles W_n^k, k < n / 2 (by octants: one sine and cosine per eighth), the
        // earlier stages' taken from them every n / 2h
        let last: Vec<C64> = {
            let (m, eighth) = (n / 2, n / 8);
            let mut w = vec![C64::ZERO; m];
            let direct = if n >= 8 { eighth + 1 } else { m };
            for (k, v) in w.iter_mut().enumerate().take(direct) {
                *v = C64::cis(-2.0 * core::f64::consts::PI * k as f64 / n as f64);
            }
            if n >= 8 {
                for k in eighth + 1..=2 * eighth {
                    let v = w[2 * eighth - k]; // W^k = −i · conj(W^{n/4 − k})
                    w[k] = C64::new(-v.im, -v.re);
                }
                for k in 2 * eighth + 1..m {
                    let v = w[k - 2 * eighth]; // W^k = −i · W^{k − n/4}
                    w[k] = C64::new(v.im, -v.re);
                }
            }
            w
        };
        let mut fw = Vec::with_capacity(n);
        let mut h = 1;
        while h < n {
            let stride = n / (2 * h);
            fw.extend((0..h).map(|k| last[k * stride]));
            h *= 2;
        }
        let bw = fw.iter().map(|w| w.conj()).collect();
        Fft { n, fw, bw, rev }
    }

    fn run(&self, x: &mut [C64], inverse: bool) {
        let n = self.n;
        assert_eq!(x.len(), n);
        self.bit_reverse(x);
        if n == 2 {
            let (a, b) = (x[0], x[1]);
            x[0] = a + b;
            x[1] = a - b;
            return;
        }
        // stages of half-size 1 and 2 at once: twiddles 1 and ∓i
        for c in x.chunks_exact_mut(4) {
            let (b0, b1) = (c[0] + c[1], c[0] - c[1]);
            let (b2, b3) = (c[2] + c[3], quarter(c[2] - c[3], inverse));
            c[0] = b0 + b2;
            c[2] = b0 - b2;
            c[1] = b1 + b3;
            c[3] = b1 - b3;
        }
        let tw = if inverse { &self.bw } else { &self.fw };
        // then the stages two by two: half-size h (twiddles W_{2h}^k) and 2h (W_{4h}^k, W_{4h}^{k+h})
        let mut h = 4;
        while 4 * h <= n {
            let (w1, w2) = (&tw[h - 1..2 * h - 1], &tw[2 * h - 1..4 * h - 1]);
            for blk in x.chunks_exact_mut(4 * h) {
                let (q0, rest) = blk.split_at_mut(h);
                let (q1, rest) = rest.split_at_mut(h);
                let (q2, q3) = rest.split_at_mut(h);
                for k in 0..h {
                    let (a1, a3) = (q1[k] * w1[k], q3[k] * w1[k]);
                    let (b0, b1) = (q0[k] + a1, q0[k] - a1);
                    let (b2, b3) = (q2[k] + a3, q2[k] - a3);
                    let (t0, t1) = (b2 * w2[k], b3 * w2[k + h]);
                    q0[k] = b0 + t0;
                    q2[k] = b0 - t0;
                    q1[k] = b1 + t1;
                    q3[k] = b1 - t1;
                }
            }
            h *= 4;
        }
        // one stage left when the number of stages after the first two is odd
        if h < n {
            let w = &tw[h - 1..2 * h - 1];
            for blk in x.chunks_exact_mut(2 * h) {
                let (lo, hi) = blk.split_at_mut(h);
                for k in 0..h {
                    let t = hi[k] * w[k];
                    hi[k] = lo[k] - t;
                    lo[k] += t;
                }
            }
        }
    }

    /// The bit-reversal permutation. Past 4096 points, tile by tile (Carter & Gatlin's idea): an index's 5 high
    /// and 5 low bits trade places, its middle bits are reversed, so the pairs swapped fall within two tiles of
    /// 32 × 32 points that stay in the cache together, instead of anywhere in the array.
    fn bit_reverse(&self, x: &mut [C64]) {
        let n = self.n;
        let bits = n.trailing_zeros();
        if bits < 12 {
            for (i, &j) in self.rev.iter().enumerate() {
                let j = j as usize;
                if j > i {
                    x.swap(i, j);
                }
            }
            return;
        }
        const Q: u32 = 5;
        let mb = bits - 2 * Q;
        let rq: [usize; 32] =
            core::array::from_fn(|c| ((c as u32).reverse_bits() >> (32 - Q)) as usize);
        let (hi, mid) = (mb + Q, Q);
        for m in 0..1usize << mb {
            let mr = ((m as u32).reverse_bits() >> (32 - mb)) as usize;
            if mr < m {
                continue;
            }
            for a in 0..32 {
                for c in 0..32 {
                    let i = (a << hi) | (m << mid) | c;
                    let j = (rq[c] << hi) | (mr << mid) | rq[a];
                    if m != mr || j > i {
                        x.swap(i, j);
                    }
                }
            }
        }
    }

    /// Forward transform in place: X\[k\] = Σ x\[n\] e^{−2iπkn/N}.
    pub fn forward(&self, x: &mut [C64]) {
        self.run(x, false);
    }

    /// Inverse transform in place, normalized: x\[n\] = (1/N) Σ X\[k\] e^{2iπkn/N}.
    pub fn inverse(&self, x: &mut [C64]) {
        self.run(x, true);
        let k = 1.0 / self.n as f64;
        x.iter_mut().for_each(|v| *v = v.scale(k));
    }

    /// Spectra of two real sequences `a` and `b` (length n) with one complex FFT; bins 0..=n/2 of each are
    /// written to `fa` and `fb`. `buf` is scratch space of length n.
    pub fn two_real(&self, a: &[f64], b: &[f64], buf: &mut [C64], fa: &mut [C64], fb: &mut [C64]) {
        let n = self.n;
        for i in 0..n {
            buf[i] = C64::new(a[i], b[i]);
        }
        self.forward(buf);
        for k in 0..=n / 2 {
            let z = buf[k % n];
            let zc = buf[(n - k) % n].conj();
            fa[k] = (z + zc).scale(0.5);
            // (z − conj(z[n−k])) / 2i
            let d = z - zc;
            fb[k] = C64::new(d.im * 0.5, -d.re * 0.5);
        }
    }
}

/// A planned FFT of a real sequence of n points (a power of two ≥ 4): bins 0..=n/2 from a complex FFT of n / 2.
#[derive(Clone, Debug)]
pub struct RealFft {
    /// Its size.
    pub n: usize,
    half: Fft,
    /// W_n^k for k < n / 2.
    w: Vec<C64>,
    buf: core::cell::RefCell<Vec<C64>>,
}

impl RealFft {
    /// The real plan of `n` points, made once per thread and kept.
    pub fn cached(n: usize) -> std::rc::Rc<RealFft> {
        REAL_PLANS.with(|p| {
            let mut p = p.borrow_mut();
            if let Some(f) = p.iter().find(|f| f.n == n) {
                return f.clone();
            }
            let f = std::rc::Rc::new(RealFft::new(n));
            p.push(f.clone());
            f
        })
    }

    /// A real FFT of `n` points.
    ///
    /// # Panics
    /// If `n` is not a power of two ≥ 4.
    pub fn new(n: usize) -> Self {
        assert!(
            n.is_power_of_two() && n >= 4,
            "real FFT size must be a power of two ≥ 4, got {n}"
        );
        let m = n / 2;
        let half = Fft::new(m);
        // W_n^k for k < n/2: the even ones are the half plan's last stage (W_m^{k/2}), the odd ones computed
        let w = (0..m)
            .map(|k| {
                if k % 2 == 0 && m >= 2 {
                    half.fw[m / 2 - 1 + k / 2]
                } else {
                    C64::cis(-2.0 * core::f64::consts::PI * k as f64 / n as f64)
                }
            })
            .collect();
        RealFft {
            n,
            half,
            w,
            buf: core::cell::RefCell::new(vec![C64::ZERO; m]),
        }
    }

    /// X\[k\] = Σ x\[t\] e^{−2iπkt/N} for k = 0..=N/2 into `out` (x shorter than N: zero-padded).
    pub fn forward(&self, x: &[f64], out: &mut [C64]) {
        let m = self.n / 2;
        assert!(out.len() > m && x.len() <= self.n);
        let mut z = self.buf.borrow_mut();
        for (k, v) in z.iter_mut().enumerate() {
            *v = C64::new(
                *x.get(2 * k).unwrap_or(&0.0),
                *x.get(2 * k + 1).unwrap_or(&0.0),
            );
        }
        self.half.forward(&mut z);
        // even and odd samples' spectra from the packed one, then one radix-2 step
        for k in 0..=m / 2 {
            let (a, b) = (z[k % m], z[(m - k) % m].conj());
            let (e, o) = ((a + b).scale(0.5), (a - b).scale(0.5));
            let o = C64::new(o.im, -o.re); // (a − b) / 2i
            let t = if k < m { self.w[k] * o } else { o.scale(-1.0) };
            out[k] = e + t;
            out[m - k] = (e - t).conj();
            if k == 0 {
                out[m] = e - t;
            }
        }
        out[0] = C64::new(out[0].re, 0.0);
    }

    /// The real sequence back from its bins 0..=N/2 (normalized), into `out` (N values).
    pub fn inverse(&self, spec: &[C64], out: &mut [f64]) {
        let m = self.n / 2;
        assert!(spec.len() > m && out.len() >= self.n);
        let mut z = self.buf.borrow_mut();
        for k in 0..m {
            let (a, b) = (spec[k], spec[m - k].conj());
            let e = (a + b).scale(0.5);
            let o = ((a - b) * self.w[k].conj()).scale(0.5);
            z[k] = e + C64::new(-o.im, o.re); // e + i·o
        }
        self.half.inverse(&mut z);
        for (k, v) in z.iter().enumerate() {
            out[2 * k] = v.re;
            out[2 * k + 1] = v.im;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft(x: &[C64]) -> Vec<C64> {
        let n = x.len();
        (0..n)
            .map(|k| {
                let mut s = C64::ZERO;
                for (t, &v) in x.iter().enumerate() {
                    s += v * C64::cis(
                        -2.0 * core::f64::consts::PI * ((k * t) % n) as f64 / n as f64,
                    );
                }
                s
            })
            .collect()
    }

    #[test]
    fn matches_dft_and_inverts_at_every_size() {
        for bits in 1..=13 {
            let n = 1usize << bits;
            let x: Vec<C64> = (0..n)
                .map(|i| {
                    C64::new(
                        ((i * 7 % 13) as f64 - 6.0) / 6.0,
                        ((i * 5 % 11) as f64 - 5.0) / 9.0,
                    )
                })
                .collect();
            let mut y = x.clone();
            let f = Fft::new(n);
            f.forward(&mut y);
            let scale = (n as f64).sqrt();
            for (a, b) in y.iter().zip(dft(&x)) {
                assert!((*a - b).abs() < 1e-12 * scale * n as f64, "n = {n}");
            }
            f.inverse(&mut y);
            for (a, b) in y.iter().zip(&x) {
                assert!((*a - *b).abs() < 1e-13 * scale, "n = {n}");
            }
        }
    }

    #[test]
    fn real_fft_matches_dft_and_inverts() {
        for bits in 2..=10 {
            let n = 1usize << bits;
            let x: Vec<f64> = (0..n)
                .map(|i| (i as f64 * 0.37).sin() + ((i * 3 % 7) as f64 - 3.0) / 5.0)
                .collect();
            let r = RealFft::new(n);
            let mut out = vec![C64::ZERO; n / 2 + 1];
            r.forward(&x, &mut out);
            let want = dft(&x.iter().map(|&v| C64::new(v, 0.0)).collect::<Vec<_>>());
            for k in 0..=n / 2 {
                assert!(
                    (out[k] - want[k]).abs() < 1e-11,
                    "n = {n}, bin {k}: {:?} vs {:?}",
                    out[k],
                    want[k]
                );
            }
            let mut back = vec![0.0; n];
            r.inverse(&out, &mut back);
            assert!(
                back.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-13),
                "n = {n}"
            );
        }
    }

    #[test]
    fn two_real_matches_separate() {
        let n = 32;
        let a: Vec<f64> = (0..n).map(|i| (i as f64 * 0.37).sin()).collect();
        let b: Vec<f64> = (0..n)
            .map(|i| (i as f64 * 0.11).cos() * 0.3 + 0.1)
            .collect();
        let f = Fft::new(n);
        let (mut buf, mut fa, mut fb) = (
            vec![C64::ZERO; n],
            vec![C64::ZERO; n / 2 + 1],
            vec![C64::ZERO; n / 2 + 1],
        );
        f.two_real(&a, &b, &mut buf, &mut fa, &mut fb);
        let ra = dft(&a.iter().map(|&v| C64::new(v, 0.0)).collect::<Vec<_>>());
        let rb = dft(&b.iter().map(|&v| C64::new(v, 0.0)).collect::<Vec<_>>());
        for k in 0..=n / 2 {
            assert!(
                (fa[k] - ra[k]).abs() < 1e-12 && (fb[k] - rb[k]).abs() < 1e-12,
                "bin {k}"
            );
        }
    }
}
