// design/ — filter design from a template, as a filter-design tool does it: a response (low-pass, high-pass,
// band-pass, band-stop), passband edges, a transition width, the ripple allowed in the passband and the
// attenuation wanted in the stopband; then a method (IIR: Butterworth, Chebyshev I and II, elliptic, Bessel; FIR:
// Kaiser window, least squares, equiripple) and its minimum order, or a given order. The result keeps everything a
// view or an export needs: second-order sections or taps, zeros, poles and gain, the template. The algorithms follow
// scipy.signal (see THIRD_PARTY_NOTICES.md) and are checked against it by `engine/validation/filters.py`.

pub mod filter;
pub mod fir;
pub mod iir;
pub mod special;

pub use iir::Iir;
use tfr::complex::C64;

/// The response.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Band {
    /// Passes below the edge.
    Lowpass,
    /// Passes above the edge.
    Highpass,
    /// Passes between the edges.
    Bandpass,
    /// Stops between the edges.
    Bandstop,
}

/// Zeros, poles and gain.
#[derive(Clone, Debug, Default)]
pub struct Zpk {
    /// Zeros.
    pub z: Vec<C64>,
    /// Poles.
    pub p: Vec<C64>,
    /// Gain.
    pub k: f64,
}

/// The design method.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    /// A recursive filter of this family (second-order sections).
    Iir(Iir),
    /// A linear-phase FIR by the window method, Kaiser window.
    Kaiser,
    /// A linear-phase FIR by least squares.
    LeastSquares,
    /// A linear-phase FIR by Parks-McClellan (equiripple).
    Equiripple,
}

impl Method {
    /// From the effect's code: 0–4 the IIR families, 5 Kaiser, 6 least squares, 7 equiripple.
    pub fn from_code(c: u32) -> Method {
        match c {
            1 => Method::Iir(Iir::Chebyshev1),
            2 => Method::Iir(Iir::Chebyshev2),
            3 => Method::Iir(Iir::Elliptic),
            4 => Method::Iir(Iir::Bessel),
            5 => Method::Kaiser,
            6 => Method::LeastSquares,
            7 => Method::Equiripple,
            _ => Method::Iir(Iir::Butterworth),
        }
    }
}

/// What the filter must do. Frequencies in Hz.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// The response.
    pub band: Band,
    /// The method.
    pub method: Method,
    /// None: the minimum order meeting the template; else this order (FIR: taps − 1, made even).
    pub order: Option<usize>,
    /// The passband edge (low-pass, high-pass), or the lower edge of the band (band-pass: of the passband;
    /// band-stop: where the passband below ends).
    pub f1: f64,
    /// The upper edge of the band (band-pass, band-stop).
    pub f2: f64,
    /// From each passband edge to its stopband edge.
    pub width: f64,
    /// At most this loss in the passband (dB).
    pub ripple: f64,
    /// At least this attenuation in the stopband (dB).
    pub atten: f64,
    /// Sample rate.
    pub rate: f64,
}

/// The template's bands, in Hz.
#[derive(Clone, Debug, Default)]
pub struct Template {
    /// The passbands.
    pub pass: Vec<(f64, f64)>,
    /// The stopbands.
    pub stop: Vec<(f64, f64)>,
}

/// A designed filter.
#[derive(Clone, Debug)]
pub struct Design {
    /// What was asked.
    pub spec: Spec,
    /// The order (IIR: poles; FIR: taps − 1).
    pub order: usize,
    /// IIR: second-order sections [b0 b1 b2 a0 a1 a2]; empty for an FIR.
    pub sos: Vec<[f64; 6]>,
    /// FIR: the taps; empty for an IIR.
    pub taps: Vec<f64>,
    /// Zeros, poles, gain (z-plane). An FIR's zeros only up to 512 taps.
    pub zpk: Zpk,
    /// The template.
    pub template: Template,
    /// What the design had to give up, if anything.
    pub note: String,
}

/// The highest IIR order offered (sections stay well conditioned in f64), and Bessel's.
pub const MAX_IIR: usize = 40;
const MAX_BESSEL: usize = 20;
/// The longest FIR designed.
pub const MAX_TAPS: usize = 4095;

fn edges(spec: &Spec) -> Result<(Vec<f64>, Vec<f64>, Template), String> {
    let nyq = spec.rate / 2.0;
    let (f1, f2, w) = (spec.f1, spec.f2, spec.width);
    let (wp, ws) = match spec.band {
        Band::Lowpass => (vec![f1], vec![f1 + w]),
        Band::Highpass => (vec![f1], vec![f1 - w]),
        Band::Bandpass => (vec![f1, f2], vec![f1 - w, f2 + w]),
        Band::Bandstop => (vec![f1, f2], vec![f1 + w, f2 - w]),
    };
    if let Some(&f) = wp.iter().find(|&&f| f <= 0.0 || f >= nyq) {
        return Err(format!(
            "an edge at {f:.0} Hz: it must stay between 0 and {nyq:.0} Hz"
        ));
    }
    if let Some(&f) = ws.iter().find(|&&f| f <= 0.0 || f >= nyq) {
        return Err(format!(
            "the transition puts a stopband edge at {f:.0} Hz, outside 0 – {nyq:.0} Hz: narrow it"
        ));
    }
    if matches!(spec.band, Band::Bandpass | Band::Bandstop) && f2 <= f1 {
        return Err("the upper edge must be above the lower one".into());
    }
    if spec.band == Band::Bandstop && ws[0] >= ws[1] {
        return Err("the transitions overlap: narrow them or widen the band".into());
    }
    let t = match spec.band {
        Band::Lowpass => Template {
            pass: vec![(0.0, wp[0])],
            stop: vec![(ws[0], nyq)],
        },
        Band::Highpass => Template {
            pass: vec![(wp[0], nyq)],
            stop: vec![(0.0, ws[0])],
        },
        Band::Bandpass => Template {
            pass: vec![(wp[0], wp[1])],
            stop: vec![(0.0, ws[0]), (ws[1], nyq)],
        },
        Band::Bandstop => Template {
            pass: vec![(0.0, wp[0]), (wp[1], nyq)],
            stop: vec![(ws[0], ws[1])],
        },
    };
    Ok((
        wp.iter().map(|f| f / nyq).collect(),
        ws.iter().map(|f| f / nyq).collect(),
        t,
    ))
}

/// δp, δs from the ripple and the attenuation (dB).
fn deviations(spec: &Spec) -> (f64, f64) {
    let g = 10f64.powf(spec.ripple / 20.0);
    ((g - 1.0) / (g + 1.0), 10f64.powf(-spec.atten / 20.0))
}

/// The magnitude response of the taps on a dense grid of [0, Nyquist] (normalized frequency, gain).
fn fir_response(h: &[f64]) -> Vec<(f64, f64)> {
    let size = (16 * h.len()).next_power_of_two().max(1024);
    let mut buf = vec![C64::ZERO; size / 2 + 1];
    tfr::fft::RealFft::cached(size).forward(h, &mut buf);
    (0..=size / 2)
        .map(|k| (2.0 * k as f64 / size as f64, buf[k].abs()))
        .collect()
}

/// Does an FIR meet the template (passbands within its ripple, around their mean gain of 1; stopbands below δs)?
fn fir_meets(h: &[f64], spec: &Spec, t: &Template) -> bool {
    let nyq = spec.rate / 2.0;
    let (lo, hi) = (
        10f64.powf(-spec.ripple / 20.0),
        10f64.powf(spec.ripple / 40.0),
    );
    let ds = 10f64.powf(-spec.atten / 20.0);
    fir_response(h).iter().all(|&(w, g)| {
        let f = w * nyq;
        let inside = |b: &[(f64, f64)]| b.iter().any(|&(a, c)| f >= a && f <= c);
        (!inside(&t.pass) || (g >= lo && g <= hi)) && (!inside(&t.stop) || g <= ds)
    })
}

/// The FIR's bands (normalized edges), gains and weights for least squares and equiripple.
fn fir_bands(spec: &Spec, t: &Template) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let nyq = spec.rate / 2.0;
    let (dp, ds) = deviations(spec);
    let mut all: Vec<(f64, f64, f64, f64)> = t
        .pass
        .iter()
        .map(|&(a, b)| (a, b, 1.0, 1.0))
        .chain(t.stop.iter().map(|&(a, b)| (a, b, 0.0, dp.max(ds) / ds)))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pass_w = dp.max(ds) / dp;
    let bands = all.iter().flat_map(|b| [b.0 / nyq, b.1 / nyq]).collect();
    let gains = all.iter().map(|b| b.2).collect();
    let weights = all
        .iter()
        .map(|b| if b.2 > 0.0 { pass_w } else { b.3 })
        .collect();
    (bands, gains, weights)
}

fn fir_design(
    method: Method,
    numtaps: usize,
    spec: &Spec,
    t: &Template,
    wp: &[f64],
    ws: &[f64],
) -> Vec<f64> {
    if method == Method::Kaiser {
        // the window method: cutoffs at the middle of the transitions, β from the attenuation
        let (dp, ds) = deviations(spec);
        let beta = fir::kaiser_beta(-20.0 * dp.min(ds).log10());
        let cutoff: Vec<f64> = wp.iter().zip(ws).map(|(p, s)| 0.5 * (p + s)).collect();
        return fir::firwin(
            numtaps,
            &cutoff,
            beta,
            matches!(spec.band, Band::Lowpass | Band::Bandstop),
        );
    }
    let (bands, gains, weights) = fir_bands(spec, t);
    match method {
        Method::LeastSquares => {
            let desired: Vec<f64> = gains.iter().flat_map(|&g| [g, g]).collect();
            fir::firls(numtaps, &bands, &desired, &weights)
        }
        _ => fir::remez(numtaps, &bands, &gains, &weights),
    }
}

/// Designs the filter of the spec.
pub fn design(spec: &Spec) -> Result<Design, String> {
    let (wp, ws, template) = edges(spec)?;
    let mut note = String::new();
    let (order, sos, taps, zpk) = match spec.method {
        Method::Iir(kind) => {
            let cap = if kind == Iir::Bessel {
                MAX_BESSEL
            } else {
                MAX_IIR
            };
            let (mut n, mut wn) = match spec.order {
                Some(n) => (
                    n.clamp(1, cap),
                    iir::critical_for_order(
                        kind,
                        spec.band,
                        n.clamp(1, cap),
                        &wp,
                        spec.ripple,
                        spec.atten,
                    ),
                ),
                None if kind == Iir::Bessel => {
                    // the lowest order whose stopband edges are attenuated enough (Bessel: −3 dB at the passband edges)
                    let meets = |n: usize| {
                        let sos = iir::zpk2sos(&iir::iirfilter(kind, n, spec.band, &wp, 0.0, 0.0));
                        ws.iter()
                            .all(|&w| -20.0 * gain(&sos, w).log10() >= spec.atten)
                    };
                    match (1..=cap).find(|&n| meets(n)) {
                        Some(n) => (n, wp.clone()),
                        None => {
                            // its magnitude tends to a Gaussian whatever the order: a wider transition, or another family
                            note = format!(
                                "Bessel cannot reach {:.0} dB at the stopband edge: order {cap}",
                                spec.atten
                            );
                            (cap, wp.clone())
                        }
                    }
                }
                None => iir::min_order(kind, spec.band, &wp, &ws, spec.ripple, spec.atten)
                    .ok_or("no order formula for this method")?,
            };
            n = n.max(1);
            if n > cap {
                note = format!("the template needs order {n}: capped at {cap}");
                n = cap;
                wn = iir::critical_for_order(kind, spec.band, n, &wp, spec.ripple, spec.atten);
            }
            let zpk = iir::iirfilter(kind, n, spec.band, &wn, spec.ripple, spec.atten);
            let order = zpk.p.len();
            (order, iir::zpk2sos(&zpk), vec![], zpk)
        }
        method => {
            let (dp, ds) = deviations(spec);
            let odd = |n: usize| (n | 1).clamp(3, MAX_TAPS);
            let taps = match spec.order {
                Some(o) => fir_design(method, odd(o + 1), spec, &template, &wp, &ws),
                None => {
                    // an estimate (Kaiser's formula, or Herrmann's), then the shortest odd length meeting the
                    // template: growing by half until it does, then halving the gap
                    let est = if method == Method::Kaiser {
                        fir::kaiserord(-20.0 * dp.min(ds).log10(), spec.width / (spec.rate / 2.0)).0
                    } else {
                        let df = wp
                            .iter()
                            .zip(&ws)
                            .map(|(p, s)| (p - s).abs() / 2.0)
                            .fold(f64::INFINITY, f64::min);
                        fir::herrmann(dp, ds, df).ceil().max(3.0) as usize
                    };
                    let est = odd(est);
                    let ok = |n: usize| {
                        let h = fir_design(method, n, spec, &template, &wp, &ws);
                        fir_meets(&h, spec, &template).then_some(h)
                    };
                    let (mut lo, mut hi) = (est, est);
                    let mut best = ok(est);
                    while best.is_none() && hi < MAX_TAPS {
                        lo = hi;
                        hi = odd(hi + (hi / 2).max(2));
                        best = ok(hi);
                    }
                    match best {
                        None => {
                            note = format!("the template needs more than {MAX_TAPS} taps: capped");
                            fir_design(method, MAX_TAPS, spec, &template, &wp, &ws)
                        }
                        Some(mut h) => {
                            while hi > lo + 2 {
                                let mid = odd((lo + hi) / 2);
                                if mid >= hi || mid <= lo {
                                    break;
                                }
                                match ok(mid) {
                                    Some(m) => {
                                        hi = mid;
                                        h = m;
                                    }
                                    None => lo = mid,
                                }
                            }
                            h
                        }
                    }
                }
            };
            let zpk = if taps.len() <= 512 {
                Zpk {
                    z: special::roots(&taps.iter().rev().copied().collect::<Vec<_>>(), None),
                    p: vec![C64::ZERO; taps.len() - 1],
                    k: taps[0],
                }
            } else {
                Zpk {
                    z: vec![],
                    p: vec![],
                    k: taps[0],
                }
            };
            (taps.len() - 1, vec![], taps, zpk)
        }
    };
    // a numerical breakdown (an extreme template) is said, never run
    let finite = sos.iter().flatten().chain(&taps).all(|v| v.is_finite());
    if !finite || taps.is_empty() && sos.is_empty() {
        return Err("this template is beyond what the design can compute: widen the transition or lower the order".into());
    }
    Ok(Design {
        spec: *spec,
        order,
        sos,
        taps,
        zpk,
        template,
        note,
    })
}

impl Spec {
    /// The spec of the Filter effect's parameters (response, method, fit, order, f1, f2, width, ripple, atten,
    /// phase), and whether it runs zero-phase.
    pub fn from_params(p: &[f32], rate: f64) -> (Spec, bool) {
        let g = |i: usize| p.get(i).copied().unwrap_or(0.0) as f64;
        let band = match g(0) as u32 {
            1 => Band::Highpass,
            2 => Band::Bandpass,
            3 => Band::Bandstop,
            _ => Band::Lowpass,
        };
        let spec = Spec {
            band,
            method: Method::from_code(g(1) as u32),
            order: (g(2) >= 0.5).then_some(g(3).round().max(1.0) as usize),
            f1: g(4),
            f2: g(5),
            width: g(6),
            ripple: g(7),
            atten: g(8),
            rate,
        };
        (spec, g(9) >= 0.5)
    }
}

/// |H| of sections at a normalized frequency.
pub fn gain(sos: &[[f64; 6]], w: f64) -> f64 {
    let z = C64::cis(-core::f64::consts::PI * w);
    let z2 = z * z;
    sos.iter()
        .map(|s| {
            let b = C64::new(s[0], 0.0) + z.scale(s[1]) + z2.scale(s[2]);
            let a = C64::new(s[3], 0.0) + z.scale(s[4]) + z2.scale(s[5]);
            (b / a).abs()
        })
        .product()
}

impl Design {
    /// Everything a view or an export needs, as JSON: the kind and order, the sections or the taps, the zeros and
    /// poles, the template (Hz, dB), how it runs, and the note.
    pub fn json(&self, zero_phase: bool) -> String {
        let mut j = crate::json::Json::new();
        let nums = |j: &mut crate::json::Json, v: &[f64]| {
            j.arr_open();
            v.iter().for_each(|&x| {
                j.num(x);
            });
            j.arr_close();
        };
        let roots = |j: &mut crate::json::Json, v: &[C64]| {
            j.arr_open();
            for c in v {
                j.arr_open().num(c.re).num(c.im).arr_close();
            }
            j.arr_close();
        };
        j.obj_open();
        j.key("kind")
            .str(if self.taps.is_empty() { "iir" } else { "fir" });
        j.key("order").num(self.order as f64);
        j.key("rate").num(self.spec.rate);
        j.key("zeroPhase").bool(zero_phase);
        j.key("sos").arr_open();
        for s in &self.sos {
            nums(&mut j, s);
        }
        j.arr_close();
        j.key("taps");
        nums(&mut j, &self.taps);
        j.key("zeros");
        roots(&mut j, &self.zpk.z);
        j.key("poles");
        roots(&mut j, &self.zpk.p);
        j.key("gain").num(self.zpk.k);
        j.key("pass").arr_open();
        for &(a, b) in &self.template.pass {
            j.arr_open().num(a).num(b).arr_close();
        }
        j.arr_close();
        j.key("stop").arr_open();
        for &(a, b) in &self.template.stop {
            j.arr_open().num(a).num(b).arr_close();
        }
        j.arr_close();
        j.key("ripple").num(self.spec.ripple);
        j.key("atten").num(self.spec.atten);
        j.key("note").str(&self.note);
        j.obj_close();
        j.finish()
    }

    /// Runs the filter over x in place, causal or zero-phase.
    pub fn run(&self, x: &mut [f64], zero_phase: bool) {
        if self.taps.is_empty() {
            if zero_phase {
                filter::sosfiltfilt(&self.sos, x);
            } else {
                filter::sosfilt(&self.sos, x);
            }
        } else {
            filter::fir_apply(&self.taps, x, zero_phase);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_meets_a_lowpass_template() {
        for code in 0..8 {
            let spec = Spec {
                band: Band::Lowpass,
                method: Method::from_code(code),
                order: None,
                f1: 4000.0,
                f2: 0.0,
                width: 2000.0,
                ripple: 1.0,
                atten: 50.0,
                rate: 48000.0,
            };
            let d = design(&spec).unwrap();
            if code == 4 {
                // Bessel: a Gaussian-like magnitude, 50 dB is out of its reach one octave and a half away
                assert!(!d.note.is_empty());
                continue;
            }
            assert!(d.note.is_empty(), "{code}: {}", d.note);
            let g = |f: f64| {
                if d.taps.is_empty() {
                    gain(&d.sos, f / 24000.0)
                } else {
                    fir_response(&d.taps)
                        .iter()
                        .min_by(|a, b| {
                            (a.0 - f / 24000.0)
                                .abs()
                                .total_cmp(&(b.0 - f / 24000.0).abs())
                        })
                        .unwrap()
                        .1
                }
            };
            let pass = -20.0 * g(4000.0).log10();
            let stop = -20.0 * g(6000.0).log10();
            assert!(
                pass <= 1.0 + 1e-3,
                "{code}: pass {pass} dB, order {}",
                d.order
            );
            assert!(
                stop >= 50.0 - 1e-3,
                "{code}: stop {stop} dB, order {}",
                d.order
            );
        }
    }

    #[test]
    fn bad_templates_are_refused() {
        let mut spec = Spec {
            band: Band::Bandstop,
            method: Method::Iir(Iir::Elliptic),
            order: None,
            f1: 1000.0,
            f2: 1200.0,
            width: 300.0,
            ripple: 1.0,
            atten: 40.0,
            rate: 48000.0,
        };
        assert!(design(&spec).is_err());
        spec.band = Band::Lowpass;
        spec.f1 = 23900.0;
        assert!(design(&spec).is_err());
    }
}
