//! Several notes at once: the notes of a harmonic or nearly harmonic instrument (a piano, a guitar, a harp) read
//! where they sound together, by a sparse non-negative harmonic model of the spectrogram.
//!
//! The model: each frame's magnitude spectrum is a sum of notes, a note a comb of partials under an envelope of its
//! own, the same along the whole stretch,
//!
//! V(f, t) ≈ Σ_p h_p(t) w_p(f),   w_p(f) = Σ_k a_p(k) G(f − f_p(k)),   f_p(k) = k f_p √(1 + B_p k²),
//!
//! G the window's main lobe, h_p(t) ≥ 0 how loud note p is in frame t, f_p(k) the partials of a stiff string
//! (H. Fletcher, JASA 36, 1964): B = 0 is a harmonic sound, a piano's strings have 1e-4 (bass) to 1e-2 (top). The
//! envelope a_p(k) is set at a few partials (1, 2, 3, 4, 6, 8, 12, 16…) and interpolated between them, so a note
//! cannot pass for its octave by keeping one partial in two. This is the harmonic decomposition of E. Vincent,
//! N. Bertin and R. Badeau ("Adaptive harmonic spectral decomposition for multiple pitch estimation", IEEE Trans.
//! Audio, Speech, Language Process. 18(3), 2010); what is added here: the partials' places fitted string by string,
//! a penalty that prefers few notes, and how the notes are cut out of the h_p(t).
//!
//! The steps:
//! 1. [`Bands`]: Hann frames of about 93 ms, their magnitudes pooled into bands 0.15 ERB wide (Glasberg & Moore
//!    1990; never under a bin). Low partials stay apart, the high ones of a low note merge into a smooth slope: what
//!    cannot tell two notes apart no longer misleads.
//! 2. The grid. The notes looked for are the keys of the equal-tempered scale, from an A4 that is given, or the
//!    instrument's own: [`tuning`], how far it is from 440 Hz, from the mean spectrum.
//! 3. The fit. The h_p(t) and the envelopes minimize D(V | Σ h w) + λ Σ_t Σ_p √h_p(t): D the β-divergence with
//!    β = 1/2, the penalty of the same degree (the answer does not depend on how loud the sound is). Many sets of
//!    notes explain a spectrum about as well (a note, or the note and its octave): the penalty picks the one with
//!    the fewest. Multiplicative updates that never increase the whole (C. Févotte and J. Idier, "Algorithms for
//!    nonnegative matrix factorization with the β-divergence", Neural Computation 23(9), 2011; the concave penalty
//!    by its tangent). Beside the notes, a few smooth bumps take what has no partials (a hammer's knock, the room).
//!    All the notes of the range at first, harmonic (the lowest strings from B = 1e-4); those never heard are then
//!    left out.
//! 4. [`stiffness`]: each note left gets its own f_p and B_p, the comb that collects most of its spectrum: the
//!    frames where it sounds, less what the other notes explain there, read in frames four times as long. The
//!    tuning is then read from the notes themselves (the middle one, each counted as loud as it is), and a note
//!    more than 20 cents from that grid, which has slid onto another note's partials, is fitted again near it.
//!    The fit is done again with the partials in their places.
//! 5. The notes. A note starts where its h_p(t) passes the floor (under the loudest note around it) and lasts while
//!    it stays within 6 dB of it; its start is read in the spectrogram itself, where the bands of its partials rise
//!    most; a sharp rise while it lasts is the note struck again. A note must lead somewhere: a third of what it
//!    gives at its start goes to bands where no other note gives more, else it is made of the others (a partial of
//!    a lower note, the common root of higher ones). What lasts no longer than a click does in the frames is
//!    dropped.
//!
//! Measured on notes that are known, a note found when the same key starts within 50 ms
//! (`cargo run --release --example multipitch`: 417 notes of struck strings, one at a time, in intervals, in
//! chords of three to six, in a random polyphony, struck again over a held chord): precision 0.80, recall 0.90.
//! The five scenarios (373 notes) played by a sampled piano (`--dump`, `--read`): precision 0.88, recall 0.94.
//! About 20 ms per second of sound.
//!
//! What it cannot do: tell a soft note from the partials of a loud one an octave or a twelfth under it that starts
//! with it; read the lowest octave as surely as the rest; follow a glide or a vibrato wider than a quarter tone.
//! What it finds that was not played is mostly short and soft (15 to 25 dB under the loudest note): a higher
//! [`Multipitch::floor_db`] drops it, with the softest notes.
//!
//! Times come out in samples; frame t is centred on sample t·hop.

use crate::complex::C64;
use crate::fft::RealFft;
use core::f64::consts::PI;

/// The settings of [`transcribe`].
#[derive(Clone, Debug, PartialEq)]
pub struct Multipitch {
    /// Samples per frame, a power of two (about 93 ms: 4096 at 44.1 and 48 kHz).
    pub frame: usize,
    /// Samples between two frames (a quarter of the frame).
    pub hop: usize,
    /// The lowest note looked for (MIDI; 21 = A0).
    pub lo: u8,
    /// The highest (108 = C8).
    pub hi: u8,
    /// The model stops there (Hz; 8000, under the Nyquist frequency).
    pub fmax: f64,
    /// The divergence fitted: 0.5 (between Itakura-Saito's 0 and Kullback-Leibler's 1).
    pub beta: f64,
    /// How much few notes are preferred: λ of the penalty λ Σ √h (0.5; 0: none).
    pub sparsity: f64,
    /// Updates of the first fit (the second does two thirds as many).
    pub iterations: usize,
    /// A note starts over this, in dB under the loudest note around it (−20), and lasts down to 6 dB lower.
    pub floor_db: f64,
    /// The shortest note, in seconds (0.03), over what a click lasts in the frames.
    pub min_note: f64,
    /// Fit each note's inharmonicity (a piano, a guitar); without it the partials are harmonic.
    pub stiff: bool,
    /// The A above middle C the keys are named from, in Hz (415, 440, 442…); `None`: the instrument's own, within
    /// a quarter tone of 440 Hz ([`tuning`]).
    pub a4: Option<f64>,
}

impl Multipitch {
    /// The settings for a sound at `rate` Hz.
    pub fn new(rate: f64) -> Self {
        let frame = 1usize << (0.093 * rate.max(1.0)).log2().round().clamp(8.0, 16.0) as u32;
        Multipitch {
            frame,
            hop: frame / 4,
            lo: 21,
            hi: 108,
            fmax: 8000.0,
            beta: 0.5,
            sparsity: 0.5,
            iterations: 30,
            floor_db: -20.0,
            min_note: 0.03,
            stiff: true,
            a4: None,
        }
    }
}

/// A note found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// Where it starts, in samples.
    pub start: usize,
    /// Where it ends, in samples.
    pub end: usize,
    /// MIDI number (69 = A4), on the instrument's grid.
    pub midi: u8,
    /// Its pitch as fitted, in fractional MIDI re A4 = 440 Hz (its key plus the tuning and its own deviation).
    pub pitch: f64,
    /// Its loudest level: the sum of its partials' amplitudes, in dB (re 1).
    pub level: f64,
    /// Its inharmonicity B (0 when not fitted).
    pub stiffness: f64,
}

/// What [`transcribe`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Transcription {
    /// The notes, by start.
    pub notes: Vec<Note>,
    /// The instrument's tuning as its notes were fitted, in cents from A4 = 440 Hz (−50 … 50 when estimated; from
    /// the A4 given otherwise: about −101 for 415 Hz). The keys are named on that grid.
    pub tuning: f64,
    /// Samples per frame step.
    pub hop: usize,
    /// Frames analysed.
    pub frames: usize,
}

/// Equivalent rectangular bandwidth of the ear's filter at `hz` (Glasberg & Moore 1990), in Hz.
pub fn erb(hz: f64) -> f64 {
    24.7 * (4.37 * hz / 1000.0 + 1.0)
}

/// A band's width, in ERB.
const BAND: f64 = 0.15;

/// The Hann window's main lobe, x in bins from its centre (1 at 0, 0.5 at ±1, 0 from ±2 on).
fn lobe(x: f64) -> f64 {
    let a = x.abs();
    if a >= 2.0 {
        0.0
    } else if a < 1e-9 {
        1.0
    } else if (a - 1.0).abs() < 1e-9 {
        0.5
    } else {
        ((PI * a).sin() / (PI * a * (1.0 - a * a))).abs()
    }
}

/// The frequency bands the model is fitted in: the FFT bins of a frame pooled, a band 0.15 ERB wide and a bin at
/// least.
#[derive(Clone, Debug)]
pub struct Bands {
    /// Band i holds the bins edges\[i\] .. edges\[i + 1\].
    pub edges: Vec<usize>,
    /// Hz per bin.
    pub df: f64,
    /// The band of bin edges\[0\] + i.
    of: Vec<u32>,
}

impl Bands {
    /// The bands of frames of `n` samples at `rate` Hz, from `flo` to `fhi` Hz.
    pub fn new(rate: f64, n: usize, flo: f64, fhi: f64) -> Self {
        let df = rate / n as f64;
        let top = ((fhi / df).floor().max(0.0) as usize).min(n / 2);
        let mut e = ((flo / df).floor().max(1.0) as usize).min(top);
        let (mut edges, mut of) = (vec![e], Vec::new());
        while e < top {
            let w = ((BAND * erb(e as f64 * df) / df).round() as usize).max(1);
            let next = (e + w).min(top);
            of.resize(of.len() + next - e, edges.len() as u32 - 1);
            e = next;
            edges.push(e);
        }
        Bands { edges, df, of }
    }

    /// How many bands.
    pub fn len(&self) -> usize {
        self.edges.len() - 1
    }

    /// No band at all (a range that holds no bin).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// One past the last bin.
    pub fn top(&self) -> usize {
        self.edges[self.edges.len() - 1]
    }

    /// A frame's magnitudes (bins 0 …) pooled into `out`: each band the sum of its bins.
    pub fn pool(&self, mag: &[f64], out: &mut [f64]) {
        for (o, e) in out.iter_mut().zip(self.edges.windows(2)) {
            *o = mag[e[0]..e[1]].iter().sum();
        }
    }

    /// Adds to `out` what a sinusoid of amplitude `a` at `hz` gives in each band.
    pub fn add_partial(&self, hz: f64, a: f64, out: &mut [f64]) {
        let (nu, first) = (hz / self.df, self.edges[0]);
        let (j0, j1) = (
            (nu - 2.0).ceil().max(first as f64) as usize,
            (nu + 2.0).floor(),
        );
        if j1 < 0.0 {
            return;
        }
        for j in j0..=(j1 as usize).min(self.top().saturating_sub(1)) {
            out[self.of[j - first] as usize] += a * lobe(j as f64 - nu);
        }
    }
}

/// The frames of `x`: `each(t, magnitudes)` for t = 0 … len / hop, frame t a periodic Hann window of `n` samples
/// centred on t·hop (zeros outside the signal), its first `bins` magnitudes scaled so a sinusoid of amplitude A
/// reads A at its peak.
fn frames_each(x: &[f64], n: usize, hop: usize, bins: usize, mut each: impl FnMut(usize, &[f64])) {
    let fft = RealFft::cached(n);
    let win: Vec<f64> = (0..n)
        .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos()) * 4.0 / n as f64)
        .collect();
    let (mut seg, mut spec) = (vec![0.0; n], vec![C64::ZERO; n / 2 + 1]);
    let mut mag = vec![0.0; bins];
    for t in 0..=x.len() / hop {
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
        for (m, s) in mag.iter_mut().zip(&spec) {
            *m = s.norm_sqr().sqrt();
        }
        each(t, &mag);
    }
}

/// `spec` at the fractional bin `pos` (between its two bins).
fn at(spec: &[f64], pos: f64) -> f64 {
    if pos.is_nan() || pos < 0.0 || pos >= (spec.len() - 1) as f64 {
        return 0.0;
    }
    let (i, u) = (pos as usize, pos.fract());
    spec[i] * (1.0 - u) + spec[i + 1] * u
}

/// How far from A4 = 440 Hz an instrument is tuned, in cents (−50 … 50), from a mean magnitude spectrum (`df` Hz
/// per bin): the shift of the semitone grid that collects most of it, Σ_m √S(f_m), over the notes a semitone of
/// which is two bins at least. 0 for a spectrum with no such note.
pub fn tuning(spec: &[f64], df: f64) -> f64 {
    let lo = (69.0 + 12.0 * (2.0 * df / 0.0595 / 440.0).log2()).ceil() as i32 + 1;
    let hi = (69.0 + 12.0 * ((spec.len() as f64 - 2.0) * df / 440.0).log2()).floor() as i32 - 1;
    if spec.len() < 4 || hi < lo {
        return 0.0;
    }
    let score = |c: f64| -> f64 {
        (lo..=hi)
            .map(|m| {
                at(
                    spec,
                    440.0 * 2f64.powf((m as f64 - 69.0 + c / 100.0) / 12.0) / df,
                )
                .sqrt()
            })
            .sum()
    };
    let s: Vec<f64> = (0..50).map(|i| score(-50.0 + 2.0 * i as f64)).collect();
    let best = (0..50).fold(0, |b, i| if s[i] > s[b] { i } else { b });
    // a parabola through the best step and its neighbours (the grid wraps: 50 cents up is 50 cents down)
    let (l, r) = (s[(best + 49) % 50], s[(best + 1) % 50]);
    let d = l - 2.0 * s[best] + r;
    let c = -50.0 + 2.0 * best as f64 + if d < 0.0 { (l - r) / d } else { 0.0 };
    if s[best] > 0.0 {
        (c + 50.0).rem_euclid(100.0) - 50.0
    } else {
        0.0
    }
}

/// The fundamental and the inharmonicity of a stiff string from the magnitude spectrum of its sound (`df` Hz per
/// bin, partials read up to `fhi` Hz): the (f0, B) whose comb k·f0·√(1 + B k²) collects most of it, Σ_k √S(f_k),
/// f0 within `reach` cents of `near`, B within `b` (its lowest and highest). With fewer than three partials under
/// `fhi`, B is the lowest allowed and only f0 is fitted. Returns (f0, B).
pub fn stiffness(
    spec: &[f64],
    df: f64,
    (near, reach): (f64, f64),
    b: (f64, f64),
    fhi: f64,
) -> (f64, f64) {
    let reach = reach.clamp(1.0, 50.0);
    let (bmin, bmax) = (b.0.max(0.0), b.1.max(b.0).max(0.0));
    let fhi = fhi.min((spec.len() as f64 - 2.0) * df);
    let hz = |c: f64| near * 2f64.powf(c / 1200.0);
    let partial = |f0: f64, b: f64, k: usize| k as f64 * f0 * (1.0 + b * (k * k) as f64).sqrt();
    // the same partials for every candidate: those the stiffest and sharpest one keeps under fhi
    let count = |b: f64| {
        (1..=192)
            .take_while(|&k| partial(hz(reach), b, k) <= fhi)
            .count()
    };
    let stiff = count(0.0) >= 3 && bmax > bmin;
    let kmax = if stiff {
        count(bmax).max(3)
    } else {
        count(bmin)
    };
    if kmax == 0 {
        return (near, bmin);
    }
    // s⁴ spreads B from its lowest: fine steps where it is small
    let stiffness = |s: f64| bmin + (bmax - bmin) * s.powi(4);
    let score = |c: f64, s: f64| -> f64 {
        let (f0, b) = (hz(c), stiffness(s));
        (1..=kmax)
            .map(|k| at(spec, partial(f0, b, k) / df).sqrt())
            .sum()
    };
    // a grid, then finer ones around the best
    let (mut c, mut s, mut best) = (0.0, 0.0, f64::NEG_INFINITY);
    for i in 0..=20 {
        for j in 0..=if stiff { 24 } else { 0 } {
            let (ci, sj) = (reach * (i as f64 / 10.0 - 1.0), j as f64 / 24.0);
            let v = score(ci, sj);
            if v > best {
                (c, s, best) = (ci, sj, v);
            }
        }
    }
    let (mut dc, mut ds) = (reach / 20.0, 1.0 / 48.0);
    for _ in 0..4 {
        let (c0, s0) = (c, s);
        for i in -2i32..=2 {
            for j in if stiff { -2i32..=2 } else { 0..=0 } {
                let ci = (c0 + dc * i as f64).clamp(-reach, reach);
                let sj = (s0 + ds * j as f64).clamp(0.0, 1.0);
                let v = score(ci, sj);
                if v > best {
                    (c, s, best) = (ci, sj, v);
                }
            }
        }
        dc /= 2.0;
        ds /= 2.0;
    }
    (hz(c), stiffness(s))
}

/// A note stays within this many cents of the instrument's grid (an octave stretched by a piano's tuner is less,
/// but for the last keys at both ends).
const GRID: f64 = 20.0;

/// The middle value of (value, weight) pairs: the one at which half the weight is passed.
fn median(mut of: Vec<(f64, f64)>) -> Option<f64> {
    of.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = of.iter().map(|f| f.1).sum::<f64>() / 2.0;
    let mut sum = 0.0;
    of.iter()
        .find(|f| {
            sum += f.1;
            sum >= half
        })
        .map(|f| f.0)
}

/// The inharmonicity is read in frames this many times longer than the fit's.
const LONG: usize = 4;

/// The partials an envelope is set at; between two of them it is interpolated (in log k).
const KNOTS: [usize; 15] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192];

/// The most inharmonic a string of this note is taken to be (a generous bound over pianos: 2e-3 at middle C,
/// doubling every ten semitones, 1e-3 at least).
fn stiffest(midi: u8) -> f64 {
    (2e-3 * 2f64.powf((midi as f64 - 60.0) / 10.0)).clamp(1e-3, 4e-2)
}

/// The key of a voice that is no note: a smooth bump of the spectrum, for what has no partials (a hammer's
/// knock, a breath, the room).
const NOISE: u8 = 255;
/// Bands between two such bumps (each twice as wide).
const BUMP: usize = 16;

/// The inharmonicity the first fit starts from: 1e-4 for the lowest strings (their many close partials are out
/// of place without it), falling to 0 an octave above E2.
fn usual(midi: u8) -> f64 {
    1e-4 * ((52.0 - midi as f64) / 12.0).clamp(0.0, 1.0)
}

/// One note of the model: where its partials are, its envelope, its spectrum over the bands.
#[derive(Clone, Debug)]
struct Voice {
    midi: u8,
    f0: f64,
    b: f64,
    /// Per knot, the bands' spectrum of the partials it holds (band, value).
    atoms: Vec<Vec<(u32, f64)>>,
    /// The envelope at the knots.
    env: Vec<f64>,
    /// The spectrum: Σ env · atoms, of sum 1.
    w: Vec<f64>,
    /// Its first band that is not empty.
    first: usize,
}

impl Voice {
    /// The note `midi` at `f0` Hz with inharmonicity `b`, its envelope falling as 1 / √k at first.
    fn new(midi: u8, f0: f64, b: f64, bands: &Bands) -> Voice {
        let mut v = Voice {
            midi,
            f0,
            b,
            atoms: Vec::new(),
            env: KNOTS.iter().map(|&k| 1.0 / (k as f64).sqrt()).collect(),
            w: vec![0.0; bands.len()],
            first: 0,
        };
        v.place(f0, b, bands);
        v
    }

    /// A raised cosine over the bands `centre` ± `BUMP`: noise, not a note.
    fn noise(centre: usize, bands: &Bands) -> Voice {
        let atom: Vec<(u32, f64)> = (centre.saturating_sub(BUMP - 1)
            ..(centre + BUMP).min(bands.len()))
            .map(|i| {
                let x = (i as f64 - centre as f64) / BUMP as f64;
                (i as u32, 0.5 + 0.5 * (PI * x).cos())
            })
            .collect();
        let mut v = Voice {
            midi: NOISE,
            f0: 0.0,
            b: 0.0,
            atoms: vec![atom],
            env: vec![1.0],
            w: vec![0.0; bands.len()],
            first: 0,
        };
        v.mix();
        v
    }

    /// Puts the partials at k·f0·√(1 + B k²), the envelope kept.
    fn place(&mut self, f0: f64, b: f64, bands: &Bands) {
        (self.f0, self.b) = (f0, b);
        let fhi = (bands.top() as f64 - 2.0) * bands.df;
        let mut dense = vec![vec![0.0; bands.len()]; KNOTS.len()];
        for k in 1..=KNOTS[KNOTS.len() - 1] {
            let f = k as f64 * f0 * (1.0 + b * (k * k) as f64).sqrt();
            if f > fhi && k > 1 {
                break;
            }
            let q = KNOTS.iter().rposition(|&n| n <= k).unwrap_or(0);
            if q + 1 == KNOTS.len() {
                bands.add_partial(f, 1.0, &mut dense[q]);
            } else {
                let u = (k as f64 / KNOTS[q] as f64).ln()
                    / (KNOTS[q + 1] as f64 / KNOTS[q] as f64).ln();
                bands.add_partial(f, 1.0 - u, &mut dense[q]);
                bands.add_partial(f, u, &mut dense[q + 1]);
            }
        }
        self.atoms = dense
            .iter()
            .map(|d| {
                d.iter()
                    .enumerate()
                    .filter(|(_, &v)| v > 0.0)
                    .map(|(i, &v)| (i as u32, v))
                    .collect()
            })
            .collect();
        self.mix();
    }

    /// The spectrum from the envelope, scaled to a sum of 1; returns the sum it had (the activations take it).
    fn mix(&mut self) -> f64 {
        self.w.fill(0.0);
        for (atom, &e) in self.atoms.iter().zip(&self.env) {
            for &(i, v) in atom {
                self.w[i as usize] += e * v;
            }
        }
        let sum: f64 = self.w.iter().sum();
        if sum > 0.0 {
            self.w.iter_mut().for_each(|v| *v /= sum);
            self.env.iter_mut().for_each(|v| *v /= sum);
        }
        self.first = self.w.iter().position(|&v| v > 0.0).unwrap_or(0);
        sum
    }
}

/// The model of one frame and what the updates need of it: `model` = Σ h w, `r1` = v · model^(β−2),
/// `r2` = model^(β−1).
fn ratios(
    v: &[f64],
    h: &[f64],
    voices: &[Voice],
    beta: f64,
    eps: f64,
    (model, r1, r2): (&mut [f64], &mut [f64], &mut [f64]),
) {
    model.fill(eps);
    for (voice, &a) in voices.iter().zip(h) {
        if a > 0.0 {
            for (m, w) in model[voice.first..].iter_mut().zip(&voice.w[voice.first..]) {
                *m += a * w;
            }
        }
    }
    for i in 0..v.len() {
        let m = model[i];
        if beta == 0.5 {
            let s = m.sqrt();
            r2[i] = 1.0 / s;
            r1[i] = v[i] / (m * s);
        } else if beta == 1.0 {
            r2[i] = 1.0;
            r1[i] = v[i] / m;
        } else {
            r2[i] = m.powf(beta - 1.0);
            r1[i] = v[i] * r2[i] / m;
        }
    }
}

/// Fits the activations `h` (frames × voices) and the voices' envelopes to the bands' spectrogram `v` (frames ×
/// nb): `iters` multiplicative updates of the β-divergence plus `sparse` Σ √h over the notes, the envelopes every
/// other one.
fn fit(
    v: &[f64],
    nb: usize,
    voices: &mut [Voice],
    h: &mut [f64],
    beta: f64,
    sparse: f64,
    iters: usize,
) {
    let j = voices.len();
    if j == 0 || nb == 0 || v.is_empty() {
        return;
    }
    let frames = v.len() / nb;
    // the exponent that makes each update a descent (Févotte & Idier 2011)
    let gamma = if beta < 1.0 {
        1.0 / (2.0 - beta)
    } else if beta > 2.0 {
        1.0 / (beta - 1.0)
    } else {
        1.0
    };
    let eps = 1e-9 * (v.iter().sum::<f64>() / v.len() as f64).max(1e-300);
    let (mut model, mut r1, mut r2) = (vec![0.0; nb], vec![0.0; nb], vec![0.0; nb]);
    let (mut num, mut den) = (vec![0.0; j * nb], vec![0.0; j * nb]);
    for it in 0..iters {
        for t in 0..frames {
            let (vt, ht) = (&v[t * nb..][..nb], &mut h[t * j..][..j]);
            ratios(vt, ht, voices, beta, eps, (&mut model, &mut r1, &mut r2));
            let mut top = 0.0f64;
            for (voice, a) in voices.iter().zip(ht.iter_mut()) {
                if *a > 0.0 {
                    let (mut n, mut d) = (0.0, 0.0);
                    for ((w, x), y) in voice.w[voice.first..]
                        .iter()
                        .zip(&r1[voice.first..])
                        .zip(&r2[voice.first..])
                    {
                        n += w * x;
                        d += w * y;
                    }
                    // the penalty's tangent at the present value: λ / (2 √h)
                    if voice.midi != NOISE {
                        d += 0.5 * sparse / a.sqrt();
                    }
                    *a *= (n / d.max(1e-300)).powf(gamma);
                    top = top.max(*a);
                }
            }
            // what has fallen 80 dB under the frame's loudest note is out of it for good
            if it >= 3 {
                for a in ht.iter_mut() {
                    if *a < 1e-4 * top {
                        *a = 0.0;
                    }
                }
            }
        }
        if it % 2 == 0 {
            continue;
        }
        num.fill(0.0);
        den.fill(0.0);
        for t in 0..frames {
            let (vt, ht) = (&v[t * nb..][..nb], &h[t * j..][..j]);
            ratios(vt, ht, voices, beta, eps, (&mut model, &mut r1, &mut r2));
            for (p, (voice, &a)) in voices.iter().zip(ht).enumerate() {
                if a > 0.0 {
                    let f = voice.first;
                    for (n, x) in num[p * nb + f..(p + 1) * nb].iter_mut().zip(&r1[f..]) {
                        *n += a * x;
                    }
                    for (d, y) in den[p * nb + f..(p + 1) * nb].iter_mut().zip(&r2[f..]) {
                        *d += a * y;
                    }
                }
            }
        }
        for (p, voice) in voices.iter_mut().enumerate() {
            for (atom, e) in voice.atoms.iter().zip(voice.env.iter_mut()) {
                let (mut n, mut d) = (0.0, 0.0);
                for &(i, x) in atom {
                    n += x * num[p * nb + i as usize];
                    d += x * den[p * nb + i as usize];
                }
                if d > 0.0 {
                    *e *= (n / d).powf(gamma);
                }
            }
            let sum = voice.mix();
            if sum > 0.0 {
                for t in 0..frames {
                    h[t * j + p] *= sum;
                }
            }
        }
    }
}

/// The loudest note is looked for this far on each side of a frame, in seconds: a quiet passage keeps its notes.
const AROUND: f64 = 1.5;
/// Nothing is a note this far under the loudest note of the whole stretch (40 dB).
const NEVER: f64 = 0.01;
/// A note is struck again where it grows by this over one frame's length while it sounds.
const AGAIN: f64 = 1.5;
/// The steepest step of an attack, as a part of its whole rise over a frame's length (a Hann window centred on
/// it lets 0.47 in within a quarter of its length; a beat of 0.3 s, a fifth).
const SHARP: f64 = 0.35;

/// A note gives this part of its spectrum at least to bands where no other note gives more.
const LEAD: f64 = 0.33;

/// A stretch of one voice over the floor: where it starts (in frames, between two of them) and ends, its loudest,
/// and whether it follows another stretch of the voice (struck again).
#[derive(Clone, Copy)]
struct Stretch {
    voice: usize,
    start: f64,
    end: usize,
    level: f64,
    follows: bool,
}

/// What the notes are cut from: the bands' spectrogram `v` (frames × nb), the voices and their activations `h`
/// (frames × voices).
struct Fitted<'a> {
    v: &'a [f64],
    h: &'a [f64],
    voices: &'a [Voice],
    bands: &'a Bands,
}

impl Fitted<'_> {
    fn frames(&self) -> usize {
        self.h.len() / self.voices.len().max(1)
    }

    /// How loud voice `q` is in frame `t`.
    fn act(&self, q: usize, t: usize) -> f64 {
        self.h[t * self.voices.len() + q]
    }

    /// How much the bands of voice `q`'s partials grow from frame t − 1 to t (t ≥ 1).
    fn rise(&self, q: usize, t: usize) -> f64 {
        let nb = self.bands.len();
        let (now, was) = (&self.v[t * nb..][..nb], &self.v[(t - 1) * nb..][..nb]);
        let grow = now.iter().zip(was).map(|(a, b)| (a - b).max(0.0));
        self.voices[q].w.iter().zip(grow).map(|(w, g)| w * g).sum()
    }

    /// Whether voice `q` is on a partial (2 … 32) of the lower voice `low`, within 35 cents.
    fn on_partial(&self, q: usize, low: usize) -> bool {
        let (q, low) = (&self.voices[q], &self.voices[low]);
        low.f0 < q.f0
            && (2..=32).any(|k| {
                let f = k as f64 * low.f0 * (1.0 + low.b * (k * k) as f64).sqrt();
                (1200.0 * (q.f0 / f).log2()).abs() < 35.0
            })
    }
}

/// The notes of a fit.
fn events(fit: &Fitted, p: &Multipitch, rate: f64) -> Vec<Note> {
    let (frames, j) = (fit.frames(), fit.voices.len());
    let notes: Vec<usize> = (0..j).filter(|&q| fit.voices[q].midi != NOISE).collect();
    let span = (p.frame / p.hop.max(1)).max(1);
    // a click lasts 0.7 frame from its start to the floor: a note is longer than that by its own length
    let least = (0.7 * p.frame as f64 + p.min_note * rate) / p.hop as f64;
    // the floor of each frame: under the loudest note around it
    let loud: Vec<f64> = (0..frames)
        .map(|t| notes.iter().fold(0.0f64, |a, &q| a.max(fit.act(q, t))))
        .collect();
    let top = loud.iter().fold(0.0f64, |a, &b| a.max(b));
    if top <= 0.0 {
        return Vec::new();
    }
    let (reach, gain) = (
        (AROUND * rate / p.hop as f64) as usize,
        10f64.powf(p.floor_db / 20.0),
    );
    let on: Vec<f64> = (0..frames)
        .map(|t| {
            let near = &loud[t.saturating_sub(reach)..(t + reach + 1).min(frames)];
            (gain * near.iter().fold(0.0f64, |a, &b| a.max(b))).max(NEVER * top)
        })
        .collect();

    let mut found: Vec<Stretch> = Vec::new();
    for &v in &notes {
        let a = |t: usize| fit.act(v, t);
        let (mut t, mut free, mut follows) = (0, 0, false);
        while t < frames {
            if a(t) < on[t] {
                t += 1;
                follows = false;
                continue;
            }
            // Its start, read in the spectrogram itself: where the bands of its partials rise most (the frames
            // smooth an attack into the window's own shape, steepest where the window is centred on it), between
            // two frames. Its own activation may lag: the first instants of a string seldom look like the rest.
            let look = (t + span + 2).min(frames);
            let from = t.saturating_sub(2 * span).max(free).max(1);
            let rise = |u: usize| fit.rise(v, u);
            let best = (from..look.max(from + 1).min(frames)).fold(from, |b, u| {
                if rise(u) > rise(b) {
                    u
                } else {
                    b
                }
            });
            let mut start = best as f64 - 0.5;
            if best > from && best + 1 < look {
                let (l, c, r) = (rise(best - 1), rise(best), rise(best + 1));
                if l - 2.0 * c + r < 0.0 {
                    start += 0.5 * (l - r) / (l - 2.0 * c + r);
                }
            }
            let (mut u, mut level, mut again) =
                (t + 1, (t..look).map(a).fold(0.0f64, f64::max), false);
            while u < frames && a(u) >= 0.5 * on[u] {
                // struck again: it grows, and sharply (a beat between two strings swells slowly)
                if u >= t + 2 * span && a(u) >= on[u] && a(u) >= AGAIN * a(u - span) {
                    let step = (u + 1 - span..=u)
                        .map(|w| a(w) - a(w - 1))
                        .fold(0.0f64, f64::max);
                    if step >= SHARP * (a(u) - a(u - span)) {
                        again = true;
                        break;
                    }
                }
                level = level.max(a(u));
                u += 1;
            }
            let end = if again { u + 1 - span } else { u };
            found.push(Stretch {
                voice: v,
                start: start.max(0.0),
                end,
                level,
                follows,
            });
            (t, free, follows) = (end.max(t + 1), end, again);
        }
    }

    // A note leads somewhere: of what it gives the bands over its first frames, the part that goes to bands where
    // it gives more than any other note must be LEAD at least. What does not is made of other notes: a partial of
    // a lower one (its envelope is smooth only roughly, and not still), or the common root of higher ones.
    let nb = fit.bands.len();
    let (mut mine, mut theirs) = (vec![0.0f64; nb], vec![0.0f64; nb]);
    let ghost: Vec<bool> = found
        .iter()
        .map(|s| {
            let t = (s.start.round() as usize).min(frames - 1);
            let to = (t + span).min(frames);
            theirs.fill(0.0);
            for &q in &notes {
                let a: f64 = (t..to).map(|u| fit.act(q, u)).sum();
                if q == s.voice {
                    mine.iter_mut()
                        .zip(&fit.voices[q].w)
                        .for_each(|(m, w)| *m = a * w);
                } else if a > 0.0 {
                    theirs
                        .iter_mut()
                        .zip(&fit.voices[q].w)
                        .for_each(|(o, w)| *o = (*o).max(a * w));
                }
            }
            let led: f64 = mine
                .iter()
                .zip(&theirs)
                .filter(|(m, o)| m > o)
                .map(|(m, _)| m)
                .sum();
            led < LEAD * mine.iter().sum::<f64>()
        })
        .collect();
    // A note that grows while it sounds because another starts on one of its partials was not struck again: the
    // stretches of a voice are joined across such a rise.
    let lent = |s: &Stretch| {
        s.follows
            && found.iter().zip(&ghost).any(|(o, &g)| {
                !g && (o.start - s.start).abs() <= span as f64 && fit.on_partial(o.voice, s.voice)
            })
    };
    let mut joined: Vec<Stretch> = Vec::new();
    let mut open = false; // the last note kept is the stretch just before this one
    for (s, &g) in found.iter().zip(&ghost) {
        match joined.last_mut() {
            Some(last) if open && lent(s) => {
                (last.end, last.level) = (s.end, last.level.max(s.level))
            }
            _ => {
                open = !g;
                if open {
                    joined.push(*s);
                }
            }
        }
    }
    let mut out: Vec<Note> = joined
        .iter()
        .filter(|s| s.end as f64 - s.start >= least)
        .map(|s| Note {
            start: (s.start * p.hop as f64).round() as usize,
            end: s.end * p.hop,
            midi: fit.voices[s.voice].midi,
            pitch: 69.0 + 12.0 * (fit.voices[s.voice].f0 / 440.0).log2(),
            level: 20.0 * (s.level / 2.0).log10(),
            stiffness: fit.voices[s.voice].b,
        })
        .collect();
    out.sort_by_key(|n| (n.start, n.midi));
    out
}

/// The notes of `x` at `rate` Hz, when several sound together. See the module's head for the method.
///
/// # Panics
/// If the frame is not a power of two ≥ 4, or the hop is 0.
pub fn transcribe(x: &[f64], rate: f64, p: &Multipitch) -> Transcription {
    let (n, hop) = (p.frame, p.hop);
    assert!(hop > 0, "the hop must be at least a sample");
    let frames = 1 + x.len() / hop;
    let none = || Transcription {
        notes: Vec::new(),
        tuning: 0.0,
        hop,
        frames,
    };
    let df = rate / n as f64;
    let fhi = p.fmax.min(0.45 * rate);
    let hz = |m: u8, cents: f64| 440.0 * 2f64.powf((m as f64 - 69.0 + cents / 100.0) / 12.0);
    // the notes the frame can tell from the zero frequency and that have a partial under the top
    // the grid given, in cents from 440 Hz (a NaN or a negative A4 is none)
    let given =
        p.a4.filter(|a| *a > 0.0 && a.is_finite())
            .map(|a| 1200.0 * (a / 440.0).log2());
    let base = given.unwrap_or(0.0);
    let range: Vec<u8> = (p.lo..=p.hi.min(127))
        .filter(|&m| hz(m, base) >= 2.5 * df && hz(m, base) < fhi - 3.0 * df)
        .collect();
    let Some(&lowest) = range.first() else {
        return none();
    };
    let bands = Bands::new(rate, n, hz(lowest, base - 50.0) - 2.0 * df, fhi);
    let (nb, top) = (bands.len(), bands.top());
    if nb < 8 || x.is_empty() {
        return none();
    }

    // 1. the bands' spectrogram, and the mean spectrum
    let (mut v, mut mean) = (vec![0.0; frames * nb], vec![0.0; top]);
    frames_each(x, n, hop, top, |t, mag| {
        bands.pool(mag, &mut v[t * nb..][..nb]);
        mean.iter_mut().zip(mag).for_each(|(m, s)| *m += s);
    });
    if !v.iter().any(|&s| s > 0.0) {
        return none();
    }

    // 2. the grid; 3. every note of the range and the noise, each frame's spectrum shared out at first
    let cents = given.unwrap_or_else(|| tuning(&mean, df));
    let mut voices: Vec<Voice> = range
        .iter()
        .map(|&m| {
            Voice::new(
                m,
                hz(m, cents),
                if p.stiff { usual(m) } else { 0.0 },
                &bands,
            )
        })
        .chain((0..=nb / BUMP).map(|i| Voice::noise(i * BUMP, &bands)))
        .collect();
    let mut j = voices.len();
    let mut h = vec![0.0; frames * j];
    for t in 0..frames {
        let vt = &v[t * nb..][..nb];
        for (q, voice) in voices.iter().enumerate() {
            let (dot, own) = voice
                .w
                .iter()
                .zip(vt)
                .fold((0.0, 0.0), |(d, o), (w, s)| (d + w * s, o + w * w));
            h[t * j + q] = dot / (own * j as f64).max(1e-300);
        }
    }
    fit(
        &v,
        nb,
        &mut voices,
        &mut h,
        p.beta,
        p.sparsity,
        p.iterations,
    );

    // the notes never heard are left out
    let peak = |h: &[f64], j: usize, q: usize| (0..frames).fold(0.0f64, |a, t| a.max(h[t * j + q]));
    let peaks: Vec<f64> = (0..j).map(|q| peak(&h, j, q)).collect();
    let loudest = (0..j)
        .filter(|&q| voices[q].midi != NOISE)
        .fold(0.0f64, |a, q| a.max(peaks[q]));
    let keep: Vec<usize> = (0..j)
        .filter(|&q| voices[q].midi == NOISE || peaks[q] >= 0.3 * NEVER * loudest)
        .collect();
    let mut kept = vec![0.0; frames * keep.len()];
    for t in 0..frames {
        for (q, &old) in keep.iter().enumerate() {
            kept[t * keep.len() + q] = h[t * j + old];
        }
    }
    voices = keep.iter().map(|&q| voices[q].clone()).collect();
    (h, j) = (kept, keep.len());

    // 4. each note's own partials, from the spectrum averaged where it sounds; the fit again
    if p.stiff {
        // frames four times as long: a string's partials stay where they are, and a low one's are close
        let (long, top) = (LONG * n, LONG * top);
        // Each note's spectrum: the frames where it sounds, as loud as it does, less what the other voices
        // explain there (the partials of a note an octave above would draw its comb to them), so its own
        // partials and what nothing explains yet are left.
        let mut own = vec![0.0; j * top];
        let (mut model, mut rest) = (vec![0.0; nb], vec![0.0; nb]);
        frames_each(x, long, hop, top, |t, mag| {
            let (vt, ht) = (&v[t * nb..][..nb], &h[t * j..][..j]);
            model.fill(0.0);
            for (voice, &a) in voices.iter().zip(ht) {
                if a > 0.0 {
                    model
                        .iter_mut()
                        .zip(&voice.w)
                        .for_each(|(m, w)| *m += a * w);
                }
            }
            for (q, &a) in ht.iter().enumerate() {
                if a > 0.0 && voices[q].midi != NOISE {
                    for (b, r) in rest.iter_mut().enumerate() {
                        let others = model[b] - a * voices[q].w[b];
                        *r = a * (1.0 - others / model[b].max(vt[b]).max(1e-300)).clamp(0.0, 1.0);
                    }
                    let first = bands.edges[0];
                    for (i, (o, s)) in own[q * top..][..top]
                        .iter_mut()
                        .zip(mag)
                        .enumerate()
                        .skip(LONG * first)
                    {
                        *o += rest[bands.of[i / LONG - first] as usize] * s;
                    }
                }
            }
        });
        let notes: Vec<usize> = (0..j).filter(|&q| voices[q].midi != NOISE).collect();
        let spec = |q: usize| &own[q * top..][..top];
        let mut placed: Vec<(f64, f64)> = notes
            .iter()
            .map(|&q| {
                let near = (voices[q].f0, 40.0);
                stiffness(
                    spec(q),
                    df / LONG as f64,
                    near,
                    (0.0, stiffest(voices[q].midi)),
                    fhi,
                )
            })
            .collect();
        // The instrument's tuning as its notes say it: a note far from that grid has slid onto another note's
        // partials, and is fitted again near the grid.
        let dev = |q: usize, f0: f64| 1200.0 * (f0 / hz(voices[q].midi, 0.0)).log2();
        let by: Vec<(f64, f64)> = notes
            .iter()
            .zip(&placed)
            .map(|(&q, f)| (dev(q, f.0), peak(&h, j, q)))
            .collect();
        let middle = median(by).unwrap_or(cents);
        for (i, &q) in notes.iter().enumerate() {
            if (dev(q, placed[i].0) - middle).abs() > GRID {
                let near = (hz(voices[q].midi, middle), GRID);
                let b = (0.0, stiffest(voices[q].midi));
                placed[i] = stiffness(spec(q), df / LONG as f64, near, b, fhi);
            }
        }
        for (&q, &(f0, b)) in notes.iter().zip(&placed) {
            voices[q].place(f0, b, &bands);
        }
        fit(
            &v,
            nb,
            &mut voices,
            &mut h,
            p.beta,
            p.sparsity,
            (p.iterations * 2).div_ceil(3),
        );
    }

    // the tuning as the notes were fitted
    let fitted: Vec<(f64, f64)> = voices
        .iter()
        .enumerate()
        .filter(|(_, v)| v.midi != NOISE)
        .map(|(q, v)| (1200.0 * (v.f0 / hz(v.midi, 0.0)).log2(), peak(&h, j, q)))
        .collect();
    let tuned = median(fitted).unwrap_or(cents);

    let fit = Fitted {
        v: &v,
        h: &h,
        voices: &voices,
        bands: &bands,
    };
    Transcription {
        notes: events(&fit, p, rate),
        tuning: tuned,
        hop,
        frames,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals;

    const RATE: f64 = 22050.0;

    fn hz(midi: f64) -> f64 {
        440.0 * 2f64.powf((midi - 69.0) / 12.0)
    }

    /// Struck strings (midi, start in seconds, B) for `len` seconds at RATE, `cents` off A4 = 440 Hz.
    fn strings(notes: &[(u8, f64, f64)], len: f64, cents: f64) -> Vec<f64> {
        let mut x = vec![0.0; (len * RATE) as usize];
        for (i, &(m, at, b)) in notes.iter().enumerate() {
            let a0 = (at * RATE) as usize;
            let s = signals::string(
                x.len() - a0,
                hz(m as f64 + cents / 100.0) / RATE,
                b,
                1.5 * RATE,
                0.3,
                7 + i as u64,
            );
            x[a0..].iter_mut().zip(&s).for_each(|(o, v)| *o += v);
        }
        x
    }

    /// The settings of the tests: a narrower range than the default (shorter fits).
    fn settings() -> Multipitch {
        Multipitch {
            lo: 45,
            hi: 88,
            fmax: 4000.0,
            ..Multipitch::new(RATE)
        }
    }

    fn keys(t: &Transcription) -> Vec<u8> {
        let mut k: Vec<u8> = t.notes.iter().map(|n| n.midi).collect();
        k.sort();
        k
    }

    /// The notes found for the notes `played` (midi, start in seconds), each within 25 ms of its start. Whatever
    /// else is found must be 10 dB at least under the loudest note: the method's floor is 20 dB under it, and a
    /// partial that changes while its note sounds may pass it.
    fn found(t: &Transcription, played: &[(u8, f64)]) -> Vec<Note> {
        let near = |n: &Note, (m, at): (u8, f64)| {
            n.midi == m && (n.start as f64 / RATE - at).abs() < 0.025
        };
        let top = t
            .notes
            .iter()
            .fold(f64::NEG_INFINITY, |a, n| a.max(n.level));
        for n in &t.notes {
            assert!(n.end > n.start && n.level.is_finite(), "{n:?}");
            let known = played.iter().any(|&p| near(n, p));
            assert!(
                known || n.level < top - 10.0,
                "{n:?} is no note played ({:?})",
                t.notes
            );
        }
        played
            .iter()
            .map(|&p| {
                *t.notes
                    .iter()
                    .find(|n| near(n, p))
                    .unwrap_or_else(|| panic!("{p:?} in {:?}", t.notes))
            })
            .collect()
    }

    #[test]
    fn the_lobe_is_the_hann_window_s() {
        // a sinusoid between two bins, through the frames: its magnitudes are the lobe, to 1 %
        let n = 1024;
        let x: Vec<f64> = (0..4 * n)
            .map(|i| (2.0 * PI * 100.3 * i as f64 / n as f64).cos())
            .collect();
        frames_each(&x, n, n, 128, |t, mag| {
            if t == 2 {
                for (j, m) in mag.iter().enumerate().take(103).skip(99) {
                    let want = lobe(j as f64 - 100.3);
                    assert!((m - want).abs() < 0.01, "bin {j}: {m} for {want}");
                }
            }
        });
        assert_eq!(
            (lobe(0.0), lobe(1.0), lobe(-1.0), lobe(2.0), lobe(3.5)),
            (1.0, 0.5, 0.5, 0.0, 0.0)
        );
    }

    #[test]
    fn the_bands_cover_the_bins_once() {
        let b = Bands::new(44100.0, 4096, 25.0, 8000.0);
        assert!(b.edges.windows(2).all(|e| e[1] > e[0]));
        assert_eq!((b.edges[0], b.top()), (2, 743));
        // one bin a band at 200 Hz, 0.15 ERB (68 Hz: six bins) at 4 kHz
        let width = |hz: f64| {
            let i = b.edges.partition_point(|&e| (e as f64) * b.df <= hz) - 1;
            b.edges[i + 1] - b.edges[i]
        };
        assert_eq!((width(200.0), width(4000.0)), (1, 6));
        let mag: Vec<f64> = (0..b.top()).map(|i| i as f64).collect();
        let mut out = vec![0.0; b.len()];
        b.pool(&mag, &mut out);
        assert_eq!(
            out.iter().sum::<f64>(),
            (b.edges[0]..b.top()).map(|i| i as f64).sum::<f64>()
        );
        // a partial gives its lobe's bins: 2 in all for a Hann window, wherever it is
        out.fill(0.0);
        b.add_partial(1000.3, 1.0, &mut out);
        assert!(
            (out.iter().sum::<f64>() - 2.0).abs() < 0.02,
            "{}",
            out.iter().sum::<f64>()
        );
    }

    #[test]
    fn the_tuning_of_a_chord() {
        // 23 cents sharp: read within 3 cents; nothing: 0
        let x = strings(
            &[
                (60, 0.0, 0.0),
                (64, 0.0, 0.0),
                (67, 0.0, 0.0),
                (72, 0.0, 0.0),
            ],
            1.0,
            23.0,
        );
        let (n, top) = (2048, 800);
        let mut mean = vec![0.0; top];
        frames_each(&x, n, 512, top, |_, mag| {
            mean.iter_mut().zip(mag).for_each(|(m, s)| *m += s)
        });
        let c = tuning(&mean, RATE / n as f64);
        assert!((c - 23.0).abs() < 3.0, "{c}");
        assert_eq!(tuning(&vec![0.0; top], RATE / n as f64), 0.0);
    }

    #[test]
    fn the_stiffness_of_a_string() {
        // f0 7 cents over A2 and B = 3e-4: f0 within 3 cents, B within 5 %; a harmonic sound: B under 1e-5
        let (n, top) = (8192, 3000);
        for b in [3e-4, 0.0] {
            let f0 = hz(45.07);
            let x = signals::string(2 * n, f0 / RATE, b, 2.0 * RATE, 0.3, 3);
            let mut mean = vec![0.0; top];
            frames_each(&x[..2 * n], n, n / 4, top, |_, mag| {
                mean.iter_mut().zip(mag).for_each(|(m, s)| *m += s)
            });
            let (f, got) = stiffness(
                &mean,
                RATE / n as f64,
                (hz(45.0), 40.0),
                (0.0, 1e-3),
                8000.0,
            );
            assert!(
                (1200.0 * (f / f0).log2()).abs() < 3.0,
                "f0 {f} for {f0}, B {got} for {b}"
            );
            if b > 0.0 {
                assert!((got / b - 1.0).abs() < 0.05, "B {got} for {b}");
            } else {
                assert!(got < 1e-5, "B {got}");
            }
        }
    }

    #[test]
    fn one_note_then_a_chord() {
        // A3 alone at 0.2 s, then C4 E4 G4 together at 0.9 s: the four notes, each start within 25 ms, each pitch
        // within 5 cents, the chord's notes lasting to the end (within 0.2 s)
        let played = [(57u8, 0.2), (60, 0.9), (64, 0.9), (67, 0.9)];
        let x = strings(&played.map(|(m, at)| (m, at, 0.0)), 1.8, 0.0);
        let t = transcribe(&x, RATE, &settings());
        for (n, (m, _)) in found(&t, &played).iter().zip(played) {
            assert!((n.pitch - m as f64).abs() < 0.05, "{n:?}");
            assert!(m == 57 || n.end as f64 / RATE > 1.6, "{n:?}");
        }
        assert!(t.tuning.abs() < 3.0, "{}", t.tuning);
        assert_eq!(t.frames, 1 + x.len() / t.hop);
    }

    #[test]
    fn stiff_strings_out_of_tune() {
        // a piano-like chord (E3 B3 D4, stiffer as they rise), 23 cents sharp: the notes, the tuning within
        // 3 cents, each pitch within 3 cents, each B within 25 %
        let played = [(52u8, 0.2, 2e-4), (59, 0.2, 3.2e-4), (62, 0.2, 4e-4)];
        let x = strings(&played, 1.4, 23.0);
        let t = transcribe(&x, RATE, &settings());
        assert!((t.tuning - 23.0).abs() < 3.0, "{}", t.tuning);
        for (n, (_, _, b)) in found(&t, &played.map(|(m, at, _)| (m, at)))
            .iter()
            .zip(played)
        {
            assert!((n.pitch - n.midi as f64 - 0.23).abs() < 0.03, "{n:?}");
            assert!((n.stiffness / b - 1.0).abs() < 0.25, "{n:?} for B {b}");
        }
        // told to take the strings as harmonic, it reports none
        let plain = transcribe(
            &x,
            RATE,
            &Multipitch {
                stiff: false,
                ..settings()
            },
        );
        assert!(plain.notes.iter().all(|n| n.stiffness == 0.0));
    }

    #[test]
    fn the_a4_given() {
        // a chord at A4 = 415 Hz (101 cents under 440): told so, the keys are those played and the tuning reads
        // −101 cents within 3; left to itself, it reads the nearest grid: a semitone under, in tune within 3 cents
        let played = [(57u8, 0.2), (61, 0.2), (64, 0.2)];
        let cents = 1200.0 * (415.0f64 / 440.0).log2();
        let x = strings(&played.map(|(m, at)| (m, at, 0.0)), 1.2, cents);
        let told = transcribe(
            &x,
            RATE,
            &Multipitch {
                a4: Some(415.0),
                ..settings()
            },
        );
        assert!((told.tuning - cents).abs() < 3.0, "{}", told.tuning);
        for (n, (m, _)) in found(&told, &played).iter().zip(played) {
            assert!((n.pitch - (m as f64 + cents / 100.0)).abs() < 0.05, "{n:?}");
        }
        let alone = transcribe(&x, RATE, &settings());
        assert!(
            (alone.tuning - (cents + 100.0)).abs() < 3.0,
            "{}",
            alone.tuning
        );
        found(&alone, &played.map(|(m, at)| (m - 1, at)));
        // an A4 that cannot be is none given
        let odd = Multipitch {
            a4: Some(f64::NAN),
            ..settings()
        };
        assert_eq!(transcribe(&x, RATE, &odd), alone);
    }

    #[test]
    fn an_octave_and_a_key_struck_twice() {
        // C3 and C4 together are two notes; E4 at 0.2 s and again at 0.9 s is two notes
        let played = [(48u8, 0.2), (60, 0.2), (64, 0.2), (64, 0.9)];
        let x = strings(&played.map(|(m, at)| (m, at, 0.0)), 1.6, 0.0);
        let t = transcribe(&x, RATE, &settings());
        let notes = found(&t, &played);
        assert!(notes[2].end <= notes[3].start + t.hop, "{notes:?}");
    }

    #[test]
    fn loudness_silence_and_noise() {
        let x = strings(&[(57, 0.2, 0.0), (61, 0.2, 0.0)], 1.2, 0.0);
        let t = transcribe(&x, RATE, &settings());
        // the same notes a hundred times quieter (the criterion has one degree: no level in it), and twice in a row
        let quiet: Vec<f64> = x.iter().map(|v| v * 0.01).collect();
        let q = transcribe(&quiet, RATE, &settings());
        found(&t, &[(57, 0.2), (61, 0.2)]);
        assert_eq!(keys(&q), keys(&t));
        for (a, b) in t.notes.iter().zip(&q.notes) {
            assert!(
                a.start.abs_diff(b.start) <= 2 && (a.level - b.level - 40.0).abs() < 0.1,
                "{a:?} {b:?}"
            );
        }
        assert_eq!(transcribe(&x, RATE, &settings()), t);
        // nothing in silence, nothing in a sound too short or too low for the frame, no NaN
        assert!(transcribe(&vec![0.0; 20000], RATE, &settings())
            .notes
            .is_empty());
        assert!(transcribe(&[], RATE, &settings()).notes.is_empty());
        assert!(transcribe(&x[..100], RATE, &settings())
            .notes
            .iter()
            .all(|n| n.level.is_finite()));
        assert!(transcribe(&x, 20.0, &Multipitch::new(20.0))
            .notes
            .is_empty());
        // white noise has no partials: a few short notes at most (here none lasts half a second)
        let n = transcribe(&signals::noise(30000, 5), RATE, &settings());
        assert!(
            n.notes
                .iter()
                .all(|n| (n.end - n.start) as f64 / RATE < 0.5 && n.level.is_finite()),
            "{:?}",
            n.notes
        );
    }
}
