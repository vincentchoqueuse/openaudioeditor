//! The tempo and the beats of a piece of music, by dynamic programming (D. Ellis, "Beat tracking by dynamic
//! programming", J. New Music Research 36(1), 2007).
//!
//! Three steps, each a function of its own:
//! 1. [`onset_strength`]: how much energy appears at each frame. A mel spectrogram in dB, its rise from one frame to
//!    the next (the spectral flux, half-wave rectified), the median over the bands, so that only what is new across
//!    the spectrum counts.
//! 2. [`tempo`]: the lag at which the onset strength repeats. Its autocorrelation over windows of 8 s, each
//!    normalized, averaged over the piece and weighted by a log-normal prior around 120 beats per minute (an octave
//!    wide): of a period and its multiples, the one nearest the prior wins.
//! 3. [`beats`]: the sequence of frames that best trades the onset strength under each beat against the regularity
//!    of the spacing, C(t) = O(t) + max_τ { C(τ) − α (ln((t − τ) / period))² }, α the tightness, solved exactly by
//!    dynamic programming and read back from the last strong beat.
//!
//! The choices are librosa's `beat_track` (v0.10, ISC licence; itself after Ellis' code): a Slaney mel bank, the
//! frames centred on t·hop with the signal padded by zeros, the onset strength shifted by half a frame so that it
//! peaks where the sound starts, the tempo's linear-ramp padding, the tracker's Gaussian local score. Times come out
//! in frames of `hop` samples.

use crate::complex::C64;
use crate::fft::RealFft;
use core::f64::consts::PI;

/// The settings of the beat tracker (librosa's defaults, but for the frame and the hop, which are given).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// Frame of the spectrogram, samples (a power of two).
    pub frame: usize,
    /// Hop between frames, samples: the resolution of the beats.
    pub hop: usize,
    /// Mel bands of the spectrogram (128).
    pub mels: usize,
    /// Centre of the tempo prior, beats per minute (120).
    pub start_bpm: f64,
    /// Width of the tempo prior, octaves (1).
    pub std_bpm: f64,
    /// Tempos at or above this are not considered, beats per minute (320).
    pub max_bpm: f64,
    /// Window of the tempo's autocorrelation, seconds (8).
    pub ac_seconds: f64,
    /// How strictly the beats keep to the tempo (100): larger follows the tempo, smaller the onsets.
    pub tightness: f64,
    /// Whether weak beats at the start and the end are dropped (true).
    pub trim: bool,
}

impl Beat {
    /// librosa's defaults for a frame and a hop.
    pub fn new(frame: usize, hop: usize) -> Self {
        Beat {
            frame,
            hop,
            mels: 128,
            start_bpm: 120.0,
            std_bpm: 1.0,
            max_bpm: 320.0,
            ac_seconds: 8.0,
            tightness: 100.0,
            trim: true,
        }
    }
}

/// What [`track`] finds.
#[derive(Clone, Debug, PartialEq)]
pub struct Rhythm {
    /// The tempo the beats were sought at, beats per minute (on the grid of whole lags; 0: none found).
    pub tempo: f64,
    /// The tempo of the beats found: 60 over their mean spacing (0 with fewer than two beats).
    pub bpm: f64,
    /// The beats, in frames (times `hop`: samples).
    pub beats: Vec<usize>,
    /// The onset strength, one value per frame.
    pub strength: Vec<f64>,
}

// ---- the mel scale (Slaney's, as in the Auditory Toolbox: linear under 1 kHz, logarithmic above) ----

const F_SP: f64 = 200.0 / 3.0;
const LOG_HZ: f64 = 1000.0;

fn log_step() -> f64 {
    6.4f64.ln() / 27.0
}

/// A frequency in Hz on the mel scale.
pub fn hz_to_mel(f: f64) -> f64 {
    if f >= LOG_HZ {
        LOG_HZ / F_SP + (f / LOG_HZ).ln() / log_step()
    } else {
        f / F_SP
    }
}

/// A mel value back in Hz.
pub fn mel_to_hz(m: f64) -> f64 {
    if m >= LOG_HZ / F_SP {
        LOG_HZ * (log_step() * (m - LOG_HZ / F_SP)).exp()
    } else {
        F_SP * m
    }
}

/// The mel bank of `mels` triangles from 0 to rate / 2 over the bins of an FFT of `nfft` points, each of unit area
/// (Slaney's normalization): for each band, its first bin and its weights.
pub fn mel_bank(rate: f64, nfft: usize, mels: usize) -> Vec<(usize, Vec<f64>)> {
    let top = hz_to_mel(rate / 2.0);
    let edge: Vec<f64> = (0..mels + 2)
        .map(|i| mel_to_hz(top * i as f64 / (mels + 1) as f64))
        .collect();
    let bins = nfft / 2 + 1;
    (0..mels)
        .map(|i| {
            let (lo, mid, hi) = (edge[i], edge[i + 1], edge[i + 2]);
            let weight = |k: usize| {
                let f = k as f64 * rate / nfft as f64;
                let w = ((f - lo) / (mid - lo)).min((hi - f) / (hi - mid));
                w.max(0.0) * 2.0 / (hi - lo)
            };
            let first = (0..bins).find(|&k| weight(k) > 0.0).unwrap_or(bins);
            let w: Vec<f64> = (first..bins).map(weight).take_while(|&w| w > 0.0).collect();
            (first, w)
        })
        .collect()
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// Rounds halves to the even neighbour (NumPy's `round`).
fn round_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

/// The periodic Hann window of `n` points.
fn hann(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())
        .collect()
}

/// The onset strength of `x` at `rate` Hz: 1 + len / hop values, frame t centred on sample t·hop. The mel
/// spectrogram's power in dB (floored 80 dB under its peak), its rise from the frame before, the median over the
/// bands; shifted by half a frame, so that it peaks where a sound starts and not where the frame first reaches it.
///
/// # Panics
/// If the frame is not a power of two ≥ 4.
pub fn onset_strength(x: &[f64], rate: f64, p: &Beat) -> Vec<f64> {
    let (n, hop, mels) = (p.frame, p.hop.max(1), p.mels.max(1));
    let frames = 1 + x.len() / hop;
    let fft = RealFft::cached(n);
    let win = hann(n);
    let bank = mel_bank(rate, n, mels);
    let mut seg = vec![0.0; n];
    let mut spec = vec![C64::ZERO; n / 2 + 1];
    let mut db = vec![0.0f64; frames * mels];
    let mut peak = 0.0f64;
    for t in 0..frames {
        let start = (t * hop) as isize - (n / 2) as isize;
        for (i, s) in seg.iter_mut().enumerate() {
            let k = start + i as isize;
            *s = if k >= 0 && (k as usize) < x.len() {
                x[k as usize] * win[i]
            } else {
                0.0
            };
        }
        fft.forward(&seg, &mut spec);
        for (m, (first, w)) in bank.iter().enumerate() {
            let v: f64 = w
                .iter()
                .enumerate()
                .map(|(j, w)| w * spec[first + j].norm_sqr())
                .sum();
            db[t * mels + m] = v;
            peak = peak.max(v);
        }
    }
    // power to dB (re 1), nothing more than 80 dB under the loudest band of the piece
    let floor = 10.0 * peak.max(1e-10).log10() - 80.0;
    for v in db.iter_mut() {
        *v = (10.0 * v.max(1e-10).log10()).max(floor);
    }
    let shift = 1 + n / (2 * hop);
    let mut out = vec![0.0; frames];
    let mut rise = vec![0.0; mels];
    for t in 1..frames {
        let at = t - 1 + shift;
        if at >= frames {
            break;
        }
        for (m, r) in rise.iter_mut().enumerate() {
            *r = (db[t * mels + m] - db[(t - 1) * mels + m]).max(0.0);
        }
        out[at] = median(&mut rise);
    }
    out
}

/// The tempo of an onset strength `env` (frames of `p.hop` samples at `rate` Hz), in beats per minute: the lag at
/// which the autocorrelation of `env`, taken over windows of `p.ac_seconds` and averaged, is largest once weighted
/// by the prior. 0 when `env` is flat or shorter than two frames.
pub fn tempo(env: &[f64], rate: f64, p: &Beat) -> f64 {
    let hop = p.hop.max(1);
    let fr = rate / hop as f64;
    let w = ((p.ac_seconds * rate).floor() as usize) / hop;
    let t = env.len();
    if w < 2 || t < 2 || env.iter().all(|v| *v == 0.0) {
        return 0.0;
    }
    // the envelope padded by half a window on each side, ramping down to 0 at the far ends
    let half = w / 2;
    let mut padded = Vec::with_capacity(t + 2 * half);
    padded.extend((0..half).map(|i| env[0] * i as f64 / half as f64));
    padded.extend_from_slice(env);
    padded.extend((0..half).map(|j| env[t - 1] * (half - 1 - j) as f64 / half as f64));
    let count = t.min(padded.len() + 1 - w);
    // each window's autocorrelation through its power spectrum (a size that holds every lag without wrapping)
    let m = (2 * w - 1).next_power_of_two().max(4);
    let fft = RealFft::cached(m);
    let win = hann(w);
    let (mut seg, mut spec, mut ac) = (vec![0.0; w], vec![C64::ZERO; m / 2 + 1], vec![0.0; m]);
    let mut mean = vec![0.0; w];
    for f in 0..count {
        for i in 0..w {
            seg[i] = padded[f + i] * win[i];
        }
        fft.forward(&seg, &mut spec);
        for s in spec.iter_mut() {
            *s = C64::new(s.norm_sqr(), 0.0);
        }
        fft.inverse(&spec, &mut ac);
        let norm = ac[..w].iter().fold(0.0f64, |a, v| a.max(v.abs()));
        let norm = if norm > f64::MIN_POSITIVE { norm } else { 1.0 };
        for (a, v) in mean.iter_mut().zip(&ac[..w]) {
            *a += v / norm;
        }
    }
    let mut best = (f64::NEG_INFINITY, 0.0);
    for (lag, a) in mean.iter().enumerate().skip(1) {
        let bpm = 60.0 * fr / lag as f64;
        if bpm >= p.max_bpm {
            continue;
        }
        let prior = -0.5 * ((bpm.log2() - p.start_bpm.log2()) / p.std_bpm).powi(2);
        let score = (1e6 * (a / count as f64).max(0.0)).ln_1p() + prior;
        if score > best.0 {
            best = (score, bpm);
        }
    }
    best.1
}

/// The beats of an onset strength `env` at a tempo of `bpm` beats per minute, in frames, rising. Empty when there is
/// no tempo or `env` is flat.
pub fn beats(env: &[f64], bpm: f64, rate: f64, p: &Beat) -> Vec<usize> {
    let n = env.len();
    let fr = rate / p.hop.max(1) as f64;
    if bpm.is_nan() || bpm <= 0.0 || n < 2 || env.iter().all(|v| *v == 0.0) {
        return Vec::new();
    }
    let period = round_even(60.0 * fr / bpm);
    if period < 1.0 {
        return Vec::new();
    }
    let pd = period as usize;
    // the onsets with unit deviation, then smoothed by a Gaussian a 32nd of the period wide
    let mean = env.iter().sum::<f64>() / n as f64;
    let sd = (env.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
    let onsets: Vec<f64> = env.iter().map(|v| v / (sd + f64::MIN_POSITIVE)).collect();
    let win: Vec<f64> = (0..=2 * pd)
        .map(|k| (-0.5 * ((k as f64 - period) * 32.0 / period).powi(2)).exp())
        .collect();
    let local: Vec<f64> = (0..n)
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(pd), (i + pd).min(n - 1));
            (lo..=hi).map(|j| onsets[j] * win[i + pd - j]).sum()
        })
        .collect();
    // the best score of a sequence of beats ending at each frame, and the beat before it
    let top = local.iter().fold(f64::NEG_INFINITY, |a, v| a.max(*v));
    let (mut cum, mut back) = (vec![0.0; n], vec![-1isize; n]);
    let near = round_even(period / 2.0) as isize;
    let mut first = true;
    for i in 0..n {
        let (mut best, mut at) = (f64::NEG_INFINITY, -1isize);
        let mut loc = i as isize - near;
        while loc >= 0 && loc >= i as isize - 2 * pd as isize {
            let gap = (i as isize - loc) as f64;
            let score = cum[loc as usize] - p.tightness * (gap.ln() - period.ln()).powi(2);
            if score > best {
                (best, at) = (score, loc);
            }
            loc -= 1;
        }
        cum[i] = local[i] + if at >= 0 { best } else { 0.0 };
        // nothing counts as a beat before the onsets begin
        if first && local[i] < 0.01 * top {
            back[i] = -1;
        } else {
            back[i] = at;
            first = false;
        }
    }
    // the last beat: the last local maximum of the score that reaches half the median of its maxima
    let is_max = |i: usize| i > 0 && cum[i] > cum[i - 1] && (i + 1 == n || cum[i] >= cum[i + 1]);
    let mut maxima: Vec<f64> = (0..n).filter(|&i| is_max(i)).map(|i| cum[i]).collect();
    let half = 0.5 * median(&mut maxima);
    let Some(tail) = (0..n).rev().find(|&i| is_max(i) && cum[i] >= half) else {
        return Vec::new();
    };
    let mut found = vec![tail];
    let mut at = back[tail];
    while at >= 0 {
        found.push(at as usize);
        at = back[at as usize];
    }
    found.reverse();
    if !p.trim || found.len() < 2 {
        return found;
    }
    // weak beats at both ends go: those whose strength, smoothed over three beats, is under half its RMS
    let at = |j: isize| {
        if j >= 0 && (j as usize) < found.len() {
            local[found[j as usize]]
        } else {
            0.0
        }
    };
    let smooth: Vec<f64> = (0..found.len() as isize)
        .map(|j| 0.5 * at(j - 1) + at(j) + 0.5 * at(j + 1))
        .collect();
    let rms = (smooth.iter().map(|v| v * v).sum::<f64>() / smooth.len() as f64).sqrt();
    let strong = |j: &usize| smooth[*j] > 0.5 * rms;
    match (
        (0..found.len()).find(strong),
        (0..found.len()).rev().find(strong),
    ) {
        (Some(a), Some(b)) => found[a..=b].to_vec(),
        _ => Vec::new(),
    }
}

/// The tempo and the beats of `x` at `rate` Hz.
///
/// # Panics
/// If the frame is not a power of two ≥ 4.
pub fn track(x: &[f64], rate: f64, p: &Beat) -> Rhythm {
    let strength = onset_strength(x, rate, p);
    let tempo = tempo(&strength, rate, p);
    let beats = beats(&strength, tempo, rate, p);
    let bpm = match (beats.first(), beats.last()) {
        (Some(a), Some(b)) if b > a => {
            60.0 * rate / p.hop.max(1) as f64 * (beats.len() - 1) as f64 / (b - a) as f64
        }
        _ => 0.0,
    };
    Rhythm {
        tempo,
        bpm,
        beats,
        strength,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 22050.0;

    /// Clicks (10 ms of decaying noise, the same each time) every `60 / bpm` seconds from `first` seconds on.
    fn clicks(bpm: f64, first: f64, secs: f64) -> (Vec<f64>, Vec<f64>) {
        let n = (secs * FS) as usize;
        let mut x = vec![0.0; n];
        let mut times = Vec::new();
        let mut t = first;
        while t < secs - 0.05 {
            let (at, mut seed) = ((t * FS).round() as usize, 12345u32);
            for i in 0..220 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let v = (seed >> 8) as f64 / (1u32 << 24) as f64 * 2.0 - 1.0;
                x[at + i] += 0.8 * v * (-(i as f64) / 60.0).exp();
            }
            times.push(t);
            t += 60.0 / bpm;
        }
        (x, times)
    }

    #[test]
    fn the_mel_scale_and_its_bank() {
        assert!((hz_to_mel(1000.0) - 15.0).abs() < 1e-12);
        assert!((hz_to_mel(200.0) - 3.0).abs() < 1e-12);
        // 6400 Hz is 27 logarithmic steps over 1 kHz
        assert!((hz_to_mel(6400.0) - 42.0).abs() < 1e-12);
        for f in [50.0, 440.0, 1000.0, 3000.0, 11025.0] {
            assert!((mel_to_hz(hz_to_mel(f)) / f - 1.0).abs() < 1e-12);
        }
        // every triangle has unit area (bins of rate / nfft Hz), once it spans a few bins
        let bank = mel_bank(FS, 2048, 128);
        assert_eq!(bank.len(), 128);
        for (first, w) in &bank[40..] {
            let area: f64 = w.iter().sum::<f64>() * FS / 2048.0;
            assert!((area - 1.0).abs() < 0.05, "band at bin {first}: {area}");
            assert!(first + w.len() <= 1025);
        }
        assert_eq!(round_even(2.5), 2.0);
        assert_eq!(round_even(3.5), 4.0);
        assert_eq!(round_even(21.4), 21.0);
    }

    #[test]
    fn the_onset_strength_peaks_where_the_clicks_are() {
        let p = Beat::new(2048, 512);
        let (x, times) = clicks(120.0, 0.5, 6.0);
        let env = onset_strength(&x, FS, &p);
        assert_eq!(env.len(), 1 + x.len() / 512);
        assert!(env.iter().all(|v| v.is_finite() && *v >= 0.0));
        let top = env.iter().fold(0.0f64, |a, v| a.max(*v));
        for t in &times {
            // within a frame of the click (a hop is 23 ms)
            let f = (t * FS / 512.0).round() as usize;
            let near = env[f - 1..=f + 1].iter().fold(0.0f64, |a, v| a.max(*v));
            assert!(near > 0.5 * top, "click at {t} s: {near} of {top}");
        }
        // between two clicks nothing appears
        let mid = ((times[2] + 0.25) * FS / 512.0).round() as usize;
        assert!(env[mid] < 0.05 * top);
    }

    #[test]
    fn the_tempo_of_a_click_track() {
        let p = Beat::new(2048, 512);
        let of = |bpm: f64| tempo(&onset_strength(&clicks(bpm, 0.3, 20.0).0, FS, &p), FS, &p);
        for bpm in [60.0, 90.0, 120.0, 150.0] {
            // on the grid of whole lags: a frame of error on the period, 23 ms on 0.4 to 1 s
            assert!((of(bpm) / bpm - 1.0).abs() < 0.04, "{bpm}: {}", of(bpm));
        }
        // clicks repeat at every multiple of their period: of those tempos the prior takes the nearest to 120
        assert!((of(180.0) / 90.0 - 1.0).abs() < 0.04, "{}", of(180.0));
        assert!((of(240.0) / 120.0 - 1.0).abs() < 0.04, "{}", of(240.0));
    }

    #[test]
    fn the_beats_fall_on_the_clicks() {
        let p = Beat::new(2048, 512);
        for (bpm, first) in [(120.0, 0.5), (96.0, 0.2), (140.0, 1.0)] {
            let (x, times) = clicks(bpm, first, 20.0);
            let r = track(&x, FS, &p);
            // every beat within two frames (46 ms) of a click, most clicks found, none twice
            for b in &r.beats {
                let t = *b as f64 * 512.0 / FS;
                let d = times.iter().map(|c| (c - t).abs()).fold(f64::MAX, f64::min);
                assert!(
                    d < 2.0 * 512.0 / FS,
                    "{bpm}: a beat at {t} s, {d} s from a click"
                );
            }
            assert!(
                r.beats.len() + 3 >= times.len() && r.beats.len() <= times.len(),
                "{bpm}: {} of {}",
                r.beats.len(),
                times.len()
            );
            assert!(r.beats.windows(2).all(|w| w[1] > w[0]));
            // the tempo of the beats found, to half a percent
            assert!((r.bpm / bpm - 1.0).abs() < 0.005, "{bpm}: {}", r.bpm);
        }
    }

    #[test]
    fn silence_and_short_sounds_have_no_beat() {
        let p = Beat::new(2048, 512);
        for x in [vec![], vec![0.0; 10], vec![0.0; 44100], vec![0.3; 5000]] {
            let r = track(&x, FS, &p);
            assert_eq!(r.strength.len(), 1 + x.len() / 512);
            assert!(r.beats.is_empty(), "{} samples: {:?}", x.len(), r.beats);
            assert_eq!((r.tempo, r.bpm), (0.0, 0.0));
        }
        // the same twice
        let (x, _) = clicks(100.0, 0.4, 8.0);
        assert_eq!(track(&x, FS, &p), track(&x, FS, &p));
    }
}
