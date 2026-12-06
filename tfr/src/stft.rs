//! The short-time Fourier transform, in the window-centred convention
//!
//! ```text
//! F(t, ω) = Σₘ x[t + m] · h(m) · e^{−iωm},    ω_k = 2πk / nfft,   k = 0 … nfft/2   (rad / sample)
//! ```
//!
//! The phase is referred to the frame's centre t. A [`Frame`] holds, for one time, the spectra of the signal through
//! h and through the derived windows a method asks for ([`Need`]): reassignment needs t·h and h′,
//! Levenberg-Marquardt also t²·h, t·h′ and h″, synchrosqueezing h′. The input is real, so two spectra share one
//! complex FFT. Samples outside the signal are zeros.

use crate::complex::C64;
use crate::fft::Fft;
use crate::window::{Window, WindowSet};

/// Which spectra a frame must carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// F_h only (spectrogram).
    Plain,
    /// F_h and F_Dh (synchrosqueezing).
    Freq,
    /// F_h, F_Th and F_Dh (classical reassignment).
    First,
    /// F_h, F_Th, F_Dh, F_T²h, F_TDh and F_D²h (Levenberg-Marquardt reassignment).
    Second,
}

/// One of the windows a frame can be analysed through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    H,
    Th,
    Dh,
    T2h,
    Tdh,
    D2h,
}

impl Need {
    /// The windows, in pairs sharing one complex FFT.
    fn variants(self) -> &'static [Variant] {
        use Variant::*;
        match self {
            Need::Plain => &[H],
            Need::Freq => &[H, Dh],
            Need::First => &[H, Th, Dh],
            Need::Second => &[H, Th, Dh, T2h, Tdh, D2h],
        }
    }
}

impl Variant {
    const ALL: [Variant; 6] = [
        Variant::H,
        Variant::Th,
        Variant::Dh,
        Variant::T2h,
        Variant::Tdh,
        Variant::D2h,
    ];

    fn window(self, w: &WindowSet) -> &[f64] {
        match self {
            Variant::H => &w.h,
            Variant::Th => &w.th,
            Variant::Dh => &w.dh,
            Variant::T2h => &w.t2h,
            Variant::Tdh => &w.tdh,
            Variant::D2h => &w.d2h,
        }
    }

    fn slot(self, f: &mut Frame) -> &mut Vec<C64> {
        match self {
            Variant::H => &mut f.h,
            Variant::Th => &mut f.th,
            Variant::Dh => &mut f.dh,
            Variant::T2h => &mut f.t2h,
            Variant::Tdh => &mut f.tdh,
            Variant::D2h => &mut f.d2h,
        }
    }
}

/// Spectra of one frame, bins 0 … nfft/2. Those not asked for are empty.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// Through h.
    pub h: Vec<C64>,
    /// Through t·h.
    pub th: Vec<C64>,
    /// Through h′.
    pub dh: Vec<C64>,
    /// Through t²·h.
    pub t2h: Vec<C64>,
    /// Through t·h′.
    pub tdh: Vec<C64>,
    /// Through h″.
    pub d2h: Vec<C64>,
}

/// An STFT analyser: a window set, an FFT size and scratch buffers.
#[derive(Clone, Debug)]
pub struct Stft {
    /// The analysis window and its derived windows.
    pub win: WindowSet,
    /// FFT size (zero padding when larger than the window).
    pub nfft: usize,
    fft: std::rc::Rc<Fft>,
    /// Per variant, a power of two bringing the window's peak near 1: two spectra share one FFT, and t²·h is
    /// L²/4 times larger than h′; unscaled, the small one would lose about six digits to the large one's rounding.
    gain: [f64; 6],
    a: Vec<f64>,
    b: Vec<f64>,
    buf: Vec<C64>,
}

impl Stft {
    /// An analyser with a window of `len` samples and an `nfft`-point FFT.
    ///
    /// # Panics
    /// If `nfft` is not a power of two, or is smaller than `len`, or `len` < 2.
    pub fn new(kind: Window, len: usize, nfft: usize) -> Self {
        assert!(
            nfft >= len,
            "nfft ({nfft}) must be at least the window length ({len})"
        );
        let win = WindowSet::new(kind, len);
        let gain = Variant::ALL.map(|v| {
            let peak = v.window(&win).iter().fold(0.0_f64, |m, x| m.max(x.abs()));
            if peak > 0.0 {
                (-peak.log2().round()).exp2()
            } else {
                1.0
            }
        });
        Stft {
            win,
            nfft,
            fft: Fft::cached(nfft),
            gain,
            a: vec![0.0; nfft],
            b: vec![0.0; nfft],
            buf: vec![C64::ZERO; nfft],
        }
    }

    /// Number of bins of a frame: nfft/2 + 1.
    pub fn bins(&self) -> usize {
        self.nfft / 2 + 1
    }

    /// ω of bin k (rad / sample).
    pub fn omega(&self, k: usize) -> f64 {
        2.0 * core::f64::consts::PI * k as f64 / self.nfft as f64
    }

    /// The signal under the window at time t: `seg[i] = x[t + i − centre]`, zero outside the signal.
    pub fn segment(&self, x: &[f64], t: isize, seg: &mut [f64]) {
        let c = self.win.centre as isize;
        for (i, s) in seg.iter_mut().enumerate() {
            let n = t + i as isize - c;
            *s = usize::try_from(n)
                .ok()
                .and_then(|n| x.get(n))
                .copied()
                .unwrap_or(0.0);
        }
    }

    /// The spectra `need` asks for, of a window-length segment (`seg[i] = x[t + i − centre]`).
    ///
    /// # Panics
    /// If `seg` is shorter than the window.
    pub fn frame(&mut self, seg: &[f64], need: Need) -> Frame {
        let len = self.win.len;
        assert!(seg.len() >= len, "segment shorter than the window");
        let mut f = Frame::default();
        for pair in need.variants().chunks(2) {
            // m goes to index (m mod nfft), so that the phase is referred to the frame centre
            self.a.fill(0.0);
            self.b.fill(0.0);
            let (ga, gb) = (
                self.gain[pair[0] as usize],
                pair.get(1).map_or(1.0, |&v| self.gain[v as usize]),
            );
            let first = pair[0].window(&self.win);
            let second = pair.get(1).map(|v| v.window(&self.win));
            for (i, &s) in seg.iter().take(len).enumerate() {
                let idx =
                    (i as isize - self.win.centre as isize).rem_euclid(self.nfft as isize) as usize;
                self.a[idx] = s * first[i] * ga;
                if let Some(w) = second {
                    self.b[idx] = s * w[i] * gb;
                }
            }
            let bins = self.bins();
            let (mut fa, mut fb) = (vec![C64::ZERO; bins], vec![C64::ZERO; bins]);
            self.fft
                .two_real(&self.a, &self.b, &mut self.buf, &mut fa, &mut fb);
            // gains are powers of two: undoing them is exact
            *pair[0].slot(&mut f) = fa.into_iter().map(|v| v.scale(1.0 / ga)).collect();
            if let Some(v) = pair.get(1) {
                *v.slot(&mut f) = fb.into_iter().map(|v| v.scale(1.0 / gb)).collect();
            }
        }
        f
    }

    /// The frame of `x` at time t.
    pub fn frame_at(&mut self, x: &[f64], t: isize, need: Need) -> Frame {
        let mut seg = vec![0.0; self.win.len];
        self.segment(x, t, &mut seg);
        self.frame(&seg, need)
    }

    /// The STFT of `x` at times 0, hop, 2·hop, … (before x.len()): one row of nfft/2 + 1 bins per frame.
    pub fn analyze(&mut self, x: &[f64], hop: usize) -> Tfr<C64> {
        let times = frame_times(x.len(), hop);
        let mut data = Vec::with_capacity(times.len() * self.bins());
        for &t in &times {
            data.extend(self.frame_at(x, t as isize, Need::Plain).h);
        }
        Tfr {
            times,
            freqs: (0..self.bins()).map(|k| self.omega(k)).collect(),
            data,
        }
    }
}

/// Frame times 0, hop, 2·hop, … before `n` (hop 0 is taken as 1).
pub(crate) fn frame_times(n: usize, hop: usize) -> Vec<f64> {
    (0..n).step_by(hop.max(1)).map(|t| t as f64).collect()
}

/// A time-frequency representation on a grid: `data[i * freqs.len() + k]` is the value at (times\[i\], freqs\[k\]).
#[derive(Clone, Debug)]
pub struct Tfr<T> {
    /// Frame times, in samples.
    pub times: Vec<f64>,
    /// Bin frequencies, in rad / sample.
    pub freqs: Vec<f64>,
    /// Values, frame after frame.
    pub data: Vec<T>,
}

impl<T: Copy> Tfr<T> {
    /// The value at frame i, bin k.
    pub fn at(&self, i: usize, k: usize) -> T {
        self.data[i * self.freqs.len() + k]
    }

    /// The values of frame i.
    pub fn row(&self, i: usize) -> &[T] {
        &self.data[i * self.freqs.len()..(i + 1) * self.freqs.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_on_a_bin_reads_its_amplitude_and_phase() {
        let n = 1024;
        let k0 = 37;
        let w0 = 2.0 * core::f64::consts::PI * k0 as f64 / n as f64;
        let x: Vec<f64> = (0..4096)
            .map(|i| 0.8 * (w0 * i as f64 + 0.3).cos())
            .collect();
        let mut s = Stft::new(Window::Hann, n, n);
        let t = 2000;
        let f = s.frame_at(&x, t, Need::Plain);
        let amp = f.h[k0].abs() * 2.0 / s.win.sum();
        assert!((amp - 0.8).abs() < 1e-9, "amplitude {amp}");
        // centred convention: the phase is that of the signal at the frame centre
        let tau = 2.0 * core::f64::consts::PI;
        let d = (f.h[k0].arg() - (w0 * t as f64 + 0.3)).rem_euclid(tau);
        assert!(d < 1e-9 || tau - d < 1e-9, "phase off by {d}");
    }

    #[test]
    fn derived_spectra_are_the_right_windows() {
        let x: Vec<f64> = (0..600)
            .map(|i| ((i * 37 % 101) as f64 - 50.0) / 50.0)
            .collect();
        let mut s = Stft::new(Window::BlackmanHarris, 128, 256);
        let f = s.frame_at(&x, 300, Need::Second);
        let mut seg = vec![0.0; 128];
        s.segment(&x, 300, &mut seg);
        // direct DFT of seg · (t·h) at bin 10
        let k = 10;
        let mut d = C64::ZERO;
        for (i, (&v, &w)) in seg.iter().zip(&s.win.th).enumerate() {
            d += C64::cis(-s.omega(k) * (i as f64 - 64.0)).scale(v * w);
        }
        assert!((d - f.th[k]).abs() < 1e-9);
        assert_eq!(f.d2h.len(), 129);
        // a plain frame carries only F_h
        let p = s.frame_at(&x, 300, Need::Plain);
        assert!(p.th.is_empty() && p.dh.is_empty() && !p.h.is_empty());
    }

    #[test]
    fn a_small_spectrum_keeps_its_digits_next_to_a_large_one() {
        // F_Dh shares its FFT with F_T²h, L²/4 times larger, in a second-order frame: it must come out as
        // precise as when computed alone (unscaled packing lost about six digits)
        let x: Vec<f64> = (0..4096)
            .map(|i| (0.37 * i as f64).sin() + (0.0011 * (i * i) as f64).cos())
            .collect();
        let mut s = Stft::new(Window::Hann, 256, 512);
        let alone = s.frame_at(&x, 2000, Need::Freq).dh;
        let paired = s.frame_at(&x, 2000, Need::Second).dh;
        let peak = alone.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        let err = alone
            .iter()
            .zip(&paired)
            .fold(0.0_f64, |m, (a, b)| m.max((*a - *b).abs()));
        assert!(err < 1e-13 * peak, "relative error {}", err / peak);
    }
}
