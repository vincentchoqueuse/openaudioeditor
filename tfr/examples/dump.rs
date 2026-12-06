//! Dumps tfr's results for cross-validation against Python libraries (see `validation/validate.py`).
//!
//! Reads a real signal from stdin (little-endian f64) and writes a matrix to stdout: two f64 giving its shape
//! (rows, columns), then the values row after row (complex values as re, im pairs).
//!
//! ```text
//! dump stft     WINDOW LEN NFFT HOP   frames × bins × 6 complex: F_h, F_Th, F_Dh, F_T²h, F_TDh, F_D²h
//! dump reassign WINDOW LEN NFFT HOP MU   frames × bins × 3: |F|² (scaled), t̂, ω̂ (MU < 0: classical); NaN if none
//! dump sst      WINDOW LEN NFFT HOP   frames × bins complex, then the inverse as one more row (re, 0)
//! dump cwt      OMEGA0 LEN HOP W1 W2 …   frames × rows × 2 complex: W, ∂ₜW at row frequencies W1, W2 … (rad)
//! dump wvd      WINDOW LEN SMOOTH HOP   frames × LEN values, ω_k = πk / LEN
//! dump emd      STOP NBSYM   (IMFs + residue) × n; STOP: rilling, fixe:N or snum:N
//! dump eemd     STOP TRIALS   (modes + residue) × n; stdin: x, then TRIALS noises (scaled), each n long
//! dump ceemdan  STOP TRIALS EPSILON   (modes + residue) × n; stdin as eemd (unit noises)
//! dump hilbert   1 × n complex: the analytic signal
//! dump inst      2 × n: instantaneous amplitude, frequency (rad / sample)
//! dump eigh N    (N + 1) × N: the eigenvalues (decreasing), then the eigenvectors as rows; stdin: an N × N matrix
//! dump eigvals N   1 × N complex; stdin: an N × N matrix
//! dump roots     1 × deg complex; stdin: the coefficients, highest power first
//! dump inv N     N × N; stdin: an N × N matrix
//! dump cov M FB   M × M: the covariance (FB 1: forward-backward)
//! dump crit M ORDER   1 × M: the criterion of each dimension (ORDER mdl or aic, forward-backward covariance)
//! dump music M R NFFT   1 × (NFFT/2 + 1): the pseudospectrum (forward-backward, dimension R)
//! dump rootmusic M R   lines × 2: ω, radius (forward-backward)
//! dump esprit M R FB   lines × 4: ω, damping, amplitude, phase
//! dump pyin RATE FMIN FMAX FRAME HOP   3 × frames: f0 (NaN unvoiced), voiced (0 / 1), voiced probability
//! ```
//!
//! WINDOW: hann, hamming, bh, rect or gauss:ALPHA. Frames are centred at 0, HOP, 2·HOP, … like `Stft::analyze`.

use std::io::{Read, Write};
use tfr::cwt::{self, Wavelet};
use tfr::emd::{self, Emd, Stop};
use tfr::reassign::{position, spectrogram_scale, Reassign};
use tfr::sst;
use tfr::subspace::{self, Order};
use tfr::wvd::{Kernel, Wvd};
use tfr::{Need, Stft, Window, C64};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut raw = Vec::new();
    std::io::stdin().read_to_end(&mut raw).expect("stdin");
    let x: Vec<f64> = raw
        .chunks_exact(8)
        .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
        .collect();
    // TFR_BENCH=k: run k times and print the median time on stderr ("bench <ms>"), for validation/bench.py
    let runs: usize = std::env::var("TFR_BENCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let mut times = Vec::with_capacity(runs);
    let mut result = None;
    for _ in 0..runs {
        let t = std::time::Instant::now();
        result = Some(compute(&x, &args));
        times.push(t.elapsed().as_secs_f64() * 1e3);
    }
    if std::env::var("TFR_BENCH").is_ok() {
        times.sort_by(f64::total_cmp);
        eprintln!("bench {}", times[runs / 2]);
    }
    let (rows, cols, data) = result.expect("one run");
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for v in [rows as f64, cols as f64].iter().chain(&data) {
        out.write_all(&v.to_le_bytes()).expect("stdout");
    }
}

fn compute(x: &[f64], args: &[String]) -> Matrix {
    match args.first().map(String::as_str) {
        Some("stft") => stft(x, &args[1..]),
        Some("reassign") => reassign(x, &args[1..]),
        Some("sst") => synchrosqueeze(x, &args[1..]),
        Some("cwt") => wavelets(x, &args[1..]),
        Some("wvd") => wigner_ville(x, &args[1..]),
        Some("emd") => decomposition(x, &args[1..], "emd"),
        Some("eemd") => decomposition(x, &args[1..], "eemd"),
        Some("ceemdan") => decomposition(x, &args[1..], "ceemdan"),
        Some("hilbert") => {
            let z = emd::analytic(x);
            let mut data = Vec::new();
            z.iter().for_each(|v| push(&mut data, *v));
            (1, 2 * x.len(), data)
        }
        Some("eigh") => {
            let n: usize = num(&args[1]);
            let e = tfr::linalg::sym_eig(x, n);
            let mut data = e.values.clone();
            (0..n).for_each(|k| data.extend(e.column(k)));
            (n + 1, n, data)
        }
        Some("eigvals") => {
            let n: usize = num(&args[1]);
            let mut data = Vec::new();
            tfr::linalg::eigvals(x, n)
                .into_iter()
                .for_each(|v| push(&mut data, v));
            (1, 2 * n, data)
        }
        Some("roots") => {
            let r = tfr::linalg::roots(x);
            let mut data = Vec::new();
            r.iter().for_each(|v| push(&mut data, *v));
            (1, 2 * r.len(), data)
        }
        Some("inv") => {
            let n: usize = num(&args[1]);
            (
                n,
                n,
                tfr::linalg::inverse(x, n).unwrap_or_else(|| vec![f64::NAN; n * n]),
            )
        }
        Some("cov") => {
            let m: usize = num(&args[1]);
            (m, m, subspace::covariance(x, m, num::<u8>(&args[2]) == 1))
        }
        Some("crit") => {
            let m: usize = num(&args[1]);
            let order = if args[2] == "aic" {
                Order::Aic
            } else {
                Order::Mdl
            };
            let md = subspace::model(x, m, order, true);
            (
                1,
                m,
                subspace::criterion(&md.eig.values, md.snapshots, order),
            )
        }
        Some("music") => {
            let (m, r, nfft): (usize, usize, usize) = (num(&args[1]), num(&args[2]), num(&args[3]));
            let ps = subspace::model(x, m, Order::Sinusoids(r / 2), true).pseudospectrum(nfft);
            (1, ps.len(), ps)
        }
        Some("rootmusic") => {
            let (m, r): (usize, usize) = (num(&args[1]), num(&args[2]));
            let l = subspace::model(x, m, Order::Sinusoids(r / 2), true).root_music();
            (
                l.len(),
                2,
                l.iter().flat_map(|&(w, rho)| [w, rho]).collect(),
            )
        }
        Some("esprit") => {
            let (m, r): (usize, usize) = (num(&args[1]), num(&args[2]));
            let l =
                subspace::model(x, m, Order::Sinusoids(r / 2), num::<u8>(&args[3]) == 1).esprit();
            let a = subspace::amplitudes(x, &l);
            (
                a.len(),
                4,
                a.iter()
                    .flat_map(|l| [l.omega, l.damping, l.amplitude, l.phase])
                    .collect(),
            )
        }
        Some("pyin") => {
            let rate: f64 = num(&args[1]);
            let mut p = tfr::pitch::Pyin::new(num(&args[2]), num(&args[3]), num(&args[4]));
            p.hop = num(&args[5]);
            let t = tfr::pitch::pyin(x, rate, &p);
            let n = t.f0.len();
            let mut data = t.f0.clone();
            data.extend(t.voiced.iter().map(|&v| if v { 1.0 } else { 0.0 }));
            data.extend(&t.voiced_prob);
            (3, n, data)
        }
        Some("inst") => {
            let (a, w) = emd::instantaneous(x);
            (2, x.len(), a.into_iter().chain(w).collect())
        }
        _ => {
            eprintln!("usage: dump stft|reassign|sst|cwt|wvd|emd|eemd|ceemdan|hilbert|inst|eigh|eigvals|roots|inv|cov|crit|music|rootmusic|esprit|pyin ARGS < signal.f64 > out.f64");
            std::process::exit(2);
        }
    }
}

type Matrix = (usize, usize, Vec<f64>);

fn window(s: &str) -> Window {
    match s {
        "hann" => Window::Hann,
        "hamming" => Window::Hamming,
        "bh" => Window::BlackmanHarris,
        "rect" => Window::Rect,
        _ => match s.strip_prefix("gauss:") {
            Some(a) => Window::Gaussian { alpha: num(a) },
            None => panic!("unknown window {s}"),
        },
    }
}

fn num<T: std::str::FromStr>(s: &str) -> T {
    s.parse().unwrap_or_else(|_| panic!("not a number: {s}"))
}

fn times(n: usize, hop: usize) -> impl Iterator<Item = isize> {
    (0..n).step_by(hop.max(1)).map(|t| t as isize)
}

fn push(data: &mut Vec<f64>, v: C64) {
    data.extend([v.re, v.im]);
}

fn stft(x: &[f64], a: &[String]) -> Matrix {
    let mut s = Stft::new(window(&a[0]), num(&a[1]), num(&a[2]));
    let mut data = Vec::new();
    let mut frames = 0;
    for t in times(x.len(), num(&a[3])) {
        let f = s.frame_at(x, t, Need::Second);
        for k in 0..s.bins() {
            for v in [f.h[k], f.th[k], f.dh[k], f.t2h[k], f.tdh[k], f.d2h[k]] {
                push(&mut data, v);
            }
        }
        frames += 1;
    }
    (frames, s.bins() * 12, data)
}

fn reassign(x: &[f64], a: &[String]) -> Matrix {
    let mut s = Stft::new(window(&a[0]), num(&a[1]), num(&a[2]));
    let mu: f64 = num(&a[4]);
    let how = if mu < 0.0 {
        Reassign::Classical
    } else {
        Reassign::LevenbergMarquardt { mu }
    };
    let scale = spectrogram_scale(&s);
    let mut data = Vec::new();
    let mut frames = 0;
    for t in times(x.len(), num(&a[3])) {
        let f = s.frame_at(x, t, how.need());
        for k in 0..s.bins() {
            let (dt, w) = position(&f, k, s.omega(k), how).unwrap_or((f64::NAN, f64::NAN));
            data.extend([f.h[k].norm_sqr() * scale, t as f64 + dt, w]);
        }
        frames += 1;
    }
    (frames, s.bins() * 3, data)
}

fn synchrosqueeze(x: &[f64], a: &[String]) -> Matrix {
    let mut s = Stft::new(window(&a[0]), num(&a[1]), num(&a[2]));
    let q = sst::synchrosqueeze(&mut s, x, num(&a[3]));
    let bins = q.freqs.len();
    let mut data = Vec::new();
    for &v in &q.data {
        push(&mut data, v);
    }
    let mut back = sst::inverse(&s, &q);
    back.resize(bins, 0.0);
    for v in back.into_iter().take(bins) {
        push(&mut data, C64::new(v, 0.0));
    }
    (q.times.len() + 1, bins * 2, data)
}

fn wavelets(x: &[f64], a: &[String]) -> Matrix {
    let m = cwt::Shape::new(Wavelet::unpack(num(&a[0]))); // ω0, or a packed wavelet (cwt::Wavelet::unpack)
    let len: usize = num(&a[1]);
    let rows: Vec<f64> = a[3..].iter().map(|s| num(s)).collect();
    let mut s = Stft::new(Window::Rect, len, len);
    let mut data = Vec::new();
    let mut frames = 0;
    for t in times(x.len(), num(&a[2])) {
        let spectrum = s.frame_at(x, t, Need::Plain).h;
        for &wf in &rows {
            let (w, dw) = cwt::coefficient(&spectrum, len, &m, wf);
            push(&mut data, w);
            push(&mut data, dw);
        }
        frames += 1;
    }
    (frames, rows.len() * 4, data)
}

/// args: window, L, kernel (a time smoothing Lg; `cw:σ` Choi-Williams; `bj` Born-Jordan), hop
fn wigner_ville(x: &[f64], a: &[String]) -> Matrix {
    let len: usize = num(&a[1]);
    let kernel = match a[2].split_once(':') {
        Some(("cw", sigma)) => Kernel::ChoiWilliams(num(sigma)),
        _ if a[2] == "bj" => Kernel::BornJordan,
        _ => Kernel::Smoothed(num(&a[2])),
    };
    let w = Wvd::cohen(window(&a[0]), len, kernel);
    let seg = w.seg();
    let mut data = Vec::new();
    let mut frames = 0;
    for t in times(x.len(), num(&a[3])) {
        let segment: Vec<f64> = (0..seg)
            .map(|i| {
                let n = t + i as isize - (seg / 2) as isize;
                usize::try_from(n)
                    .ok()
                    .and_then(|n| x.get(n))
                    .copied()
                    .unwrap_or(0.0)
            })
            .collect();
        data.extend(w.column(&segment));
        frames += 1;
    }
    (frames, len, data)
}

fn decomposition(input: &[f64], a: &[String], kind: &str) -> Matrix {
    let stop = match a[0].split_once(':') {
        Some(("fixe", k)) => Stop::Fixed(num(k)),
        Some(("snum", k)) => Stop::SNumber(num(k)),
        _ if a[0] == "rilling" => Stop::RILLING,
        _ => panic!("unknown stop {}", a[0]),
    };
    let e = Emd {
        stop,
        ..Emd::default()
    };
    let modes = match kind {
        "emd" => e.decompose(input),
        _ => {
            let trials: usize = num(&a[1]);
            let n = input.len() / (trials + 1);
            let noises: Vec<Vec<f64>> = input[n..].chunks_exact(n).map(<[f64]>::to_vec).collect();
            if kind == "eemd" {
                e.eemd_with(&input[..n], &noises)
            } else {
                e.ceemdan_with(&input[..n], &noises, num(&a[2]))
            }
        }
    };
    let n = modes.residue.len();
    let rows = modes.imfs.len() + 1;
    (
        rows,
        n,
        modes
            .imfs
            .into_iter()
            .flatten()
            .chain(modes.residue)
            .collect(),
    )
}
