// effects.rs — the catalog of processing: one descriptor table, the single source of truth for the engine, the
// UI (the side panel is generated from it) and the recipe JSON. Each effect lists its parameters with their range,
// default, unit and help; `apply` runs an effect on a rendered copy of a range, parameters in table order.
// Adding an effect = one entry here + one arm in `apply` + its test (the DSP in dsp/). Nothing to change in the UI.

use crate::dsp::biquad::{run_all, Biquad, Kind};
use crate::dsp::denoise::Denoise;
use crate::dsp::dynamics::{self, Compressor};
use crate::dsp::{decimate, design, fade, gain, loudness, normalize, silence, stereo};
use crate::json::Json;
use tfr::emd::{Emd, Stop};

pub struct Param {
    pub id: &'static str,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub step: f32,
    pub unit: &'static str,
    /// Named choices for an integer parameter (shown as a segmented control); empty: a slider.
    pub labels: &'static [&'static str],
    /// A slider whose travel is logarithmic (frequencies, times, ratios).
    pub log: bool,
    /// A set of toggles, one bit each (bit i: `labels[i]`), shown as chips; the value is their sum.
    pub mask: bool,
    /// When the parameter matters (empty: always): alternatives joined by `|`, each conditions joined by `&`, each
    /// `id=v,v…` or `id!=v,v…` on another parameter's value. The UI shows it only then.
    pub when: &'static str,
    /// Set by the UI's own tools, never shown as a control (the denoiser's noise-sample regions).
    pub hidden: bool,
    pub help: &'static str,
}

pub struct Effect {
    pub id: &'static str,
    pub name: &'static str,
    /// Icon name in the UI's icons.js.
    pub icon: &'static str,
    /// Shortcut shown in the UI (handled there).
    pub key: &'static str,
    pub help: &'static str,
    pub params: &'static [Param],
}

/// A slider.
#[allow(clippy::too_many_arguments)]
const fn slider(
    id: &'static str,
    name: &'static str,
    min: f32,
    max: f32,
    default: f32,
    step: f32,
    unit: &'static str,
    help: &'static str,
) -> Param {
    Param {
        id,
        name,
        min,
        max,
        default,
        step,
        unit,
        labels: &[],
        log: false,
        mask: false,
        when: "",
        hidden: false,
        help,
    }
}

/// A slider with a logarithmic travel (min > 0).
#[allow(clippy::too_many_arguments)]
const fn log_slider(
    id: &'static str,
    name: &'static str,
    min: f32,
    max: f32,
    default: f32,
    step: f32,
    unit: &'static str,
    help: &'static str,
) -> Param {
    Param {
        id,
        name,
        min,
        max,
        default,
        step,
        unit,
        labels: &[],
        log: true,
        mask: false,
        when: "",
        hidden: false,
        help,
    }
}

/// Named choices 0 … n − 1.
const fn choice(
    id: &'static str,
    name: &'static str,
    labels: &'static [&'static str],
    default: f32,
    help: &'static str,
) -> Param {
    Param {
        id,
        name,
        min: 0.0,
        max: (labels.len() - 1) as f32,
        default,
        step: 1.0,
        unit: "",
        labels,
        log: false,
        mask: false,
        when: "",
        hidden: false,
        help,
    }
}

impl Param {
    /// The same parameter, shown only `when` (see the field).
    const fn when(self, when: &'static str) -> Param {
        Param { when, ..self }
    }
    /// The same parameter, kept from the controls (set by a tool of the UI).
    const fn hidden(self) -> Param {
        Param {
            hidden: true,
            ..self
        }
    }
}

/// Toggles named by `labels`, the value the sum of 2^i over those on.
const fn toggles(
    id: &'static str,
    name: &'static str,
    labels: &'static [&'static str],
    default: f32,
    help: &'static str,
) -> Param {
    Param {
        id,
        name,
        min: 0.0,
        max: ((1u32 << labels.len()) - 1) as f32,
        default,
        step: 1.0,
        unit: "",
        labels,
        log: false,
        mask: true,
        when: "",
        hidden: false,
        help,
    }
}

/// The denoiser's noise-sample regions (seconds on the sound as this effect receives it; −1: unused), set by the
/// UI's Learn noise tool.
pub const NOISE_REGIONS: usize = 4;
const fn region(id: &'static str, name: &'static str) -> Param {
    slider(
        id,
        name,
        -1.0,
        100000.0,
        -1.0,
        0.001,
        "s",
        "A part of the sound that is noise alone (the denoiser's sample).",
    )
    .hidden()
}

/// The noise-sample regions of a denoise effect's parameters, in frames at `rate`, if its noise is learnt on them
/// (choice 2) and there is at least one.
pub fn noise_regions(index: usize, p: &[f32], rate: u32) -> Option<Vec<(usize, usize)>> {
    if EFFECTS[index].id != "denoise" || p.get(3).copied().unwrap_or(0.0) < 1.5 {
        return None;
    }
    let r: Vec<(usize, usize)> = (0..NOISE_REGIONS)
        .filter_map(|i| {
            let (a, b) = (*p.get(4 + 2 * i)?, *p.get(5 + 2 * i)?);
            (a >= 0.0 && b > a).then_some({
                (
                    (a as f64 * rate as f64) as usize,
                    (b as f64 * rate as f64) as usize,
                )
            })
        })
        .collect();
    (!r.is_empty()).then_some(r)
}

const CURVE: Param = choice(
    "curve",
    "Curve",
    &["Linear", "Log", "S-curve"],
    2.0,
    "Linear: straight gain ramp. Log: straight in dB, sounds even. S-curve: smooth at both ends.",
);
const SLOPE: Param = choice(
    "slope",
    "Slope",
    &["12 dB/oct", "24 dB/oct"],
    0.0,
    "How fast the filter falls past its frequency.",
);

const BAND_SLOPE: Param = choice(
    "slope",
    "Slope",
    &["12 dB/oct", "24 dB/oct"],
    0.0,
    "How fast the filter falls past each edge (an order 4 or 8 band filter).",
);

/// The edges in Hz of a band `width` octaves wide around `centre`, kept between 1 Hz and 0.49 × the rate.
pub fn band_edges(centre: f64, width: f64, rate: f64) -> (f64, f64) {
    let h = 2f64.powf(width.max(0.01) / 2.0);
    let top = 0.49 * rate;
    let hi = (centre * h).min(top);
    let lo = (centre / h).clamp(1.0, hi * 0.999);
    (lo, hi)
}

/// The second-order sections of a Butterworth band-pass or band-stop (`n`: 2 or 4 poles per edge).
pub fn band_sos(stop: bool, centre: f64, width: f64, n: usize, rate: f64) -> Vec<[f64; 6]> {
    let (lo, hi) = band_edges(centre, width, rate);
    let ny = rate / 2.0;
    let band = if stop {
        design::Band::Bandstop
    } else {
        design::Band::Bandpass
    };
    let zpk = design::iir::iirfilter(
        design::Iir::Butterworth,
        n,
        band,
        &[lo / ny, hi / ny],
        0.0,
        0.0,
    );
    design::iir::zpk2sos(&zpk)
}

pub const EFFECTS: &[Effect] = &[
    Effect {
        id: "gain",
        name: "Gain",
        icon: "gain",
        key: "G",
        help: "Makes the selection louder or quieter by a fixed amount.",
        params: &[slider("db", "Gain", -48.0, 24.0, 0.0, 0.1, "dB", "Positive values boost, negative values cut. Clipping is only applied at export.")],
    },
    Effect {
        id: "fade_in",
        name: "Fade in",
        icon: "fadein",
        key: "",
        help: "Rises from silence to full level over the selection.",
        params: &[CURVE],
    },
    Effect {
        id: "fade_out",
        name: "Fade out",
        icon: "fadeout",
        key: "",
        help: "Falls from full level to silence over the selection.",
        params: &[CURVE],
    },
    Effect {
        id: "normalize",
        name: "Normalize",
        icon: "normalize",
        key: "N",
        help: "One gain for every channel, so the loudest sample reaches the target.",
        params: &[slider("target", "Peak", -24.0, 0.0, -1.0, 0.1, "dBFS", "Level of the loudest sample after normalizing. −1 dBFS leaves room for lossy encoding.")],
    },
    Effect {
        id: "loudness",
        name: "Loudness",
        icon: "loudness",
        key: "L",
        help: "Brings the integrated loudness (ITU-R BS.1770, EBU R 128) to a target, limiting the peaks that would pass the ceiling.",
        params: &[
            slider("target", "Target", -36.0, -6.0, -16.0, 0.5, "LUFS", "−16 LUFS: podcasts and streaming. −23 LUFS: broadcast (EBU R 128). −14 LUFS: music streaming."),
            slider("ceiling", "Ceiling", -6.0, 0.0, -1.0, 0.1, "dBFS", "No sample goes past it: a limiter takes the peaks the gain would push over."),
        ],
    },
    Effect {
        id: "highpass",
        name: "Low cut",
        icon: "lowcut",
        key: "",
        help: "A Butterworth high-pass: removes what is below the frequency (rumble, wind, handling noise).",
        params: &[log_slider("freq", "Frequency", 20.0, 2000.0, 80.0, 1.0, "Hz", "−3 dB here. 80 Hz cleans a voice; 30 Hz only removes rumble."), SLOPE],
    },
    Effect {
        id: "lowpass",
        name: "High cut",
        icon: "highcut",
        key: "",
        help: "A Butterworth low-pass: removes what is above the frequency (hiss, harshness).",
        params: &[log_slider("freq", "Frequency", 500.0, 20000.0, 12000.0, 1.0, "Hz", "−3 dB here."), SLOPE],
    },
    Effect {
        id: "bandpass",
        name: "Band pass",
        icon: "bandpass",
        key: "",
        help: "A Butterworth band-pass: keeps a band around the centre, removes what is below and above (a voice's band, one instrument's register, a measurement band).",
        params: &[
            log_slider("freq", "Centre", 20.0, 20000.0, 1000.0, 1.0, "Hz", "The middle of the band, geometric: the edges are as many octaves below as above."),
            log_slider("width", "Width", 0.1, 8.0, 2.0, 0.01, "oct", "From edge to edge, in octaves; −3 dB at each edge. 2 octaves around 1 kHz: 500 Hz to 2 kHz."),
            BAND_SLOPE,
        ],
    },
    Effect {
        id: "bandstop",
        name: "Band stop",
        icon: "bandstop",
        key: "",
        help: "A Butterworth band-stop: removes a band around the centre, keeps the rest (a whistle, a resonance, a tone). For mains hum and its harmonics, De-hum.",
        params: &[
            log_slider("freq", "Centre", 20.0, 20000.0, 1000.0, 1.0, "Hz", "The middle of the band removed, geometric."),
            log_slider("width", "Width", 0.05, 8.0, 0.5, 0.01, "oct", "From edge to edge, in octaves; −3 dB at each edge, the most removed at the centre."),
            BAND_SLOPE,
        ],
    },
    Effect {
        id: "eq",
        name: "Equalizer",
        icon: "eq",
        key: "E",
        help: "Three bands: a low shelf, a peak in the middle and a high shelf.",
        params: &[
            log_slider("low_freq", "Low freq", 30.0, 1000.0, 120.0, 1.0, "Hz", "Corner of the low shelf (half its gain here)."),
            slider("low_gain", "Low gain", -18.0, 18.0, 0.0, 0.1, "dB", "Boost or cut below the low frequency."),
            log_slider("mid_freq", "Mid freq", 100.0, 10000.0, 1000.0, 1.0, "Hz", "Centre of the peak."),
            slider("mid_gain", "Mid gain", -18.0, 18.0, 0.0, 0.1, "dB", "Boost or cut around the mid frequency."),
            log_slider("mid_q", "Mid Q", 0.3, 10.0, 1.0, 0.01, "", "Narrowness of the peak: 0.7 broad, 4 narrow (a resonance), 10 a notch-like cut."),
            log_slider("high_freq", "High freq", 1000.0, 16000.0, 8000.0, 1.0, "Hz", "Corner of the high shelf (half its gain here)."),
            slider("high_gain", "High gain", -18.0, 18.0, 0.0, 0.1, "dB", "Boost or cut above the high frequency (air, presence)."),
        ],
    },
    Effect {
        id: "compressor",
        name: "Compressor",
        icon: "compressor",
        key: "",
        help: "Evens out the level: what passes the threshold is turned down by the ratio. Its level is the peak of the loudest channel.",
        params: &[
            slider("threshold", "Threshold", -60.0, 0.0, -18.0, 0.1, "dBFS", "Level where compression starts."),
            log_slider("ratio", "Ratio", 1.0, 20.0, 3.0, 0.1, ":1", "3:1 — 3 dB in over the threshold give 1 dB out. 20:1 is close to a limiter."),
            slider("knee", "Knee", 0.0, 24.0, 6.0, 0.5, "dB", "Width of the soft transition around the threshold (0: hard)."),
            log_slider("attack", "Attack", 0.1, 200.0, 10.0, 0.1, "ms", "How fast it turns down when the level rises. Short: tames transients; long: lets them through."),
            log_slider("release", "Release", 5.0, 2000.0, 150.0, 1.0, "ms", "How fast it comes back when the level falls."),
            slider("makeup", "Makeup", 0.0, 24.0, 0.0, 0.1, "dB", "Gain added after compression, to win back the level."),
        ],
    },
    Effect {
        id: "limiter",
        name: "Limiter",
        icon: "limiter",
        key: "",
        help: "A look-ahead peak limiter: no sample goes past the ceiling, the rest is untouched.",
        params: &[
            slider("ceiling", "Ceiling", -12.0, 0.0, -1.0, 0.1, "dBFS", "The highest a sample may reach."),
            log_slider("release", "Release", 1.0, 1000.0, 50.0, 1.0, "ms", "How fast the gain comes back after a peak."),
        ],
    },
    Effect {
        id: "denoise",
        name: "Denoise",
        icon: "denoise",
        key: "D",
        help: "Turns down a steady background noise (hiss, fan, room) without a noise sample to point at: the noise is learnt from the signal itself, then filtered out frequency by frequency.",
        params: &[
            slider("reduction", "Reduction", 0.0, 40.0, 12.0, 0.5, "dB", "How much the noise is turned down. 10–15 dB sounds natural; more can make the voice thin."),
            slider("sensitivity", "Sensitivity", -6.0, 12.0, 0.0, 0.5, "dB", "Above 0, more is taken for noise (cleaner, risk of eating the signal); below, less."),
            slider("smoothing", "Smoothing", 0.0, 1.0, 0.6, 0.01, "", "How smoothly the gain follows: higher leaves less warbling residue, lower keeps quick sounds crisper."),
            choice("noise", "Noise", &["Steady", "Changing", "Sample"], 0.0, "Steady: learnt on the quietest tenth of the range (a note held over the whole range would be taken for noise). Changing: learnt on the quietest moments of the 1.5 s around each instant (a note held that long would be). Sample: learnt on the parts you mark as noise alone (select one, then Learn noise), the classic way."),
            region("s1", "Sample 1 from"), region("e1", "Sample 1 to"), region("s2", "Sample 2 from"), region("e2", "Sample 2 to"),
            region("s3", "Sample 3 from"), region("e3", "Sample 3 to"), region("s4", "Sample 4 from"), region("e4", "Sample 4 to"),
        ],
    },
    Effect {
        id: "dehum",
        name: "De-hum",
        icon: "dehum",
        key: "",
        help: "Removes mains hum: narrow notches at its frequency and its harmonics.",
        params: &[
            slider("freq", "Frequency", 45.0, 65.0, 50.0, 0.1, "Hz", "50 Hz in Europe, Africa, most of Asia; 60 Hz in the Americas. Fine-tune it to the hum's exact pitch."),
            slider("harmonics", "Harmonics", 1.0, 20.0, 8.0, 1.0, "", "How many multiples of the frequency are notched out (a buzz has many)."),
            log_slider("width", "Width", 0.5, 10.0, 2.0, 0.1, "Hz", "Bandwidth of each notch: narrow keeps more of the music, wide catches a drifting hum."),
        ],
    },
    Effect {
        id: "filter",
        name: "Filter",
        icon: "filter",
        key: "",
        help: "A filter designed from a template, as in a filter-design tool: the response, its edges, the transition to the stopband, the ripple allowed in the passband and the attenuation wanted beyond; then the method and its minimum order (or the order you set). IIR filters (Butterworth, Chebyshev, elliptic, Bessel) are short and steep; FIR filters have a linear phase and need many taps for a narrow transition. Zero-phase runs it forward and backward: no phase shift (an IIR's attenuation and ripple then count twice). Its responses, poles and zeros are drawn below, and its coefficients export as a C header, JSON or CSV.",
        params: &[
            choice("response", "Response", &["Low", "High", "Band", "Stop"], 0.0, "Low-pass: below the edge. High-pass: above it. Band-pass: between the edges. Band-stop: everything but between them."),
            choice("method", "Method", &["Butterworth", "Chebyshev I", "Chebyshev II", "Elliptic", "Bessel", "FIR, Kaiser window", "FIR, least squares", "FIR, equiripple"], 0.0, "Butterworth: flat passband. Chebyshev I: steeper, ripple in the passband. Chebyshev II: ripple in the stopband. Elliptic: the steepest for an order, ripple in both. Bessel: the most constant delay, a gentle slope. The FIR methods: linear phase; window (Kaiser), least squares, or equiripple (Parks-McClellan, the shortest for a template)."),
            choice("fit", "Order", &["Minimum", "Set"], 0.0, "Minimum: the lowest order that meets the template. Set: the order you give (FIR: taps − 1)."),
            slider("order", "N", 1.0, 400.0, 4.0, 1.0, "", "The filter's order (IIR: up to 40, Bessel 20; FIR: taps − 1, made even).").when("fit=1"),
            log_slider("f1", "Edge", 20.0, 22000.0, 1000.0, 1.0, "Hz", "Where the passband ends (low-pass, band-stop) or starts (high-pass, band-pass). Bessel: its −3 dB point."),
            log_slider("f2", "Upper edge", 20.0, 22000.0, 4000.0, 1.0, "Hz", "The other edge of the band: where the band-pass passband ends, where the band-stop passband starts again.").when("response=2,3"),
            log_slider("width", "Transition", 5.0, 5000.0, 500.0, 1.0, "Hz", "From each passband edge to its stopband edge: narrower is steeper, and needs a higher order.").when("fit=0|method=5,6,7"),
            slider("ripple", "Ripple", 0.01, 3.0, 1.0, 0.01, "dB", "At most this loss across the passband.").when("method!=4"),
            slider("atten", "Attenuation", 10.0, 120.0, 40.0, 1.0, "dB", "At least this attenuation across the stopband.").when("fit=0|method=2,3,5,6,7"),
            choice("phase", "Phase", &["Causal", "Zero-phase"], 1.0, "Causal: as a filter in a circuit, with its delay and phase shift. Zero-phase: forward then backward, nothing shifted in time (an IIR's response then counts twice; an FIR's delay is taken out)."),
        ],
    },
    Effect {
        id: "modes",
        name: "Empirical modes",
        icon: "modes",
        key: "",
        help: "Splits the sound into its intrinsic modes (empirical mode decomposition, Huang et al. 1998): oscillations that adapt to the signal, fastest first; then keeps those switched on. Dropping mode 1 takes off hiss and clicks, dropping the trend a drift or an offset, without any fixed cutoff. View's Empirical modes shows what each one holds. Slow on long ranges, about a second per ten seconds of sound with EMD.",
        params: &[
            toggles("keep", "Keep", &["1", "2", "3", "4", "5", "6", "7", "8", "9", "10+", "Trend"], 2046.0, "The modes kept, fastest first (at 48 kHz mode 1 is around 10 kHz, and each next one about an octave lower); 10+ holds the tenth and the slower ones, Trend what is left (fewer than three extrema)."),
            choice("method", "Method", &["EMD", "EEMD", "CEEMDAN"], 0.0, "EMD: the plain sifting (10 siftings a mode, Wang et al.'s advice). EEMD (Wu & Huang 2009): the mean over noisy copies, fewer modes mixing, a little noise left. CEEMDAN (Colominas et al. 2014): the cleanest modes, no noise left; about 40 times slower than EMD at 20 trials."),
            slider("trials", "Trials", 4.0, 100.0, 20.0, 1.0, "", "EEMD and CEEMDAN: noisy copies averaged; more is cleaner and slower.").when("method=1,2"),
            slider("noise", "Noise", 0.05, 1.0, 0.2, 0.01, "σ", "EEMD and CEEMDAN: the added noise, relative to the sound's standard deviation (0.2 is the usual choice).").when("method=1,2"),
        ],
    },
    Effect {
        id: "dc",
        name: "Remove DC",
        icon: "dc",
        key: "",
        help: "Removes a constant offset (the mean of each channel over the selection).",
        params: &[],
    },
    Effect {
        id: "stereo",
        name: "Stereo",
        icon: "stereo",
        key: "",
        help: "The left and right channels swapped or not, the stereo width and the balance. A mono sound is left as it is.",
        params: &[
            choice("source", "Channels", &["As they are", "Swapped"], 0.0, "Left and right as they are, or exchanged."),
            slider("width", "Width", 0.0, 200.0, 100.0, 1.0, "%", "The side scaled: 0 % is mono, 100 % as it is, 200 % twice as wide."),
            slider("balance", "Balance", -100.0, 100.0, 0.0, 1.0, "%", "Towards the left (−) or the right (+): the other side is attenuated, down to silence at ±100 %."),
        ],
    },
    Effect {
        id: "tomono",
        name: "Stereo to mono",
        icon: "tomono",
        key: "",
        help: "Makes the left and right channels one signal: their mix, one of them, or their difference, which takes out what is mixed in the centre (often the voice). A mono sound is left as it is.",
        params: &[
            choice(
                "mode",
                "Keep",
                &["Mix", "Left", "Right", "Difference"],
                0.0,
                "Mix: (L + R) / 2. Left / Right: that channel. Difference: (L − R) / 2, what is identical on both (in the centre) cancels out.",
            ),
            slider("bass", "Bass", 0.0, 400.0, 0.0, 10.0, "Hz", "The mix below this frequency kept (0: off): a mix's bass and kick are in the centre too, and would go with the voice.").when("mode=3"),
        ],
    },
    Effect {
        id: "decimate",
        name: "Decimate",
        icon: "decimate",
        key: "",
        help: "Keeps one sample in several, with no filter before it: undersampling, by hand. What lies over half the new rate folds back under it (aliasing); a High cut or a Filter added before it, under that half, is the anti-aliasing filter. The sound keeps its rate and its length. To change its rate for good: Source, Resample.",
        params: &[
            slider("factor", "Factor", 2.0, 32.0, 4.0, 1.0, "", "One sample in this many is kept: the rate becomes the sound's divided by it, and what is over half of that folds back."),
            choice(
                "rebuild",
                "Between",
                &["Sinc", "Hold", "Zeros"],
                0.0,
                "What stands for the samples left out. Sinc: the ideal interpolation, what the sound is at the lower rate. Hold: each sample kept until the next, a staircase. Zeros: the samples alone, whose spectrum repeats every new rate, each line lower by the factor.",
            ),
        ],
    },
    Effect {
        id: "invert",
        name: "Invert",
        icon: "invert",
        key: "",
        help: "Flips the polarity (every sample times −1).",
        params: &[],
    },
    Effect {
        id: "reverse",
        name: "Reverse",
        icon: "reverse",
        key: "",
        help: "Plays the selection backwards.",
        params: &[],
    },
    Effect {
        id: "silence",
        name: "Silence",
        icon: "silence",
        key: "",
        help: "Replaces the selection with silence, keeping its length.",
        params: &[],
    },
    Effect {
        id: "silences",
        name: "Remove silences",
        icon: "silences",
        key: "",
        help: "Shortens every pause: where the sound stays under the threshold for long enough, only the pause asked for is left. The sound gets shorter; around the pauses it is given back as it was.",
        params: &[
            slider("threshold", "Threshold", -80.0, -10.0, -40.0, 0.5, "dBFS", "Under this level on every channel, it is a silence. Set it just over the room's noise."),
            log_slider("min", "Longer than", 0.05, 10.0, 0.5, 0.01, "s", "Only the silences at least this long are shortened: 0.5 s leaves the breaths between words."),
            slider("leave", "Shorten to", 0.0, 2.0, 0.2, 0.01, "s", "The pause left in place of each silence, 10 ms at least: its two sides are joined by a 5 ms crossfade."),
        ],
    },
    Effect {
        id: "spectral",
        name: "Spectral edit",
        icon: "lasso",
        key: "",
        help: "A shape drawn on a spectrogram (the lasso of the views): what is inside it turned down, or everything around it (isolating it), through a short-time Fourier transform and back. Outside the shape the sound is given back exactly.",
        params: &[
            choice("mode", "Mode", &["Attenuate", "Isolate"], 0.0, "Attenuate: the shape turned down. Isolate: everything but the shape turned down, during the shape's time span."),
            slider("gain", "Gain", -80.0, 0.0, -30.0, 0.5, "dB", "How much is turned down: −20 dB tames it, −60 dB removes it."),
            choice("res", "Frames", &["1024", "2048", "4096"], 1.0, "The STFT's frame: longer follows the shape more finely in frequency, less in time."),
            choice("edge", "Edges", &["Sharp", "Soft"], 1.0, "Soft: the mask's edges blurred over two frames and two bins, so that they do not ring."),
            slider("n", "Vertices", 0.0, SHAPE_VERTICES as f32, 0.0, 1.0, "", "How many vertices the shape has.").hidden(),
            vertex_t("t1"), vertex_f("f1"),
            vertex_t("t2"), vertex_f("f2"),
            vertex_t("t3"), vertex_f("f3"),
            vertex_t("t4"), vertex_f("f4"),
            vertex_t("t5"), vertex_f("f5"),
            vertex_t("t6"), vertex_f("f6"),
            vertex_t("t7"), vertex_f("f7"),
            vertex_t("t8"), vertex_f("f8"),
            vertex_t("t9"), vertex_f("f9"),
            vertex_t("t10"), vertex_f("f10"),
            vertex_t("t11"), vertex_f("f11"),
            vertex_t("t12"), vertex_f("f12"),
            vertex_t("t13"), vertex_f("f13"),
            vertex_t("t14"), vertex_f("f14"),
            vertex_t("t15"), vertex_f("f15"),
            vertex_t("t16"), vertex_f("f16"),
            vertex_t("t17"), vertex_f("f17"),
            vertex_t("t18"), vertex_f("f18"),
            vertex_t("t19"), vertex_f("f19"),
            vertex_t("t20"), vertex_f("f20"),
            vertex_t("t21"), vertex_f("f21"),
            vertex_t("t22"), vertex_f("f22"),
            vertex_t("t23"), vertex_f("f23"),
            vertex_t("t24"), vertex_f("f24"),
        ],
    },
];

/// Vertices a spectral edit's shape keeps (the lasso is simplified to them).
pub const SHAPE_VERTICES: usize = 24;
const fn vertex_t(id: &'static str) -> Param {
    slider(
        id,
        "Vertex time",
        0.0,
        100000.0,
        0.0,
        0.0001,
        "s",
        "A vertex of the shape: its time.",
    )
    .hidden()
}
const fn vertex_f(id: &'static str) -> Param {
    slider(
        id,
        "Vertex frequency",
        0.0,
        200000.0,
        0.0,
        0.01,
        "Hz",
        "A vertex of the shape: its frequency.",
    )
    .hidden()
}

/// What an effect reads besides its own range.
#[derive(Clone, Copy, Default)]
pub struct Context<'a> {
    /// The denoiser's noise sample: its regions' audio (\[region\]\[channel\]), from the sound before the effect.
    pub sample: Option<&'a [Vec<Vec<f32>>]>,
    /// Where the range starts in the sound, samples (the spectral edit's shape is on the whole sound).
    pub offset: usize,
}

pub fn find(id: &str) -> Option<(usize, &'static Effect)> {
    EFFECTS.iter().enumerate().find(|(_, e)| e.id == id)
}

/// Parameters in table order, missing ones at their default, every one clamped to its range.
pub fn resolve(e: &Effect, given: &[f32]) -> Vec<f32> {
    e.params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            given
                .get(i)
                .copied()
                .filter(|v| v.is_finite())
                .unwrap_or(p.default)
                .clamp(p.min, p.max)
        })
        .collect()
}

/// Runs effect `index` on planar `chans` at `rate` Hz with resolved parameters `p`.
pub fn apply(index: usize, chans: &mut [Vec<f32>], p: &[f32], rate: u32) {
    apply_with(index, chans, p, rate, Context::default())
}

/// As [`apply`], with what the effect reads besides its range ([`Context`]).
pub fn apply_with(index: usize, chans: &mut [Vec<f32>], p: &[f32], rate: u32, ctx: Context) {
    let sample = ctx.sample;
    let fs = rate as f64;
    let order = |slope: f32| if slope >= 0.5 { 4 } else { 2 };
    match EFFECTS[index].id {
        "gain" => gain::apply(chans, p[0]),
        "fade_in" => fade::apply(chans, true, fade::Curve::from_u32(p[0] as u32)),
        "fade_out" => fade::apply(chans, false, fade::Curve::from_u32(p[0] as u32)),
        "normalize" => {
            normalize::apply(chans, p[0]);
        }
        "loudness" => {
            loudness::normalize(chans, rate as f32, p[0] as f64, p[1]);
        }
        "highpass" => run_all(
            chans,
            &Biquad::butterworth(true, order(p[1]), p[0] as f64, fs),
        ),
        "lowpass" => run_all(
            chans,
            &Biquad::butterworth(false, order(p[1]), p[0] as f64, fs),
        ),
        "bandpass" | "bandstop" => {
            let sos = band_sos(
                EFFECTS[index].id == "bandstop",
                p[0] as f64,
                p[1] as f64,
                order(p[2]),
                fs,
            );
            for c in chans.iter_mut() {
                let mut x: Vec<f64> = c.iter().map(|&v| v as f64).collect();
                design::filter::sosfilt(&sos, &mut x);
                c.iter_mut().zip(x).for_each(|(v, y)| *v = y as f32);
            }
        }
        "eq" => {
            let bands = [
                (Kind::LowShelf(p[1] as f64), p[0], 1.0),
                (Kind::Peak(p[3] as f64), p[2], p[4]),
                (Kind::HighShelf(p[6] as f64), p[5], 1.0),
            ];
            // a band at 0 dB does nothing: left out
            let sections: Vec<Biquad> = bands
                .iter()
                .filter(|(k, ..)| !matches!(k, Kind::LowShelf(g) | Kind::Peak(g) | Kind::HighShelf(g) if *g == 0.0))
                .map(|&(k, f, q)| Biquad::design(k, f as f64, q as f64, fs))
                .collect();
            run_all(chans, &sections);
        }
        "compressor" => Compressor {
            threshold: p[0],
            ratio: p[1],
            knee: p[2],
            attack_ms: p[3],
            release_ms: p[4],
            makeup: p[5],
        }
        .run(chans, rate as f32),
        "limiter" => dynamics::limit(chans, rate as f32, p[0], p[1], 5.0),
        "denoise" => Denoise {
            reduction_db: p[0],
            sensitivity_db: p[1],
            smoothing: p[2],
            follow: (0.5..1.5).contains(&p[3]),
        }
        .run_with(chans, rate as f32, if p[3] >= 1.5 { sample } else { None }),
        "dehum" => {
            let notches: Vec<Biquad> = (1..=p[1] as usize)
                .map(|h| h as f64 * p[0] as f64)
                .take_while(|&f| f < 0.45 * fs)
                .map(|f| Biquad::design(Kind::Notch, f, f / p[2] as f64, fs))
                .collect();
            run_all(chans, &notches);
        }
        "spectral" => {
            let n = (p[4] as usize).min(SHAPE_VERTICES);
            let shape: Vec<(f64, f64)> = (0..n)
                .map(|i| (p[5 + 2 * i] as f64, p[6 + 2 * i] as f64))
                .collect();
            crate::dsp::spectral::Edit {
                shape,
                mode: if p[0] >= 0.5 {
                    crate::dsp::spectral::Mode::Isolate
                } else {
                    crate::dsp::spectral::Mode::Attenuate
                },
                gain_db: p[1],
                len: 1024 << (p[2].clamp(0.0, 2.0) as usize),
                soft: p[3] >= 0.5,
            }
            .run(chans, fs, ctx.offset);
        }
        "dc" => {
            for c in chans.iter_mut() {
                if c.is_empty() {
                    continue;
                }
                let mean = (c.iter().map(|&v| v as f64).sum::<f64>() / c.len() as f64) as f32;
                c.iter_mut().for_each(|v| *v -= mean);
            }
        }
        "stereo" => stereo::apply(
            chans,
            if p[0] as u32 == 1 {
                stereo::Source::Swap
            } else {
                stereo::Source::Both
            },
            p[1] / 100.0,
            p[2] / 100.0,
        ),
        "tomono" => stereo::to_mono(chans, stereo::Mono::from_u32(p[0] as u32), p[1] as f64, fs),
        "filter" => {
            let (spec, zero_phase) = design::Spec::from_params(p, fs);
            // a template that cannot be met leaves the sound as it is; the panel says why (w_filter_design)
            if let Ok(d) = design::design(&spec) {
                for c in chans.iter_mut() {
                    let mut x: Vec<f64> = c.iter().map(|&v| v as f64).collect();
                    d.run(&mut x, zero_phase);
                    c.iter_mut().zip(x).for_each(|(v, y)| *v = y as f32);
                }
            }
        }
        "modes" => {
            let e = Emd {
                stop: Stop::Fixed(10),
                ..Emd::default()
            };
            let (keep, trials) = (p[0] as u32, p[2] as usize);
            for c in chans.iter_mut() {
                let x: Vec<f64> = c.iter().map(|&v| v as f64).collect();
                let m = match p[1] as u32 {
                    1 => e.eemd(&x, trials, p[3] as f64, 1),
                    2 => e.ceemdan(&x, trials, p[3] as f64, 1),
                    _ => e.decompose(&x),
                };
                let mut y = vec![0.0; x.len()];
                let rows = m.imfs.iter().enumerate().map(|(i, imf)| (i.min(9), imf));
                for (bit, mode) in rows.chain(std::iter::once((10, &m.residue))) {
                    if keep >> bit & 1 == 1 {
                        y.iter_mut().zip(mode).for_each(|(a, b)| *a += b);
                    }
                }
                c.iter_mut().zip(y).for_each(|(v, y)| *v = y as f32);
            }
        }
        "invert" => chans.iter_mut().flatten().for_each(|v| *v = -*v),
        "decimate" => decimate::apply(
            chans,
            p[0].round().max(1.0) as usize,
            decimate::Rebuild::from_u32(p[1] as u32),
        ),
        "reverse" => chans.iter_mut().for_each(|c| c.reverse()),
        "silence" => chans.iter_mut().flatten().for_each(|v| *v = 0.0),
        "silences" => {
            silence::remove(chans, rate, p[0], p[1], p[2]);
        }
        _ => {}
    }
}

/// The catalog as JSON, read once by the UI.
pub fn catalog() -> String {
    let mut j = Json::new();
    j.obj_open();
    j.key("version").num(1.0);
    j.key("effects").arr_open();
    for e in EFFECTS {
        j.obj_open();
        j.key("id").str(e.id);
        j.key("name").str(e.name);
        j.key("icon").str(e.icon);
        j.key("key").str(e.key);
        j.key("help").str(e.help);
        j.key("params").arr_open();
        for p in e.params {
            j.obj_open();
            j.key("id").str(p.id);
            j.key("name").str(p.name);
            j.key("min").numf(p.min);
            j.key("max").numf(p.max);
            j.key("default").numf(p.default);
            j.key("step").numf(p.step);
            j.key("unit").str(p.unit);
            j.key("labels").arr_open();
            for l in p.labels {
                j.str(l);
            }
            j.arr_close();
            j.key("log").bool(p.log);
            j.key("mask").bool(p.mask);
            j.key("when").str(p.when);
            j.key("hidden").bool(p.hidden);
            j.key("help").str(p.help);
            j.obj_close();
        }
        j.arr_close();
        j.obj_close();
    }
    j.arr_close();
    j.obj_close();
    j.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        let mut ids = std::collections::HashSet::new();
        for e in EFFECTS {
            assert!(ids.insert(e.id), "duplicate effect id {}", e.id);
            for p in e.params {
                assert!(
                    p.min <= p.default && p.default <= p.max,
                    "{}.{} default out of range",
                    e.id,
                    p.id
                );
                assert!(
                    !p.log || p.min > 0.0,
                    "{}.{}: a log slider starts above 0",
                    e.id,
                    p.id
                );
                // `when`: alternatives of conditions on the effect's other parameters, values in their range
                for term in p.when.split(['|', '&']).filter(|t| !t.is_empty()) {
                    let (id, values) = term
                        .split_once("!=")
                        .or_else(|| term.split_once('='))
                        .expect("id=values");
                    let other = e
                        .params
                        .iter()
                        .find(|q| q.id == id)
                        .unwrap_or_else(|| panic!("{}.{}: no {id}", e.id, p.id));
                    for v in values.split(',') {
                        let v: f32 = v.parse().expect("a number");
                        assert!(
                            v >= other.min && v <= other.max,
                            "{}.{} when {term}",
                            e.id,
                            p.id
                        );
                    }
                }
                let options = if p.mask {
                    1usize << p.labels.len()
                } else {
                    p.labels.len()
                };
                assert!(
                    p.labels.is_empty() || options == (p.max - p.min) as usize + 1,
                    "{}.{} labels",
                    e.id,
                    p.id
                );
            }
        }
        let c = catalog();
        assert!(c.starts_with("{\"version\":1,\"effects\":[{\"id\":\"gain\""));
        assert!(c.contains("\"labels\":[\"Linear\",\"Log\",\"S-curve\"]"));
    }

    #[test]
    fn every_effect_runs_and_stays_finite() {
        for (i, e) in EFFECTS.iter().enumerate() {
            let mut x = vec![
                (0..64)
                    .map(|k| (k as f32 * 0.3).sin() * 0.5 + 0.1)
                    .collect::<Vec<f32>>();
                2
            ];
            apply(i, &mut x, &resolve(e, &[]), 48000);
            assert!(x.iter().flatten().all(|v| v.is_finite()), "{}", e.id);
            assert_eq!(x[0].len(), 64);
        }
    }

    #[test]
    fn dc_reverse_invert() {
        let (dc, _) = find("dc").unwrap();
        let mut x = vec![vec![1.0, 2.0, 3.0]];
        apply(dc, &mut x, &[], 48000);
        assert_eq!(x[0], vec![-1.0, 0.0, 1.0]);
        let (rev, _) = find("reverse").unwrap();
        apply(rev, &mut x, &[], 48000);
        assert_eq!(x[0], vec![1.0, 0.0, -1.0]);
        let (inv, _) = find("invert").unwrap();
        apply(inv, &mut x, &[], 48000);
        assert_eq!(x[0], vec![-1.0, 0.0, 1.0]);
    }

    fn tone(f: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * core::f32::consts::PI * f * i as f32 / 48000.0).sin())
            .collect()
    }
    fn rms_db(x: &[f32]) -> f32 {
        let h = &x[x.len() / 2..];
        10.0 * (2.0 * h.iter().map(|v| v * v).sum::<f32>() / h.len() as f32).log10()
    }
    fn run(id: &str, x: &mut [Vec<f32>], p: &[f32]) {
        let (i, e) = find(id).unwrap();
        apply(i, x, &resolve(e, p), 48000);
    }

    #[test]
    fn filters_and_eq() {
        // low cut at 100 Hz: 30 Hz down by more than 20 dB, 1 kHz untouched
        let mut x = vec![tone(30.0, 0.5, 48000), tone(1000.0, 0.5, 48000)];
        run("highpass", &mut x, &[100.0, 0.0]);
        assert!(rms_db(&x[0]) < -6.0 - 20.0 && (rms_db(&x[1]) + 6.02).abs() < 0.05);
        // high cut at 2 kHz, 24 dB/oct: 8 kHz down by more than 40 dB
        let mut y = vec![tone(8000.0, 0.5, 48000)];
        run("lowpass", &mut y, &[2000.0, 1.0]);
        assert!(rms_db(&y[0]) < -6.0 - 40.0);
        // the EQ's mid band: +6 dB at its frequency; flat: nothing changes
        let mut z = vec![tone(1000.0, 0.25, 48000)];
        run("eq", &mut z, &[120.0, 0.0, 1000.0, 6.0, 1.0, 8000.0, 0.0]);
        assert!(
            (rms_db(&z[0]) - (-12.04 + 6.0)).abs() < 0.05,
            "{}",
            rms_db(&z[0])
        );
        let mut flat = vec![tone(440.0, 0.3, 4800)];
        let before = flat.clone();
        run("eq", &mut flat, &[]);
        assert_eq!(flat, before);
    }

    #[test]
    fn band_pass_and_stop() {
        // band-pass 1 kHz, 2 octaves (500 Hz – 2 kHz): the centre kept, −3 dB at the edges, 100 Hz and 10 kHz down
        let lvl = |id: &str, f: f32, p: &[f32]| {
            let mut x = vec![tone(f, 0.5, 48000)];
            run(id, &mut x, p);
            rms_db(&x[0]) + 6.02
        };
        assert!(lvl("bandpass", 1000.0, &[1000.0, 2.0, 0.0]).abs() < 0.05);
        for f in [500.0, 2000.0] {
            assert!(
                (lvl("bandpass", f, &[1000.0, 2.0, 0.0]) + 3.01).abs() < 0.1,
                "{f}"
            );
        }
        assert!(lvl("bandpass", 100.0, &[1000.0, 2.0, 0.0]) < -20.0);
        assert!(lvl("bandpass", 10000.0, &[1000.0, 2.0, 1.0]) < -40.0);
        // band-stop 3 kHz, half an octave: the centre gone, an octave away kept
        assert!(lvl("bandstop", 3000.0, &[3000.0, 0.5, 0.0]) < -40.0);
        for f in [750.0, 12000.0] {
            assert!(lvl("bandstop", f, &[3000.0, 0.5, 0.0]).abs() < 0.2, "{f}");
        }
    }

    #[test]
    fn filter_keeps_the_low_tone() {
        // an elliptic low-pass at 2 kHz, zero-phase: the 500 Hz tone stays in place, the 8 kHz one goes
        let (filter, _) = find("filter").unwrap();
        let (lo, hi) = (tone(500.0, 0.5, 48000), tone(8000.0, 0.5, 48000));
        let mut y = vec![lo.iter().zip(&hi).map(|(a, b)| a + b).collect::<Vec<f32>>()];
        apply(
            filter,
            &mut y,
            &[0.0, 3.0, 0.0, 4.0, 2000.0, 4000.0, 500.0, 0.1, 80.0, 1.0],
            48000,
        );
        let err = (2000..46000)
            .map(|i| (y[0][i] - lo[i]).abs())
            .fold(0.0, f32::max);
        assert!(err < 0.01, "{err}");
    }

    #[test]
    fn modes_keep_the_slow_tone() {
        // a 5 kHz tone over a 200 Hz one and an offset: mode 1 is the 5 kHz tone, mode 2 the 200 Hz one (the offset
        // goes to the slower modes and the trend)
        let (modes, _) = find("modes").unwrap();
        let (hi, lo) = (tone(5000.0, 0.2, 9600), tone(200.0, 0.5, 9600));
        let x: Vec<f32> = hi.iter().zip(&lo).map(|(a, b)| a + b + 0.3).collect();
        let mut y = vec![x.clone()];
        apply(modes, &mut y, &[2.0, 0.0, 20.0, 0.2], 48000); // mode 2 alone
        let err = (2000..7600)
            .map(|i| (y[0][i] - lo[i]).abs())
            .fold(0.0, f32::max);
        assert!(err < 0.01, "{err}");
        let mut all = vec![x.clone()];
        apply(modes, &mut all, &[2047.0, 2.0, 4.0, 0.2], 48000); // everything, CEEMDAN: the sound back
        assert!(x.iter().zip(&all[0]).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn dehum_removes_the_hum_and_its_harmonics() {
        let hum: Vec<f32> = (0..48000)
            .map(|i| {
                (1..=5)
                    .map(|h| {
                        0.1 * (2.0 * core::f32::consts::PI * 50.0 * h as f32 * i as f32 / 48000.0)
                            .sin()
                    })
                    .sum()
            })
            .collect();
        let mut x = vec![hum, tone(1234.0, 0.3, 48000)];
        run("dehum", &mut x, &[50.0, 8.0, 2.0]);
        assert!(rms_db(&x[0]) < -40.0, "{}", rms_db(&x[0]));
        assert!(
            (rms_db(&x[1]) + 10.46).abs() < 0.05,
            "a tone between the notches is kept: {}",
            rms_db(&x[1])
        );
    }

    #[test]
    fn dynamics_and_loudness() {
        // compressor 4:1 at −18 dBFS on a −6 dBFS tone: about −15 dBFS (peak)
        let mut x = vec![tone(997.0, 0.5012, 48000)];
        run("compressor", &mut x, &[-18.0, 4.0, 0.0, 5.0, 100.0, 0.0]);
        let peak = x[0][24000..].iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(
            (20.0 * peak.log10() + 15.0).abs() < 0.2,
            "{}",
            20.0 * peak.log10()
        );
        // limiter: nothing past the ceiling
        let mut y = vec![tone(997.0, 0.99, 9600)];
        run("limiter", &mut y, &[-6.0, 50.0]);
        assert!(y[0].iter().all(|v| v.abs() <= 0.5012 * 1.0001));
        // loudness: the target reached
        let mut z = vec![tone(997.0, 0.05, 96000), tone(500.0, 0.05, 96000)];
        run("loudness", &mut z, &[-20.0, -1.0]);
        assert!((loudness::integrated(&z, 48000.0) + 20.0).abs() < 0.05);
    }

    #[test]
    fn resolve_clamps_and_defaults() {
        let (_, g) = find("gain").unwrap();
        assert_eq!(resolve(g, &[100.0]), vec![24.0]);
        assert_eq!(resolve(g, &[]), vec![0.0]);
        assert_eq!(resolve(g, &[f32::NAN]), vec![0.0]);
    }
}
