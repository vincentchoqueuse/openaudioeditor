//! The filter design functions on the command line, for `engine/validation/filters.py` (against scipy.signal).
//! Each prints one JSON object. Frequencies normalized to Nyquist.
//!
//! ```text
//! design iir KIND N BAND RP RS WN...           {"z":[[re,im]…], "p":…, "k":…, "sos":[[6]…], "b":…, "a":…}
//! design ord KIND BAND GPASS GSTOP WP... -- WS...   {"n":…, "wn":[…]}
//! design kaiserord RIPPLE WIDTH                {"n":…, "beta":…}
//! design firwin N BETA PASS_ZERO CUTOFF...     {"h":[…]}
//! design firls N EDGES... -- GAINS... -- WEIGHTS...   {"h":[…]}
//! design remez N EDGES... -- GAINS... -- WEIGHTS...   {"h":[…]}
//! design sosfilt ZERO_PHASE SOS(6k values)     stdin: x (f64 LE) → {"y":[…]}
//! design spec BAND METHOD ORDER F1 F2 WIDTH RIPPLE ATTEN RATE   {"order":…, "sos":…, "taps":…, "note":…}
//! ```
//! KIND: butter, cheby1, cheby2, ellip, bessel; BAND: low, high, bandpass, bandstop.

use editor::dsp::design::{self, filter, fir, iir, Band, Iir, Method, Spec};
use std::io::Read;

fn num(s: &str) -> f64 {
    s.parse().unwrap_or_else(|_| panic!("not a number: {s}"))
}

fn kind(s: &str) -> Iir {
    match s {
        "butter" => Iir::Butterworth,
        "cheby1" => Iir::Chebyshev1,
        "cheby2" => Iir::Chebyshev2,
        "ellip" => Iir::Elliptic,
        "bessel" => Iir::Bessel,
        _ => panic!("kind {s}"),
    }
}

fn band(s: &str) -> Band {
    match s {
        "low" => Band::Lowpass,
        "high" => Band::Highpass,
        "bandpass" => Band::Bandpass,
        "bandstop" => Band::Bandstop,
        _ => panic!("band {s}"),
    }
}

fn list(v: &[f64]) -> String {
    format!(
        "[{}]",
        v.iter()
            .map(|x| format!("{x:e}"))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn groups(a: &[String]) -> Vec<Vec<f64>> {
    a.split(|s| s == "--")
        .map(|g| g.iter().map(|s| num(s)).collect())
        .collect()
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = match a[0].as_str() {
        "iir" => {
            let wn: Vec<f64> = a[6..].iter().map(|s| num(s)).collect();
            let z = iir::iirfilter(
                kind(&a[1]),
                num(&a[2]) as usize,
                band(&a[3]),
                &wn,
                num(&a[4]),
                num(&a[5]),
            );
            let cl = |v: &[tfr::complex::C64]| {
                format!(
                    "[{}]",
                    v.iter()
                        .map(|c| format!("[{:e},{:e}]", c.re, c.im))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            };
            let sos = iir::zpk2sos(&z);
            let (b, aa) = iir::zpk2tf(&z);
            format!(
                "{{\"z\":{},\"p\":{},\"k\":{:e},\"sos\":[{}],\"b\":{},\"a\":{}}}",
                cl(&z.z),
                cl(&z.p),
                z.k,
                sos.iter().map(|s| list(s)).collect::<Vec<_>>().join(","),
                list(&b),
                list(&aa)
            )
        }
        "ord" => {
            let g = groups(&a[5..]);
            match iir::min_order(
                kind(&a[1]),
                band(&a[2]),
                &g[0],
                &g[1],
                num(&a[3]),
                num(&a[4]),
            ) {
                Some((n, wn)) => format!("{{\"n\":{n},\"wn\":{}}}", list(&wn)),
                None => "{}".into(),
            }
        }
        "kaiserord" => {
            let (n, beta) = fir::kaiserord(num(&a[1]), num(&a[2]));
            format!("{{\"n\":{n},\"beta\":{beta:e}}}")
        }
        "firwin" => {
            let cutoff: Vec<f64> = a[4..].iter().map(|s| num(s)).collect();
            format!(
                "{{\"h\":{}}}",
                list(&fir::firwin(
                    num(&a[1]) as usize,
                    &cutoff,
                    num(&a[2]),
                    a[3] == "1"
                ))
            )
        }
        "firls" | "remez" => {
            let g = groups(&a[2..]);
            let n = num(&a[1]) as usize;
            let h = if a[0] == "firls" {
                fir::firls(n, &g[0], &g[1], &g[2])
            } else {
                fir::remez(n, &g[0], &g[1], &g[2])
            };
            format!("{{\"h\":{}}}", list(&h))
        }
        "sosfilt" => {
            let mut raw = Vec::new();
            std::io::stdin().read_to_end(&mut raw).expect("stdin");
            let mut x: Vec<f64> = raw
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| f64::from_le_bytes(*b))
                .collect();
            let v: Vec<f64> = a[2..].iter().map(|s| num(s)).collect();
            let sos: Vec<[f64; 6]> = v.as_chunks::<6>().0.to_vec();
            if a[1] == "1" {
                filter::sosfiltfilt(&sos, &mut x);
            } else {
                filter::sosfilt(&sos, &mut x);
            }
            format!("{{\"y\":{}}}", list(&x))
        }
        "spec" => {
            let order = num(&a[3]) as usize;
            let spec = Spec {
                band: band(&a[1]),
                method: Method::from_code(num(&a[2]) as u32),
                order: (order > 0).then_some(order),
                f1: num(&a[4]),
                f2: num(&a[5]),
                width: num(&a[6]),
                ripple: num(&a[7]),
                atten: num(&a[8]),
                rate: num(&a[9]),
            };
            match design::design(&spec) {
                Ok(d) => format!(
                    "{{\"order\":{},\"sos\":[{}],\"taps\":{},\"note\":\"{}\"}}",
                    d.order,
                    d.sos.iter().map(|s| list(s)).collect::<Vec<_>>().join(","),
                    list(&d.taps),
                    d.note
                ),
                Err(e) => format!("{{\"error\":\"{e}\"}}"),
            }
        }
        other => panic!("unknown command {other}"),
    };
    println!("{out}");
}
