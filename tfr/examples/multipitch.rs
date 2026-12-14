//! How well tfr::multipitch reads notes that are known: struck stiff strings (signals::string) one at a time, in
//! intervals, in chords, in a random polyphony and struck again over a held chord. Prints precision, recall and
//! F-measure per scenario: a note is found when the same key starts within 50 ms.
//!
//! cargo run --release -p tfr --example multipitch -- [name] [-v] [--dump dir | --read dir]
//!
//! `-v` lists the notes missed and those found that were not played. To measure on another instrument: `--dump dir`
//! writes each scenario's notes as text (a line per note: midi, start and length in seconds, velocity), a sampler
//! plays them, and `--read dir` reads the sound back from dir/<scenario>.f32 (mono, f32 little-endian, 44.1 kHz).

use std::time::Instant;
use tfr::multipitch::{transcribe, Multipitch};
use tfr::signals;

/// A note played: its key, its start and length in seconds, its amplitude.
#[derive(Clone, Copy, Debug)]
struct Ref {
    midi: u8,
    at: f64,
    dur: f64,
    amp: f64,
}

/// A piano-like inharmonicity: lowest around C3, rising towards both ends of the keyboard.
fn stiff(m: u8) -> f64 {
    2.0e-4 * 2f64.powf((m as f64 - 48.0) / 9.0) + 6e-5 * 2f64.powf((36.0 - m as f64) / 8.0)
}

/// The notes played by struck strings, each with the knock of its attack and a short release, over a faint noise.
fn synth(notes: &[Ref], rate: f64, len: f64, cents: f64, harmonic: bool) -> Vec<f64> {
    let n = (len * rate) as usize;
    let mut x: Vec<f64> = signals::noise(n, 7).iter().map(|v| v * 1e-4).collect();
    for (i, r) in notes.iter().enumerate() {
        let f0 = 440.0 * 2f64.powf((r.midi as f64 - 69.0 + cents / 100.0) / 12.0) / rate;
        let tau = 2.5 * 2f64.powf(-(r.midi as f64 - 48.0) / 18.0) * rate;
        let m = ((r.dur + 0.25) * rate) as usize;
        let b = if harmonic { 0.0 } else { stiff(r.midi) };
        let s = signals::string(m, f0, b, tau, r.amp, 1000 + i as u64);
        let thump = signals::noise((0.015 * rate) as usize, 50 + i as u64);
        let a0 = (r.at * rate) as usize;
        for (k, v) in s.iter().enumerate() {
            let t = k as f64 / rate;
            let rel = if t > r.dur {
                (-(t - r.dur) / 0.03).exp()
            } else {
                1.0
            };
            if a0 + k < n {
                x[a0 + k] += v * rel;
            }
        }
        let mut lp = 0.0;
        for (k, v) in thump.iter().enumerate() {
            lp += 0.2 * (v - lp);
            let e = (PI_HALF * k as f64 / thump.len() as f64).cos().powi(2);
            if a0 + k < n {
                x[a0 + k] += 0.08 * r.amp * lp * e;
            }
        }
    }
    x
}
const PI_HALF: f64 = std::f64::consts::FRAC_PI_2;

/// A small seeded generator (xorshift), so the random scenario is the same at every run.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
}

/// Transcribes `x`, prints the scenario's line, returns (notes found that were played, notes found, notes played).
fn score(name: &str, refs: &[Ref], x: &[f64], rate: f64, verbose: bool) -> (usize, usize, usize) {
    let p = Multipitch::new(rate);
    let t0 = Instant::now();
    let tr = transcribe(x, rate, &p);
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let sec = |f: usize| f as f64 / rate;
    let mut used = vec![false; tr.notes.len()];
    let mut hit = 0;
    let mut missed = Vec::new();
    for r in refs {
        let best = tr
            .notes
            .iter()
            .enumerate()
            .filter(|(i, n)| !used[*i] && n.midi == r.midi && (sec(n.start) - r.at).abs() <= 0.05)
            .min_by(|a, b| {
                (sec(a.1.start) - r.at)
                    .abs()
                    .total_cmp(&(sec(b.1.start) - r.at).abs())
            });
        match best {
            Some((i, _)) => {
                used[i] = true;
                hit += 1;
            }
            None => missed.push(*r),
        }
    }
    let extra: Vec<_> = tr
        .notes
        .iter()
        .zip(&used)
        .filter(|(_, u)| !**u)
        .map(|(n, _)| *n)
        .collect();
    let top = tr.notes.iter().fold(f64::MIN, |a, n| a.max(n.level));
    let (pr, rc) = (
        hit as f64 / tr.notes.len().max(1) as f64,
        hit as f64 / refs.len().max(1) as f64,
    );
    println!(
        "{name:28} ref {:4} found {:4} hit {:4}  P {:.2} R {:.2} F {:.2}  tuning {:+.1} ct  {:.0} ms for {:.1} s",
        refs.len(),
        tr.notes.len(),
        hit,
        pr,
        rc,
        2.0 * pr * rc / (pr + rc).max(1e-9),
        tr.tuning,
        ms,
        x.len() as f64 / rate
    );
    if verbose {
        for r in &missed {
            println!(
                "    missed  {:3} at {:.2} s ({:.2} s, amp {:.2})",
                r.midi, r.at, r.dur, r.amp
            );
        }
        for n in extra.iter().filter(|n| n.level > top - 40.0) {
            println!(
                "    extra   {:3} at {:.2}–{:.2} s  {:.1} dB re top  B {:.1e}  pitch {:.2}",
                n.midi,
                sec(n.start),
                sec(n.end),
                n.level - top,
                n.stiffness,
                n.pitch
            );
        }
    }
    (hit, tr.notes.len(), refs.len())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let verbose = args.iter().any(|a| a == "-v");
    let rate = 44100.0;
    let mut total = (0, 0, 0);
    // --dump dir: the scenarios' notes as text (midi, start, length, velocity), for another instrument to play;
    // --read dir: the same scenarios, their sound read from dir/<name>.f32 (mono f32 at 44.1 kHz)
    let dir = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let (dump, read) = (dir("--dump"), dir("--read"));
    let only = args
        .iter()
        .skip(1)
        .find(|a| !a.starts_with('-') && Some(*a) != dump.as_ref() && Some(*a) != read.as_ref())
        .cloned();
    let want = |n: &str| only.as_deref().map_or(true, |o| n.contains(o));
    let mut run = |name: &str, refs: Vec<Ref>, len: f64, cents: f64, harmonic: bool| {
        if !want(name) {
            return;
        }
        let file = name.replace(' ', "_");
        if let Some(d) = &dump {
            let text: String = refs
                .iter()
                .map(|r| {
                    format!(
                        "{} {:.4} {:.4} {}\n",
                        r.midi,
                        r.at,
                        r.dur,
                        (40.0 + 250.0 * r.amp).min(127.0) as u8
                    )
                })
                .collect();
            std::fs::write(format!("{d}/{file}.txt"), text).unwrap();
            return;
        }
        let x = match &read {
            Some(d) => {
                let Ok(bytes) = std::fs::read(format!("{d}/{file}.f32")) else {
                    return;
                };
                bytes
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64)
                    .collect()
            }
            None => synth(&refs, rate, len, cents, harmonic),
        };
        let r = score(name, &refs, &x, rate, verbose);
        total = (total.0 + r.0, total.1 + r.1, total.2 + r.2);
    };

    // one note at a time, up the keyboard
    let singles: Vec<Ref> = (0..22)
        .map(|i| Ref {
            midi: 24 + 4 * i as u8,
            at: 0.2 + 0.7 * i as f64,
            dur: 0.55,
            amp: 0.3,
        })
        .collect();
    run("singles", singles.clone(), 16.0, 0.0, false);
    run("singles harmonic", singles.clone(), 16.0, 0.0, true);
    run("singles +23 ct", singles, 16.0, 23.0, false);

    // two notes: semitone, third, fifth, octave, twelfth, in five registers
    let mut dy = Vec::new();
    let mut at = 0.2;
    for base in [36u8, 48, 60, 72, 84] {
        for iv in [1u8, 4, 7, 12, 19] {
            dy.push(Ref {
                midi: base,
                at,
                dur: 0.6,
                amp: 0.3,
            });
            dy.push(Ref {
                midi: base + iv,
                at,
                dur: 0.6,
                amp: 0.25,
            });
            at += 0.8;
        }
    }
    run("dyads", dy, at + 0.5, 0.0, false);

    // chords of three to six notes
    let mut ch = Vec::new();
    let mut at = 0.2;
    for base in [36u8, 43, 48, 55, 60, 67, 72] {
        for shape in [
            &[0u8, 4, 7][..],
            &[0, 3, 7, 10],
            &[0, 7, 12, 16, 19],
            &[0, 4, 7, 12, 16, 24],
        ] {
            for (i, d) in shape.iter().enumerate() {
                ch.push(Ref {
                    midi: base + d,
                    at,
                    dur: 0.9,
                    amp: 0.3 - 0.03 * i as f64,
                });
            }
            at += 1.1;
        }
    }
    run("chords", ch, at + 0.5, 0.0, false);

    // a random polyphony: about five notes a second for 30 s, from C2 to C7
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let mut rnd = Vec::new();
    let mut at = 0.2;
    while at < 29.0 {
        let midi = 36 + (rng.next() * 60.0) as u8;
        let dur = 0.15 + 1.2 * rng.next() * rng.next();
        let amp = 0.08 + 0.3 * rng.next();
        // the same key is not struck while it sounds
        if !rnd
            .iter()
            .any(|r: &Ref| r.midi == midi && r.at + r.dur + 0.1 > at)
        {
            rnd.push(Ref { midi, at, dur, amp });
        }
        at += -0.2 * rng.next().ln();
    }
    run("random polyphony", rnd, 30.5, 0.0, false);

    // a key struck again and again, over a held chord
    let mut rep = vec![
        Ref {
            midi: 48,
            at: 0.2,
            dur: 3.6,
            amp: 0.3,
        },
        Ref {
            midi: 55,
            at: 0.2,
            dur: 3.6,
            amp: 0.25,
        },
    ];
    for i in 0..8 {
        rep.push(Ref {
            midi: 72,
            at: 0.2 + 0.4 * i as f64,
            dur: 0.3,
            amp: 0.25,
        });
        rep.push(Ref {
            midi: 76,
            at: 0.4 + 0.4 * i as f64,
            dur: 0.5,
            amp: 0.2,
        });
    }
    run("repeated keys", rep, 4.2, 0.0, false);

    let (pr, rc) = (
        total.0 as f64 / total.1.max(1) as f64,
        total.0 as f64 / total.2.max(1) as f64,
    );
    println!(
        "all: P {:.3} R {:.3} F {:.3}",
        pr,
        rc,
        2.0 * pr * rc / (pr + rc).max(1e-9)
    );
}
