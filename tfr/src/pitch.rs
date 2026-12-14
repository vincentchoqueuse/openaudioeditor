//! The fundamental frequency (F0) of a monophonic sound by probabilistic YIN (pYIN, Mauch & Dixon, ICASSP 2014),
//! and the notes it holds.
//!
//! YIN (de Cheveigné & Kawahara, JASA 111, 2002) finds the period as a trough of the cumulative mean normalized
//! difference function d′(τ) under a threshold; pYIN keeps every trough, weighted by a Beta(2, 18) prior over the
//! threshold and a Boltzmann prior favouring short periods, so each frame gets several F0 candidates with
//! probabilities; a hidden Markov model over pitch bins (0.1 semitone) × voiced / unvoiced, with local pitch
//! transitions, then picks the most likely path by Viterbi decoding.
//!
//! This follows librosa's `pyin` (v1.0.1, ISC licence) step for step, so that both give the same path: frames
//! centred on t·hop (the signal padded with zeros), its difference function from the autocorrelation, the
//! official pYIN software's way of spreading the probabilities, its transition matrix and its pruned Viterbi
//! (transitions under 1e-4 ignored). Frequencies come out on the pitch bins' grid.
//! [`notes`] then cuts the voiced path into notes (runs on one semitone, short wobbles merged).

#![allow(clippy::needless_range_loop)] // index loops kept close to librosa's

use crate::complex::C64;
use crate::fft::RealFft;

/// pYIN's settings (librosa's defaults).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pyin {
    /// Lowest F0 sought, Hz.
    pub fmin: f64,
    /// Highest F0 sought, Hz (below rate / 2).
    pub fmax: f64,
    /// Frame length, samples (it must hold the longest period: rate / fmin < frame).
    pub frame: usize,
    /// Hop between frames, samples.
    pub hop: usize,
    /// Thresholds of the Beta prior (100).
    pub thresholds: usize,
    /// The Beta prior's shape parameters, integers (2, 18).
    pub beta: (u32, u32),
    /// The Boltzmann prior's parameter (2): larger favours shorter periods.
    pub boltzmann: f64,
    /// Pitch bins per semitone (10: 0.1 semitone).
    pub bins_per_semitone: usize,
    /// Fastest pitch change, octaves per second (35.92).
    pub max_rate: f64,
    /// Probability of switching between voiced and unvoiced (0.01).
    pub switch_prob: f64,
    /// Probability given to the global minimum when no trough is under a threshold (0.01).
    pub no_trough_prob: f64,
    /// Transitions less likely than this are left out of the decoding (1e-4; 0: exact).
    pub min_transition: f64,
}

impl Pyin {
    /// librosa's defaults for a frame length, hop = frame / 4, between fmin and fmax.
    pub fn new(fmin: f64, fmax: f64, frame: usize) -> Self {
        Pyin {
            fmin,
            fmax,
            frame,
            hop: frame / 4,
            thresholds: 100,
            beta: (2, 18),
            boltzmann: 2.0,
            bins_per_semitone: 10,
            max_rate: 35.92,
            switch_prob: 0.01,
            no_trough_prob: 0.01,
            min_transition: 1e-4,
        }
    }

    /// Number of pitch bins between fmin and fmax.
    pub fn pitch_bins(&self) -> usize {
        (12.0 * self.bins_per_semitone as f64 * (self.fmax / self.fmin).log2()).floor() as usize + 1
    }

    /// The frequency of pitch bin b, Hz.
    pub fn bin_freq(&self, b: usize) -> f64 {
        self.fmin * 2f64.powf(b as f64 / (12 * self.bins_per_semitone) as f64)
    }
}

/// An F0 path: one value per frame, frame t centred on sample t·hop.
#[derive(Clone, Debug)]
pub struct Track {
    /// F0 in Hz, NaN where unvoiced.
    pub f0: Vec<f64>,
    /// Whether each frame is voiced.
    pub voiced: Vec<bool>,
    /// The probability that each frame is voiced.
    pub voiced_prob: Vec<f64>,
    /// Hop between frames, samples.
    pub hop: usize,
}

/// The cumulative mean normalized difference d′(τ), τ = min_period..=max_period, of one frame (librosa's form:
/// d(τ) = 2(r(0) − r(τ)) − Σ_{j<τ} y(j)², r the frame's autocorrelation).
pub fn cmnd(frame: &[f64], min_period: usize, max_period: usize) -> Vec<f64> {
    let l = frame.len();
    let n = (2 * l - 1).next_power_of_two().max(4);
    let fft = RealFft::cached(n);
    let mut spec = vec![C64::ZERO; n / 2 + 1];
    fft.forward(frame, &mut spec);
    for s in spec.iter_mut() {
        *s = C64::new(s.norm_sqr(), 0.0);
    }
    let mut acf = vec![0.0; n];
    fft.inverse(&spec, &mut acf);
    let mut d = vec![0.0; max_period + 1];
    let mut energy = 0.0; // Σ_{j<τ} y(j)²
    for tau in 1..=max_period {
        energy += frame[tau - 1] * frame[tau - 1];
        d[tau] = 2.0 * (acf[0] - acf[tau]) - energy;
    }
    let mut out = Vec::with_capacity(max_period + 1 - min_period);
    let mut cum = 0.0;
    for (tau, &dt) in d.iter().enumerate().skip(1) {
        cum += dt;
        if tau >= min_period {
            out.push(dt / (cum / tau as f64 + f64::MIN_POSITIVE));
        }
    }
    out
}

/// The regularized incomplete beta function I_x(a, b) for integer a, b ≥ 1 (the Beta distribution's CDF): the
/// binomial sum Σ_{j=a}^{a+b−1} C(a+b−1, j) x^j (1−x)^{a+b−1−j}.
pub fn beta_cdf(x: f64, a: u32, b: u32) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let n = a + b - 1;
    let mut c = 1.0; // C(n, j), built up from j = 0
    let mut s = 0.0;
    for j in 0..=n {
        if j >= a {
            s += c * x.powi(j as i32) * (1.0 - x).powi((n - j) as i32);
        }
        c = c * (n - j) as f64 / (j + 1) as f64;
    }
    s
}

/// The truncated Boltzmann distribution's mass at k (scipy's boltzmann(λ, N)): (1 − e^{−λ}) / (1 − e^{−λN}) e^{−λk}
/// for 0 ≤ k < N, else 0.
pub fn boltzmann(k: i64, lambda: f64, n: i64) -> f64 {
    if k < 0 || k >= n {
        return 0.0;
    }
    (1.0 - (-lambda).exp()) / (1.0 - (-lambda * n as f64).exp()) * (-lambda * k as f64).exp()
}

/// numpy's round: halves to even.
fn round_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

/// The F0 path of x (sampled at `rate`) by pYIN.
///
/// # Panics
/// If fmax > rate / 2, fmin ≥ fmax, or the frame cannot hold a period between them.
pub fn pyin(x: &[f64], rate: f64, p: &Pyin) -> Track {
    assert!(
        p.fmin > 0.0 && p.fmin < p.fmax && p.fmax <= rate / 2.0,
        "pyin: need 0 < fmin < fmax ≤ rate / 2"
    );
    assert!(p.frame >= 4 && p.hop >= 1, "pyin: frame ≥ 4, hop ≥ 1");
    let l = p.frame;
    let min_period = ((rate / p.fmax).floor() as usize).max(1);
    let max_period = ((rate / p.fmin).ceil() as usize).min(l - 1);
    assert!(
        min_period < max_period,
        "pyin: the frame is too short for fmin"
    );
    // frames centred on t·hop: the signal padded with frame / 2 zeros on each side
    let half = l / 2;
    let n_frames = 1 + (x.len() + 2 * half - l) / p.hop;
    let n_bins = p.pitch_bins();
    let bps = p.bins_per_semitone as f64;
    // the Beta prior over the thresholds 0, 0.01, … 1
    let nt = p.thresholds;
    let thresholds: Vec<f64> = (0..=nt).map(|i| i as f64 / nt as f64).collect();
    let cdf: Vec<f64> = thresholds
        .iter()
        .map(|&t| beta_cdf(t, p.beta.0, p.beta.1))
        .collect();
    let beta_probs: Vec<f64> = cdf.windows(2).map(|w| w[1] - w[0]).collect();

    // observation probabilities, frame by frame: n_bins voiced, then n_bins unvoiced
    let mut obs = vec![0.0f64; n_frames * 2 * n_bins];
    let mut voiced_prob = vec![0.0; n_frames];
    let mut frame = vec![0.0; l];
    for t in 0..n_frames {
        let start = (t * p.hop) as isize - half as isize;
        for (i, v) in frame.iter_mut().enumerate() {
            let k = start + i as isize;
            *v = if k >= 0 && (k as usize) < x.len() {
                x[k as usize]
            } else {
                0.0
            };
        }
        let y = cmnd(&frame, min_period, max_period);
        let o = &mut obs[t * 2 * n_bins..(t + 1) * 2 * n_bins];
        for (b, prob) in candidates(&y, &thresholds, &beta_probs, p) {
            let period = min_period as f64 + b;
            let bin = round_even(12.0 * bps * ((rate / period) / p.fmin).log2())
                .clamp(0.0, n_bins as f64) as usize;
            if bin < n_bins {
                o[bin] = prob; // as numpy's fancy assignment: the last (longest period) wins
            }
        }
        let vp = o[..n_bins].iter().sum::<f64>().clamp(0.0, 1.0);
        voiced_prob[t] = vp;
        o[n_bins..].fill((1.0 - vp) / n_bins as f64);
    }

    let states = viterbi(&obs, n_frames, n_bins, rate, p);
    let f0 = states
        .iter()
        .map(|&s| if s < n_bins { p.bin_freq(s) } else { f64::NAN })
        .collect();
    let voiced = states.iter().map(|&s| s < n_bins).collect();
    Track {
        f0,
        voiced,
        voiced_prob,
        hop: p.hop,
    }
}

/// The F0 candidates of one frame's d′: (period offset from min_period, refined by parabolic interpolation, and
/// its probability), in increasing period.
fn candidates(y: &[f64], thresholds: &[f64], beta_probs: &[f64], p: &Pyin) -> Vec<(f64, f64)> {
    let n = y.len();
    if n < 2 {
        return vec![];
    }
    // troughs: librosa's localmin (x[i] < x[i−1], x[i] ≤ x[i+1]; the last if under its neighbour), the first if
    // under the second
    let troughs: Vec<usize> = (0..n)
        .filter(|&i| {
            if i == 0 {
                y[0] < y[1]
            } else if i == n - 1 {
                y[i] < y[i - 1]
            } else {
                y[i] < y[i - 1] && y[i] <= y[i + 1]
            }
        })
        .collect();
    if troughs.is_empty() {
        return vec![];
    }
    let nt = beta_probs.len();
    // per threshold: the number of troughs under it, and each trough's rank among them
    let mut probs = vec![0.0; troughs.len()];
    for j in 0..nt {
        let thr = thresholds[j + 1];
        let below = troughs.iter().filter(|&&i| y[i] < thr).count() as i64;
        let mut rank = 0i64;
        for (k, &i) in troughs.iter().enumerate() {
            if y[i] < thr {
                probs[k] += boltzmann(rank, p.boltzmann, below) * beta_probs[j];
                rank += 1;
            }
        }
    }
    // the thresholds under the global minimum (no trough below them) give their mass to it
    let gm = (0..troughs.len()).fold(0, |m, k| if y[troughs[k]] < y[troughs[m]] { k } else { m });
    let under = (0..nt)
        .filter(|&j| y[troughs[gm]] >= thresholds[j + 1] || y[troughs[gm]].is_nan())
        .count();
    probs[gm] += p.no_trough_prob * beta_probs[..under].iter().sum::<f64>();

    troughs
        .iter()
        .zip(&probs)
        .filter(|(_, &pr)| pr != 0.0)
        .map(|(&i, &pr)| {
            let mut shift = 0.0;
            if i > 0 && i < n - 1 {
                let (vm, vc, vp) = (y[i - 1], y[i], y[i + 1]);
                let a = vp + vm - 2.0 * vc;
                let b = 0.5 * (vp - vm);
                if b.abs() < a.abs() {
                    shift = -b / a;
                }
            }
            (i as f64 + shift, pr)
        })
        .collect()
}

/// scipy's symmetric triangular window of m points (signal.windows.triang, its formula to the bit).
fn triangle(m: usize) -> Vec<f64> {
    let half: Vec<f64> = (1..=m.div_ceil(2))
        .map(|n| {
            if m % 2 == 0 {
                (2.0 * n as f64 - 1.0) / m as f64
            } else {
                2.0 * n as f64 / (m as f64 + 1.0)
            }
        })
        .collect();
    let mirror = if m % 2 == 0 {
        half.len()
    } else {
        half.len() - 1
    };
    half.iter()
        .chain(half[..mirror].iter().rev())
        .copied()
        .collect()
}

/// Viterbi decoding over pitch bins × {voiced, unvoiced}, as librosa's (with its pruning of unlikely transitions):
/// the state of each frame (< n_bins: voiced at that bin).
fn viterbi(obs: &[f64], n_frames: usize, n_bins: usize, rate: f64, p: &Pyin) -> Vec<usize> {
    let ns = 2 * n_bins;
    let eps = f64::MIN_POSITIVE;
    // the local pitch transitions: a triangle `width` bins wide, rows normalized
    let semis = round_even(p.max_rate * 12.0 * p.hop as f64 / rate) as usize;
    let width = semis * p.bins_per_semitone + 1;
    let win = triangle(width);
    let hw = width / 2;
    let local: Vec<Vec<(usize, f64)>> = (0..n_bins)
        .map(|i| {
            let lo = i.saturating_sub(hw);
            let hi = (i + hw).min(n_bins - 1);
            let row: Vec<(usize, f64)> = (lo..=hi)
                .map(|j| (j, win[(hw as isize + j as isize - i as isize) as usize]))
                .collect();
            let sum: f64 = row.iter().map(|r| r.1).sum();
            row.into_iter().map(|(j, v)| (j, v / sum)).collect()
        })
        .collect();
    let sw = [
        [1.0 - p.switch_prob, p.switch_prob],
        [p.switch_prob, 1.0 - p.switch_prob],
    ];
    let floor = if p.min_transition > 0.0 {
        p.min_transition
    } else {
        f64::NEG_INFINITY
    };
    // predecessors of each state with their log transition (ascending, as librosa's flatnonzero)
    let mut preds: Vec<Vec<(usize, f64)>> = vec![Vec::new(); ns];
    for v1 in 0..2 {
        for (p1, row) in local.iter().enumerate() {
            for &(p2, t) in row {
                for v2 in 0..2 {
                    let a = sw[v1][v2] * t;
                    // librosa keeps log(a + eps) ≥ log(min + eps); an exact search keeps every transition, zeros too
                    if a + eps >= floor + eps {
                        preds[v2 * n_bins + p2].push((v1 * n_bins + p1, (a + eps).ln()));
                    }
                }
            }
        }
    }
    if p.min_transition <= 0.0 {
        // the exact search also weighs the transitions of probability 0 (log eps): every state from every state
        let zero = eps.ln();
        for pr in preds.iter_mut() {
            let mut have = vec![false; ns];
            pr.iter().for_each(|&(k, _)| have[k] = true);
            pr.extend((0..ns).filter(|&k| !have[k]).map(|k| (k, zero)));
        }
    }
    for pr in preds.iter_mut() {
        pr.sort_by_key(|&(k, _)| k);
    }
    let log_init = (1.0 / ns as f64 + eps).ln();
    let mut value: Vec<f64> = (0..ns).map(|s| (obs[s] + eps).ln() + log_init).collect();
    let mut next = vec![0.0; ns];
    let mut ptr = vec![0u32; n_frames * ns];
    for t in 1..n_frames {
        let o = &obs[t * ns..(t + 1) * ns];
        for j in 0..ns {
            let (mut best, mut arg) = (f64::NEG_INFINITY, 0usize);
            for &(k, lt) in &preds[j] {
                let c = value[k] + lt;
                if c > best {
                    best = c;
                    arg = k;
                }
            }
            ptr[t * ns + j] = arg as u32;
            next[j] = (o[j] + eps).ln() + best;
        }
        std::mem::swap(&mut value, &mut next);
    }
    let mut states = vec![0usize; n_frames];
    if n_frames == 0 {
        return states;
    }
    states[n_frames - 1] = (0..ns).fold(0, |m, s| if value[s] > value[m] { s } else { m });
    for t in (0..n_frames - 1).rev() {
        states[t] = ptr[(t + 1) * ns + states[t + 1]] as usize;
    }
    states
}

/// A note: a run of voiced frames on one semitone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// First frame.
    pub start: usize,
    /// One past the last frame.
    pub end: usize,
    /// MIDI number (69 = A4), on the grid the notes were cut on.
    pub midi: u8,
    /// Its median pitch, in fractional MIDI re A4 = 440 Hz (the intonation: its key, the grid's tuning and its
    /// own cents / 100).
    pub pitch: f64,
}

/// How far from A4 = 440 Hz an F0 path is tuned, in cents (−50 … 50): the mean place of its voiced frames between
/// two semitones, taken around the circle of a semitone (50 cents up is 50 cents down), so a vibrato is read at its
/// centre. 0 for a path with no voiced frame. A voice that drifts has no tuning to find: it reads where it stays
/// most.
pub fn tuning(track: &Track) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (&f, &v) in track.f0.iter().zip(&track.voiced) {
        if v && f > 0.0 {
            let turn = 2.0 * core::f64::consts::PI * 12.0 * (f / 440.0).log2();
            re += turn.cos();
            im += turn.sin();
        }
    }
    if re == 0.0 && im == 0.0 {
        return 0.0;
    }
    100.0 * im.atan2(re) / (2.0 * core::f64::consts::PI)
}

/// The notes of an F0 path: each voiced run cut into stretches on one semitone (the pitch rounded); a stretch
/// shorter than `min_frames` (a vibrato's swing, a scoop, a slide) joins the one before it (the next one at the
/// start of a run); notes shorter than `min_frames` are dropped. Each note is named from its median pitch. The
/// semitones are those of A4 = 440 Hz: [`notes_at`] takes another grid.
pub fn notes(track: &Track, min_frames: usize) -> Vec<Note> {
    notes_at(track, min_frames, 440.0)
}

/// [`notes`] on the equal-tempered grid of an A4 at `a4` Hz (442, 415; 440 · 2^(c / 1200) for a tuning of c cents,
/// as [`tuning`] finds): an instrument tuned between two semitones of 440 Hz would have each of its notes cut in
/// two wherever it wavers across the border. An `a4` that is not a positive number is 440.
pub fn notes_at(track: &Track, min_frames: usize, a4: f64) -> Vec<Note> {
    let min_frames = min_frames.max(1);
    let a4 = if a4 > 0.0 && a4.is_finite() {
        a4
    } else {
        440.0
    };
    let shift = 12.0 * (a4 / 440.0).log2(); // the grid's place, in semitones from 440 Hz's
    let midi: Vec<Option<f64>> = track
        .f0
        .iter()
        .zip(&track.voiced)
        .map(|(&f, &v)| (v && f > 0.0).then(|| 69.0 + 12.0 * (f / a4).log2()))
        .collect();
    let mut out = Vec::new();
    let mut t = 0;
    while t < midi.len() {
        if midi[t].is_none() {
            t += 1;
            continue;
        }
        let run_start = t;
        while t < midi.len() && midi[t].is_some() {
            t += 1;
        }
        // stretches of one rounded semitone: (start, end, semitone)
        let mut parts: Vec<(usize, usize, f64)> = Vec::new();
        for u in run_start..t {
            let k = midi[u].unwrap_or(0.0).round();
            match parts.last_mut() {
                Some(last) if last.2 == k => last.1 = u + 1,
                _ => parts.push((u, u + 1, k)),
            }
        }
        // short stretches join a neighbour, then equal neighbours merge
        let mut merged: Vec<(usize, usize, f64)> = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            if p.1 - p.0 < min_frames {
                if let Some(last) = merged.last_mut() {
                    last.1 = p.1;
                    continue;
                }
                if let Some(next) = parts.get(i + 1) {
                    // the first stretch is short: it goes to the next one's semitone
                    merged.push((p.0, p.1, next.2));
                    continue;
                }
            }
            match merged.last_mut() {
                Some(last) if last.2 == p.2 => last.1 = p.1,
                _ => merged.push(*p),
            }
        }
        for (a, b, _) in merged {
            if b - a < min_frames {
                continue;
            }
            let mut ps: Vec<f64> = midi[a..b].iter().flatten().copied().collect();
            ps.sort_by(f64::total_cmp);
            let pitch = ps[ps.len() / 2];
            match out.last_mut() {
                // two stretches of a run on the same note after merging: one note
                Some(Note { end, midi: m, .. }) if *end == a && *m as f64 == pitch.round() => {
                    *end = b
                }
                _ => out.push(Note {
                    start: a,
                    end: b,
                    midi: pitch.round().clamp(0.0, 127.0) as u8,
                    pitch: pitch + shift,
                }),
            }
        }
    }
    out
}

/// A note's name: "A4", "C♯3".
pub fn note_name(midi: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
    ];
    format!("{}{}", NAMES[midi as usize % 12], midi as i32 / 12 - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    fn tone(f: &dyn Fn(f64) -> f64, rate: f64, secs: f64) -> Vec<f64> {
        // harmonics 1..5 with falling amplitudes, a phase integrated from the instantaneous frequency
        let n = (rate * secs) as usize;
        let mut ph = 0.0;
        (0..n)
            .map(|i| {
                let t = i as f64 / rate;
                ph += 2.0 * PI * f(t) / rate;
                (1..=5)
                    .map(|h| (h as f64 * ph).sin() / h as f64)
                    .sum::<f64>()
                    * 0.3
            })
            .collect()
    }

    #[test]
    fn priors() {
        // Beta(2, 18): CDF 1 − (1 − x)^19 − 19 x (1 − x)^18
        for x in [0.01, 0.1, 0.3] {
            let want = 1.0 - (1.0f64 - x).powi(19) - 19.0 * x * (1.0f64 - x).powi(18);
            assert!((beta_cdf(x, 2, 18) - want).abs() < 1e-14);
        }
        let s: f64 = (0..5).map(|k| boltzmann(k, 2.0, 5)).sum();
        assert!((s - 1.0).abs() < 1e-14);
        assert_eq!(boltzmann(-1, 2.0, 5), 0.0);
        assert_eq!(round_even(2.5), 2.0);
        assert_eq!(round_even(3.5), 4.0);
        assert_eq!(round_even(-2.5), -2.0);
        assert_eq!(
            triangle(5),
            vec![1.0 / 3.0, 2.0 / 3.0, 1.0, 2.0 / 3.0, 1.0 / 3.0]
        );
    }

    #[test]
    fn a_steady_tone_and_silence() {
        let rate = 22050.0;
        let mut x = tone(&|_| 220.0, rate, 1.0);
        x.extend(vec![0.0; 11025]);
        let p = Pyin::new(65.0, 2000.0, 2048);
        let tr = pyin(&x, rate, &p);
        let n = tr.f0.len();
        assert_eq!(n, 1 + x.len() / p.hop);
        // the middle of the tone: 220 Hz on the bins' grid (0.1 semitone = 0.6 %)
        for t in 8..30 {
            assert!(
                tr.voiced[t] && (tr.f0[t] / 220.0 - 1.0).abs() < 0.004,
                "frame {t}: {}",
                tr.f0[t]
            );
        }
        // the silence at the end: unvoiced
        assert!(tr.voiced[n - 5..].iter().all(|v| !v));
        let ns = notes(&tr, 4);
        assert_eq!(ns.len(), 1, "{ns:?}");
        assert_eq!(note_name(ns[0].midi), "A3");
    }

    #[test]
    fn three_notes_of_a_melody() {
        let rate = 22050.0;
        // C4, E4, G4, a quarter of a second each, with a slight vibrato
        let f = |t: f64| {
            let base = if t < 0.25 {
                261.63
            } else if t < 0.5 {
                329.63
            } else {
                392.0
            };
            base * (1.0 + 0.004 * (2.0 * PI * 5.5 * t).sin())
        };
        let x = tone(&f, rate, 0.75);
        let tr = pyin(&x, rate, &Pyin::new(65.0, 2000.0, 1024));
        let ns = notes(&tr, 4);
        let names: Vec<String> = ns.iter().map(|n| note_name(n.midi)).collect();
        assert_eq!(names, ["C4", "E4", "G4"], "{ns:?}");
        assert!(tuning(&tr).abs() < 4.0, "{}", tuning(&tr));
    }

    #[test]
    fn a_melody_between_two_semitones() {
        let rate = 22050.0;
        // C4, E4, G4 tuned 45 cents sharp, with a vibrato of ±12 cents: each note crosses the border between two
        // semitones of 440 Hz, and is cut there; on its own grid (the tuning, found within 4 cents) it is whole
        let up = 2f64.powf(45.0 / 1200.0);
        let f = |t: f64| {
            let base = [261.63, 329.63, 392.0][((t / 0.3) as usize).min(2)] * up;
            base * 2f64.powf(12.0 / 1200.0 * (2.0 * PI * 5.5 * t).sin())
        };
        let x = tone(&f, rate, 0.9);
        let tr = pyin(&x, rate, &Pyin::new(65.0, 2000.0, 1024));
        let cents = tuning(&tr);
        assert!((cents - 45.0).abs() < 4.0, "{cents}");
        let ns = notes_at(&tr, 4, 440.0 * 2f64.powf(cents / 1200.0));
        let names: Vec<String> = ns.iter().map(|n| note_name(n.midi)).collect();
        assert_eq!(names, ["C4", "E4", "G4"], "{ns:?}");
        // the pitch stays in semitones of 440 Hz: the key and 45 cents, within 5
        assert!((ns[0].pitch - 60.45).abs() < 0.05, "{ns:?}");
        // on 440 Hz's grid the same path gives more notes, or other keys
        let plain: Vec<String> = notes(&tr, 4).iter().map(|n| note_name(n.midi)).collect();
        assert_ne!(plain, names, "{plain:?}");
        // no voiced frame: no tuning; an A4 that cannot be is 440
        let silent = pyin(&vec![0.0; 8000], rate, &Pyin::new(65.0, 2000.0, 1024));
        assert_eq!(tuning(&silent), 0.0);
        assert_eq!(notes_at(&tr, 4, f64::NAN), notes(&tr, 4));
    }
}
