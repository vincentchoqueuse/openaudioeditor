// lib.rs — the a_* C ABI of analysis.wasm: the time-frequency views of the editor, computed by the tfr library
// (spectrogram, reassignment, synchrosqueezing of the STFT and of the CWT, scalogram, the Cohen class), their cost estimated beforehand (a_cost), the Welch spectrum, and the empirical
// modes with their Hilbert-Huang spectrum (modes.rs), and the instantaneous amplitude and frequency (inst.rs). Lazy-loaded by the engine worker the first time a view needs
// it; the worker copies in the audio windows cut by editor.wasm's w_columns and reads back levels. Negative return
// = error.

pub mod beat;
pub mod inst;
pub mod modes;
pub mod notes;
pub mod pitch;
pub mod spectrum;
pub mod subspace;

use tfr::cost::estimate;
use tfr::cwt::Wavelet;
use tfr::grid::{FreqAxis, Grid, Scale};
use tfr::tile::{render, Method, Spec};
use tfr::window::Window;

// ---- the ABI's version ----
// Raised whenever an export changes its arguments: the page (wasm-api.js) checks it, so that a analysis.wasm older
// than the page says so instead of reading its arguments wrong.

/// The version of the exports.
#[no_mangle]
pub extern "C" fn a_abi() -> u32 {
    ABI
}
/// The version wasm-api.js expects (its `A_ABI`).
pub const ABI: u32 = 8;

// ---- a panic's message ----
// A panic aborts (a wasm trap the page sees as "unreachable code should not be executed", saying nothing of why);
// the hook keeps its message and place first, so the page can read them with a_panic and show them.

static PANIC: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

fn keep_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            if let Ok(mut m) = PANIC.lock() {
                *m = info.to_string().into_bytes();
                m.push(0);
            }
        }))
    });
}

// running out of memory aborts without a panic: the allocator notes it first (wasm memory stops at 4 GB)
#[cfg(target_arch = "wasm32")]
struct Noting;

#[cfg(target_arch = "wasm32")]
fn out_of_memory(bytes: usize) {
    if let Ok(mut m) = PANIC.try_lock() {
        m.clear();
        m.extend_from_slice(
            format!(
                "out of memory ({} MB asked): a shorter selection, or lighter settings",
                bytes >> 20
            )
            .as_bytes(),
        );
        m.push(0);
    }
}

#[cfg(target_arch = "wasm32")]
unsafe impl std::alloc::GlobalAlloc for Noting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        let p = std::alloc::System.alloc(l);
        if p.is_null() {
            out_of_memory(l.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: std::alloc::Layout) -> *mut u8 {
        let p = std::alloc::System.alloc_zeroed(l);
        if p.is_null() {
            out_of_memory(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        std::alloc::System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, size: usize) -> *mut u8 {
        let q = std::alloc::System.realloc(p, l, size);
        if q.is_null() {
            out_of_memory(size);
        }
        q
    }
}

#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOC: Noting = Noting;

/// The last panic's message and place, NUL-terminated (empty if none).
#[no_mangle]
pub extern "C" fn a_panic() -> *const u8 {
    let mut m = PANIC.lock().unwrap_or_else(|e| e.into_inner());
    if m.is_empty() {
        m.push(0);
    }
    m.as_ptr()
}

#[no_mangle]
pub extern "C" fn a_alloc(bytes: usize) -> *mut u8 {
    keep_panics();
    let mut v = Vec::<u8>::with_capacity(bytes.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `bytes` must come from one a_alloc call.
#[no_mangle]
pub unsafe extern "C" fn a_free(ptr: *mut u8, bytes: usize) {
    if !ptr.is_null() {
        drop(Vec::from_raw_parts(ptr, 0, bytes.max(1)));
    }
}

/// Window codes: 0 Hann, 1 Hamming, 2 Blackman-Harris, 3 rectangular, 4 Gaussian (α = 6).
pub fn window(code: u32) -> Window {
    match code {
        1 => Window::Hamming,
        2 => Window::BlackmanHarris,
        3 => Window::Rect,
        4 => Window::Gaussian { alpha: 6.0 },
        _ => Window::Hann,
    }
}

/// The centre (sample) of column c of [t0, t1) split in `cols`: the same as editor.wasm's w_columns.
pub fn centre(t0: f64, t1: f64, cols: usize, c: usize) -> f64 {
    (t0 + (c as f64 + 0.5) * (t1 - t0) / cols as f64).floor()
}

/// The method of a code, with its parameter `p`: 0 spectrogram, 1 reassigned, 3 synchrosqueezed STFT, 4 scalogram and 5 synchrosqueezed CWT (p: the wavelet, [`Wavelet::unpack`]), 6 pseudo Wigner-Ville,
/// 7 smoothed pseudo Wigner-Ville (p = time smoothing, samples), 9 MUSIC pseudospectrum, 10 root-MUSIC lines,
/// 11 ESPRIT lines (p = m + 256 × order code, see [`subspace::order`]), 13 Choi-Williams (p = σ; 0: 1), 14
/// Born-Jordan. Unknown codes: the spectrogram.
pub fn method(code: u32, p: f64) -> Method {
    match code {
        1 => Method::Reassigned,
        3 => Method::Synchrosqueezed,
        4 => Method::Scalogram {
            wavelet: Wavelet::unpack(p),
        },
        5 => Method::SynchrosqueezedCwt {
            wavelet: Wavelet::unpack(p),
        },
        6 => Method::PseudoWignerVille,
        7 => Method::SmoothedPseudoWignerVille {
            smooth: p.max(2.0) as usize,
        },
        9..=11 => {
            let (m, order) = subspace::unpack(p);
            match code {
                9 => Method::Music { m, order },
                10 => Method::RootMusic { m, order },
                _ => Method::Esprit { m, order },
            }
        }
        13 => Method::ChoiWilliams {
            sigma: if p > 0.0 { p } else { 1.0 },
        },
        14 => Method::BornJordan,
        _ => Method::Spectrogram,
    }
}

/// A tile's spec from its codes; a window that does not suit reassignment (Hamming, rectangular) is replaced by
/// Hann for the methods that reassign.
pub fn spec(method_code: u32, p: f64, len: usize, window_code: u32) -> Spec {
    let method = method(method_code, p);
    let mut window = window(window_code);
    if method.reassigns() && !window.suits_reassignment() {
        window = Window::Hann;
    }
    Spec {
        method,
        window,
        len,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn grid(
    t0: f64,
    t1: f64,
    cols: usize,
    rows: usize,
    rate: f64,
    fmin: f64,
    fmax: f64,
    scale: u32,
    len: usize,
) -> Grid {
    let scale = match scale {
        0 => Scale::Linear,
        2 => Scale::Mel,
        _ => Scale::Log,
    };
    let fmax = fmax.min(rate / 2.0);
    let fmin = if scale == Scale::Log {
        fmin.max(rate / len as f64)
    } else {
        fmin.max(0.0)
    }
    .min(fmax * 0.5);
    Grid {
        t0,
        t1,
        cols,
        rows,
        rate,
        axis: FreqAxis { scale, fmin, fmax },
    }
}

fn valid(len: usize) -> bool {
    len.is_power_of_two() && (64..=65536).contains(&len)
}

/// Samples each column's segment must hold for this method (the worker cuts them with w_columns), or 0.
/// The reach R of the wavelet packed in `p` ([`Wavelet::unpack`]): at ω_f it holds within ±R / ω_f samples, so the
/// lowest frequency a frame of N samples analyses is 2R / N (rad / sample).
#[no_mangle]
pub extern "C" fn a_wavelet_reach(p: f64) -> f64 {
    Wavelet::unpack(p).reach()
}

#[no_mangle]
pub extern "C" fn a_segment(method: u32, p: f64, len: usize) -> usize {
    if !valid(len) {
        return 0;
    }
    spec(method, p, len, 0).segment_len()
}

/// The pre-diagnosis: estimated operations of a_tile with these settings (tfr::cost), or -1.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn a_cost(
    method: u32,
    p: f64,
    len: usize,
    cols: usize,
    rows: usize,
    rate: f64,
    fmin: f64,
    fmax: f64,
    scale: u32,
) -> f64 {
    if !valid(len) || cols == 0 || rows == 0 {
        return -1.0;
    }
    estimate(
        &spec(method, p, len, 0),
        &grid(0.0, 1.0, cols, rows, rate, fmin, fmax, scale, len),
    )
}

/// A time-frequency tile: `cols` segments of a_segment(method, p, len) samples at `frames` (centred on the columns
/// of [t0, t1), as w_columns cuts them) → `height * cols` levels at `out` (0..255 between floor_db and top_db;
/// row 0 = top). `scale`: 0 linear, 1 log, 2 mel. `window`: see `window()`. `method` and `p`: see
/// `method()` (μ, ω0 or the Wigner-Ville time smoothing). `len`: the analysis length (window,
/// CWT frame or lag window). Returns 0, or -1 when `len` is not a power of two in 64 … 65536.
///
/// A part of a tile, so several workers can share one: with `total` > 0, [t0, t1) is the range of a tile of `total`
/// columns and `frames` holds its columns `c0 … c0 + cols` only; the levels are those the whole tile has there
/// (a reassigned view moves energy across columns: its caller adds the columns a window reaches on each side and
/// drops them afterwards). `total` = 0: the whole tile.
///
/// # Safety
/// `frames` must hold `cols * a_segment(method, p, len)` f32 and `out` `height * cols` bytes.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_tile(
    frames: *const f32,
    cols: usize,
    len: usize,
    t0: f64,
    t1: f64,
    rate: f64,
    height: usize,
    fmin: f64,
    fmax: f64,
    scale: u32,
    floor_db: f32,
    top_db: f32,
    window_code: u32,
    method: u32,
    p: f64,
    c0: usize,
    total: usize,
    out: *mut u8,
) -> i32 {
    if !valid(len) || cols == 0 || height == 0 || t1 <= t0 || (total > 0 && c0 + cols > total) {
        return -1;
    }
    let (c0, total) = if total == 0 { (0, cols) } else { (c0, total) };
    let spec = spec(method, p, len, window_code);
    let seg = spec.segment_len();
    let x: Vec<f64> = std::slice::from_raw_parts(frames, cols * seg)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let o = std::slice::from_raw_parts_mut(out, cols * height);
    // the part's own grid: the times of its first and last column edges in the whole tile; its centres are the
    // whole tile's, to the sample
    let edge = |c: usize| {
        if c == total {
            t1
        } else {
            t0 + c as f64 * (t1 - t0) / total as f64
        }
    };
    let grid = grid(
        edge(c0),
        edge(c0 + cols),
        cols,
        height,
        rate,
        fmin,
        fmax,
        scale,
        len,
    );
    let centres: Vec<f64> = (c0..c0 + cols).map(|c| centre(t0, t1, total, c)).collect();
    let energy = render(&x, &centres, &grid, &spec);
    levels(&energy, floor_db, top_db, o);
    0
}

/// Energies → display levels 0..255 between floor_db and top_db.
pub(crate) fn levels(energy: &[f64], floor_db: f32, top_db: f32, out: &mut [u8]) {
    let range = (top_db - floor_db).max(1.0);
    for (dst, e) in out.iter_mut().zip(energy) {
        let db = 10.0 * (e + 1e-20).log10() as f32;
        *dst = ((db - floor_db) / range * 255.0).clamp(0.0, 255.0) as u8;
    }
}

/// Welch spectrum of `len` samples with frames of `n` (power of two) → n/2 + 1 dBFS values at `out`.
///
/// # Safety
/// `x` must hold `len` f32 and `out` n/2 + 1 f32.
#[no_mangle]
pub unsafe extern "C" fn a_spectrum(
    x: *const f32,
    len: usize,
    n: usize,
    hop: usize,
    window_code: u32,
    out: *mut f32,
) -> i32 {
    if !n.is_power_of_two() || !(64..=65536).contains(&n) || hop == 0 || hop > n {
        return -1;
    }
    let xs: Vec<f64> = std::slice::from_raw_parts(x, len)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let s = spectrum::welch(&xs, n, hop, window(window_code));
    std::slice::from_raw_parts_mut(out, n / 2 + 1).copy_from_slice(&s);
    spectrum::frames(len, n, hop) as i32
}

/// The real cepstrum of x (`len` f32) from its Welch spectrum (as [`a_spectrum`]): n/2 + 1 f32 in `out`, q = 0 … n/2
/// samples of quefrency. Returns the number of frames averaged, or −1.
///
/// # Safety
/// `x` holds `len` f32, `out` n/2 + 1.
#[no_mangle]
pub unsafe extern "C" fn a_cepstrum(
    x: *const f32,
    len: usize,
    n: usize,
    hop: usize,
    window_code: u32,
    out: *mut f32,
) -> i32 {
    if !n.is_power_of_two() || !(64..=65536).contains(&n) || hop == 0 || hop > n {
        return -1;
    }
    let xs: Vec<f64> = std::slice::from_raw_parts(x, len)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let c = spectrum::cepstrum(&spectrum::welch(&xs, n, hop, window(window_code)), n);
    std::slice::from_raw_parts_mut(out, n / 2 + 1).copy_from_slice(&c);
    spectrum::frames(len, n, hop) as i32
}

/// The high-resolution analysis of x (`len` f32) for the Spectrum view (subspace::analyse), band by band, each
/// decimated by `d`: `pseudo` gets `points` f32 (dB), `lines` up to `cap` × 4 f32, `out` 4 u32: twice the lines of
/// the model, the start and the length of the stretch they are fitted on, the decimation used. Returns the number
/// of lines written, or −1.
///
/// # Safety
/// The pointers must hold what is said.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn a_subspace(
    x: *const f32,
    len: usize,
    m: usize,
    order_code: u32,
    esprit: u32,
    d: usize,
    w0: f64,
    pseudo: *mut f32,
    points: usize,
    lines: *mut f32,
    cap: usize,
    out: *mut u32,
) -> i32 {
    if len < 8 || !(w0 > 0.0 && w0 < std::f64::consts::PI) {
        return -1;
    }
    let xs: Vec<f64> = std::slice::from_raw_parts(x, len)
        .iter()
        .map(|&v| v as f64)
        .collect();
    let ps = std::slice::from_raw_parts_mut(pseudo, points);
    let ls = std::slice::from_raw_parts_mut(lines, cap * 4);
    let ask = subspace::Ask {
        m,
        order: order_code,
        esprit: esprit != 0,
        d,
        w0,
    };
    let f = subspace::analyse(&xs, ask, ps, ls);
    std::slice::from_raw_parts_mut(out, 4).copy_from_slice(&[
        f.r as u32,
        f.start as u32,
        f.len as u32,
        f.d as u32,
    ]);
    f.lines as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_through_the_abi() {
        // a chirp over 1 s at 48 kHz, cut as w_columns would, through every method
        let n = 48000;
        let x = tfr::signals::fmlin(n, 0.01, 0.3, 0.9);
        let (cols, win, h) = (24, 1024, 96);
        let mut frames = vec![0f32; cols * win];
        for c in 0..cols {
            let t = centre(0.0, n as f64, cols, c) as isize;
            for j in 0..win {
                let i = t + j as isize - (win / 2) as isize;
                frames[c * win + j] = if i >= 0 && (i as usize) < n {
                    x[i as usize] as f32
                } else {
                    0.0
                };
            }
        }
        for method in 0..4 {
            let mut out = vec![0u8; cols * h];
            let r = unsafe {
                a_tile(
                    frames.as_ptr(),
                    cols,
                    win,
                    0.0,
                    n as f64,
                    48000.0,
                    h,
                    20.0,
                    24000.0,
                    1,
                    -100.0,
                    0.0,
                    0,
                    method,
                    0.5,
                    0,
                    0,
                    out.as_mut_ptr(),
                )
            };
            assert_eq!(r, 0);
            // the loudest row moves up from left to right
            let loudest: Vec<usize> = (0..cols)
                .map(|c| (0..h).max_by_key(|&y| out[y * cols + c]).unwrap())
                .collect();
            assert!(
                loudest.windows(2).all(|w| w[1] <= w[0] + 1),
                "method {method}: rows {loudest:?}"
            );
            assert!(
                loudest[1] > loudest[cols - 2] + 10,
                "method {method}: rows {loudest:?}"
            );
        }
    }

    /// A tile computed in parts (as the page's workers share it) is the whole tile: column for column for the
    /// methods whose columns are independent; for the reassigned one too, once each part is given the columns a
    /// window reaches on each side (512 samples: 3 columns here).
    #[test]
    fn a_tile_in_parts_is_the_whole_tile() {
        let n = 48000;
        let x: Vec<f64> = tfr::signals::fmlin(n, 0.01, 0.3, 0.9)
            .iter()
            .zip(tfr::signals::fmlin(n, 0.4, 0.1, 0.5))
            .map(|(a, b)| a + b)
            .collect();
        let (cols, len, h, halo) = (96usize, 1024usize, 64usize, 3usize);
        for (method, p) in [
            (0u32, 0.0),
            (1, 0.0),
            (3, 0.0),
            (4, 6.0),
            (6, 0.0),
            (7, 64.0),
        ] {
            let seg = a_segment(method, p, len);
            let mut frames = vec![0f32; cols * seg];
            for c in 0..cols {
                let t = centre(0.0, n as f64, cols, c) as isize;
                for j in 0..seg {
                    let i = t + j as isize - (seg / 2) as isize;
                    if i >= 0 && (i as usize) < n {
                        frames[c * seg + j] = x[i as usize] as f32;
                    }
                }
            }
            let tile = |c0: usize, k: usize, total: usize| {
                let mut out = vec![0u8; k * h];
                let r = unsafe {
                    a_tile(
                        frames[c0 * seg..].as_ptr(),
                        k,
                        len,
                        0.0,
                        n as f64,
                        48000.0,
                        h,
                        20.0,
                        24000.0,
                        1,
                        -100.0,
                        0.0,
                        0,
                        method,
                        p,
                        c0,
                        total,
                        out.as_mut_ptr(),
                    )
                };
                assert_eq!(r, 0);
                out
            };
            let whole = tile(0, cols, 0);
            assert!(whole.iter().any(|&v| v > 100), "method {method}: empty");
            let margin = if method == 1 { halo } else { 0 };
            for c0 in (0..cols).step_by(32) {
                let (e0, e1) = (c0.saturating_sub(margin), (c0 + 32 + margin).min(cols));
                let part = tile(e0, e1 - e0, cols);
                for y in 0..h {
                    for c in c0..c0 + 32 {
                        assert_eq!(
                            part[y * (e1 - e0) + c - e0],
                            whole[y * cols + c],
                            "method {method}, row {y}, column {c}"
                        );
                    }
                }
            }
        }
    }
}
