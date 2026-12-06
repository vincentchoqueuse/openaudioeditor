// lib.rs — the w_* C ABI of editor.wasm, and nothing else: thin wrappers that convert pointers and numbers, call
// the Engine (project.rs) and report errors as a negative return with the message in w_last_error(). Loaded with a
// bare WebAssembly.Instance (no glue code): in the engine worker, and under Node by web/test_wasm.mjs.
//
// Conventions: positions and lengths are frames (u32); audio buffers are planar f32 (channel after channel);
// strings come back as a pointer to a NUL-terminated UTF-8 string, valid until the next call returning one;
// byte results (WAV, Ogg, 48 kHz render) are left in a result buffer read through w_result_ptr / w_result_len.

pub mod decode;
pub mod dsp;
pub mod effects;
pub mod encode;
pub mod history;
pub mod json;
pub mod ops;
pub mod peaks;
pub mod project;
pub mod store;
pub mod timeline;

use project::Engine;
use std::cell::RefCell;

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::new());
    static TEXT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ERROR: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OGG: RefCell<Option<encode::ogg::OggOpus>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Engine) -> T) -> T {
    ENGINE.with(|e| f(&mut e.borrow_mut()))
}

fn set_error(msg: &str) {
    ERROR.with(|e| {
        let mut e = e.borrow_mut();
        e.clear();
        e.extend_from_slice(msg.as_bytes());
        e.push(0);
    });
}

/// 0 on success, -1 with the message stored.
fn status(r: Result<(), String>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

fn text(s: String) -> *const u8 {
    TEXT.with(|t| {
        let mut t = t.borrow_mut();
        t.clear();
        t.extend_from_slice(s.as_bytes());
        t.push(0);
        t.as_ptr()
    })
}

fn result(bytes: Vec<u8>) -> i32 {
    let n = bytes.len() as i32;
    RESULT.with(|r| *r.borrow_mut() = bytes);
    n
}

/// # Safety
/// `ptr` must point to `n` valid elements (owned by the caller, typically from w_alloc).
unsafe fn slice<'a, T>(ptr: *const T, n: usize) -> &'a [T] {
    if n == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, n)
    }
}

/// # Safety
/// As `slice`, writable.
unsafe fn slice_mut<'a, T>(ptr: *mut T, n: usize) -> &'a mut [T] {
    if n == 0 {
        &mut []
    } else {
        std::slice::from_raw_parts_mut(ptr, n)
    }
}

fn planar(chans: &[Vec<f32>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(chans.iter().map(|c| c.len() * 4).sum());
    for c in chans {
        for v in c {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

// ---- memory, strings, errors ----

// ---- the ABI's version ----
// Raised whenever an export changes its arguments: the page (wasm-api.js) checks it, so that a editor.wasm older
// than the page says so instead of reading its arguments wrong.

/// The version of the exports.
#[no_mangle]
pub extern "C" fn w_abi() -> u32 {
    ABI
}
/// The version wasm-api.js expects (its `W_ABI`).
pub const ABI: u32 = 5;

// ---- a panic's message ----
// A panic aborts (a wasm trap the page sees as "unreachable code should not be executed", saying nothing of why);
// the hook keeps its message and place first, so the page can read them with w_panic and show them.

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
pub extern "C" fn w_panic() -> *const u8 {
    let mut m = PANIC.lock().unwrap_or_else(|e| e.into_inner());
    if m.is_empty() {
        m.push(0);
    }
    m.as_ptr()
}

#[no_mangle]
pub extern "C" fn w_alloc(bytes: usize) -> *mut u8 {
    keep_panics();
    let mut v = Vec::<u8>::with_capacity(bytes.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `bytes` must come from one w_alloc call.
#[no_mangle]
pub unsafe extern "C" fn w_free(ptr: *mut u8, bytes: usize) {
    if !ptr.is_null() {
        drop(Vec::from_raw_parts(ptr, 0, bytes.max(1)));
    }
}

#[no_mangle]
pub extern "C" fn w_last_error() -> *const u8 {
    ERROR.with(|e| {
        let mut e = e.borrow_mut();
        if e.is_empty() {
            e.push(0);
        }
        e.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn w_result_ptr() -> *const u8 {
    RESULT.with(|r| r.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn w_result_len() -> usize {
    RESULT.with(|r| r.borrow().len())
}

/// Frees the result buffer once it has been copied out.
#[no_mangle]
pub extern "C" fn w_result_free() {
    RESULT.with(|r| *r.borrow_mut() = Vec::new());
}

/// The design of the Filter effect with these `np` parameters at `rate` (JSON, see dsp::design::Design::json), or
/// {"error": why} when its template cannot be met.
///
/// # Safety
/// `params` must point to `np` f32.
#[no_mangle]
pub unsafe extern "C" fn w_filter_design(params: *const f32, np: usize, rate: f64) -> *const u8 {
    let (spec, zero_phase) = dsp::design::Spec::from_params(slice(params, np), rate);
    text(match dsp::design::design(&spec) {
        Ok(d) => d.json(zero_phase),
        Err(e) => {
            let mut j = json::Json::new();
            j.obj_open().key("error").str(&e).obj_close();
            j.finish()
        }
    })
}

/// The catalog of effects (JSON, see effects.rs).
#[no_mangle]
pub extern "C" fn w_catalog() -> *const u8 {
    text(effects::catalog())
}

// ---- sources ----

/// Decodes a WAV file; returns the new source id, or -1.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn w_source_wav(ptr: *const u8, len: usize) -> i32 {
    match decode::wav::decode(slice(ptr, len)) {
        Ok(d) => match with(|e| e.add_source(d.rate, d.chans)) {
            Ok(id) => id as i32,
            Err(m) => {
                set_error(&m);
                -1
            }
        },
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

/// A source from planar f32 audio (`nch * frames` values at `ptr`), copied. Returns its id, or -1.
///
/// # Safety
/// `ptr` must point to `nch * frames` readable f32.
#[no_mangle]
pub unsafe extern "C" fn w_source_pcm(
    rate: u32,
    nch: usize,
    frames: usize,
    ptr: *const f32,
) -> i32 {
    let data = slice(ptr, nch * frames);
    let chans = (0..nch)
        .map(|c| data[c * frames..(c + 1) * frames].to_vec())
        .collect();
    match with(|e| e.add_source(rate, chans)) {
        Ok(id) => id as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn w_source_rate(sid: u32) -> u32 {
    with(|e| e.source(sid).map_or(0, |s| s.rate))
}

#[no_mangle]
pub extern "C" fn w_source_channels(sid: u32) -> u32 {
    with(|e| e.source(sid).map_or(0, |s| s.chans.len() as u32))
}

// ---- kept for the next visit (store.rs) ----

/// The uid of a source (what the page files its audio under), or 0.
#[no_mangle]
pub extern "C" fn w_source_uid(sid: u32) -> u32 {
    with(|e| e.source_uid(sid).unwrap_or(0))
}

/// Gives a source loaded again the uid it was saved under. Returns 0, or -1.
#[no_mangle]
pub extern "C" fn w_source_set_uid(sid: u32, uid: u32) -> i32 {
    match with(|e| e.set_source_uid(sid, uid)) {
        Ok(()) => 0,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

/// Channel `ch` of a source where it lies (its frames as f32, valid until the next call that changes the
/// sources), or null: the page writes it to its storage from there, without a copy.
#[no_mangle]
pub extern "C" fn w_source_ptr(sid: u32, ch: u32) -> *const f32 {
    with(|e| {
        e.source(sid)
            .ok()
            .and_then(|s| s.chans.get(ch as usize))
            .map_or(core::ptr::null(), |c| c.as_ptr())
    })
}

/// Project `pid` written down (store.rs: its sources' table, base, crop and operations) into the result buffer.
/// Returns its length, or -1.
#[no_mangle]
pub extern "C" fn w_project_state(pid: u32) -> i32 {
    match with(|e| e.save(pid)) {
        Ok(bytes) => result(bytes),
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

/// A saved project brought back as a new one; `ids`: the sources of its table, loaded again, in its order.
/// Returns its id, or -1.
///
/// # Safety
/// `state` must hold `len` bytes and `ids` `n` u32.
#[no_mangle]
pub unsafe extern "C" fn w_project_restore(
    state: *const u8,
    len: usize,
    ids: *const u32,
    n: usize,
) -> i32 {
    match with(|e| e.restore(slice(state, len), slice(ids, n))) {
        Ok(pid) => pid as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

// ---- projects ----

#[no_mangle]
pub extern "C" fn w_project_new(rate: u32, nch: u32) -> i32 {
    match with(|e| e.new_project(rate, nch as usize)) {
        Ok(id) => id as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn w_project_close(pid: u32) {
    with(|e| e.close_project(pid));
}

/// Inserts source `sid` at `at`. `kind`: 0 a file, 1 a recording (named so in the recipe).
#[no_mangle]
pub extern "C" fn w_insert(pid: u32, at: usize, sid: u32, kind: u32) -> i32 {
    status(with(|e| {
        e.insert_source(pid, at, sid, if kind == 1 { "recording" } else { "file" })
    }))
}

/// Fills an empty project with source `sid` (opening a file): not an edit, nothing to undo.
#[no_mangle]
pub extern "C" fn w_load(pid: u32, sid: u32) -> i32 {
    status(with(|e| e.load(pid, sid)))
}

#[no_mangle]
pub extern "C" fn w_len(pid: u32) -> usize {
    with(|e| e.len(pid))
}

/// Project info (JSON): length, rate, channels, canUndo, canRedo, edits, segments, ops (the processing list, as in
/// the recipe), clipboard.
#[no_mangle]
pub extern "C" fn w_info(pid: u32) -> *const u8 {
    match with(|e| e.info(pid)) {
        Ok(s) => text(s),
        Err(m) => {
            set_error(&m);
            text("null".into())
        }
    }
}

/// The recipe of the project (JSON).
#[no_mangle]
pub extern "C" fn w_recipe(pid: u32) -> *const u8 {
    match with(|e| e.recipe(pid)) {
        Ok(s) => text(s),
        Err(m) => {
            set_error(&m);
            text("null".into())
        }
    }
}

// ---- reading ----

/// Min/max of `bins` columns of `[a, b)` per channel into `out` (`nch * bins * 2` f32).
///
/// # Safety
/// `out` must hold `channels * bins * 2` f32.
#[no_mangle]
pub unsafe extern "C" fn w_peaks(pid: u32, a: usize, b: usize, bins: usize, out: *mut f32) -> i32 {
    status(with(|e| {
        let n = e.project(pid)?.nch * bins * 2;
        e.peaks(pid, a, b, bins, slice_mut(out, n))
    }))
}

/// Renders `frames` frames from `at` into `out` (planar, `nch * frames` f32). Returns the frames of audio there.
///
/// # Safety
/// `out` must hold `channels * frames` f32.
#[no_mangle]
pub unsafe extern "C" fn w_render(pid: u32, at: usize, frames: usize, out: *mut f32) -> i32 {
    let r = with(|e| {
        let n = e.project(pid)?.nch * frames;
        e.render_into(pid, at, frames, slice_mut(out, n))
    });
    match r {
        Ok(n) => n as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

/// Windows for spectrogram tiles: `cols` windows of `win` frames centred across `[a, b)`, into `out`, of the
/// channels' mean (`which` -1), their side (-2, half the difference of the first two) or channel `which`.
///
/// # Safety
/// `out` must hold `cols * win` f32.
#[no_mangle]
pub unsafe extern "C" fn w_columns(
    pid: u32,
    a: usize,
    b: usize,
    cols: usize,
    win: usize,
    which: i32,
    out: *mut f32,
) -> i32 {
    status(with(|e| {
        e.columns(pid, a, b, cols, win, which, slice_mut(out, cols * win))
    }))
}

// ---- edits ----

#[no_mangle]
pub extern "C" fn w_copy(pid: u32, a: usize, b: usize) -> i32 {
    status(with(|e| e.copy(pid, a, b)))
}

#[no_mangle]
pub extern "C" fn w_cut(pid: u32, a: usize, b: usize) -> i32 {
    status(with(|e| e.cut(pid, a, b)))
}

#[no_mangle]
pub extern "C" fn w_paste(pid: u32, a: usize, b: usize) -> i32 {
    status(with(|e| e.paste(pid, a, b)))
}

#[no_mangle]
pub extern "C" fn w_delete(pid: u32, a: usize, b: usize) -> i32 {
    status(with(|e| e.delete(pid, a, b)))
}

#[no_mangle]
pub extern "C" fn w_trim(pid: u32, a: usize, b: usize) -> i32 {
    status(with(|e| e.trim(pid, a, b)))
}

/// Runs the catalog effect named by the UTF-8 id at `id_ptr` on `[a, b)`, with `np` parameters (table order).
///
/// # Safety
/// `id_ptr` must point to `id_len` bytes and `params` to `np` f32.
#[no_mangle]
pub unsafe extern "C" fn w_effect(
    pid: u32,
    a: usize,
    b: usize,
    id_ptr: *const u8,
    id_len: usize,
    params: *const f32,
    np: usize,
) -> i32 {
    let id = String::from_utf8_lossy(slice(id_ptr, id_len)).into_owned();
    let p = slice(params, np).to_vec();
    status(with(|e| e.effect(pid, a, b, &id, &p)))
}

/// Integrated loudness of `[a, b)` (ITU-R BS.1770-4) in LUFS; −inf for silence, NaN on error.
#[no_mangle]
pub extern "C" fn w_loudness(pid: u32, a: usize, b: usize) -> f64 {
    with(|e| e.loudness(pid, a, b)).unwrap_or_else(|m| {
        set_error(&m);
        f64::NAN
    })
}

/// Changes the effect of operation `k` of the processing list: its range, on (1) / off (0) and its `np`
/// parameters. `checkpoint` 1: undo comes back to before this change (the first of a series); 0: the state is
/// replaced (the next changes of a live preview).
///
/// # Safety
/// `params` must point to `np` f32.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn w_set_effect(
    pid: u32,
    k: usize,
    a: usize,
    b: usize,
    on: u32,
    params: *const f32,
    np: usize,
    checkpoint: u32,
) -> i32 {
    let p = slice(params, np).to_vec();
    status(with(|e| {
        e.set_effect(pid, k, a, b, on != 0, &p, checkpoint != 0)
    }))
}

/// Removes operation `k` of the processing list (the ones after it are done again).
#[no_mangle]
pub extern "C" fn w_remove_op(pid: u32, k: usize) -> i32 {
    status(with(|e| e.remove_op(pid, k)))
}

/// `frames` frames from `at` of one signal made from the channels (`which` as for `w_columns`) into `out`. Returns the
/// frames of audio there.
///
/// # Safety
/// `out` must hold `frames` f32.
#[no_mangle]
pub unsafe extern "C" fn w_signal(
    pid: u32,
    at: usize,
    frames: usize,
    which: i32,
    out: *mut f32,
) -> i32 {
    match with(|e| e.signal(pid, at, at + frames, which)) {
        Ok(x) => {
            let o = slice_mut(out, frames);
            o[..x.len()].copy_from_slice(&x);
            o[x.len()..].fill(0.0);
            x.len() as i32
        }
        Err(m) => status(Err(m)),
    }
}

/// Keeps `[a, b)` of the file as opened (the source's own frames; all of it: no crop); the operations are done again
/// on it. `checkpoint` as for `w_set_effect`.
#[no_mangle]
pub extern "C" fn w_set_crop(pid: u32, a: usize, b: usize, checkpoint: i32) -> i32 {
    status(with(|e| e.set_crop(pid, a, b, checkpoint != 0)))
}

/// What is heard and drawn, to compare: -1 the project as it is, -2 every effect off, else effect operation `which`
/// alone. Measures and exports keep the project's audio; any change ends it.
#[no_mangle]
pub extern "C" fn w_set_monitor(pid: u32, which: i32) -> i32 {
    status(with(|e| e.set_monitor(pid, which)))
}

/// Min/max of the file as opened, frames `[a, b)` of it whatever the crop, as `w_peaks` (`nch * bins * 2` f32):
/// the overview, and the parts the crop leaves out, greyed beside the sound.
///
/// # Safety
/// `out` must hold `channels * bins * 2` f32.
#[no_mangle]
pub unsafe extern "C" fn w_base_peaks(
    pid: u32,
    a: usize,
    b: usize,
    bins: usize,
    out: *mut f32,
) -> i32 {
    status(with(|e| {
        let n = e.project(pid)?.nch * bins * 2;
        e.base_peaks(pid, a, b, bins, slice_mut(out, n))
    }))
}

/// 1 when something was undone, 0 when there was nothing to undo, -1 on error.
#[no_mangle]
pub extern "C" fn w_undo(pid: u32) -> i32 {
    match with(|e| e.undo(pid)) {
        Ok(done) => done as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn w_redo(pid: u32) -> i32 {
    match with(|e| e.redo(pid)) {
        Ok(done) => done as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn w_gc() {
    with(|e| e.gc());
}

// ---- export ----

/// `[a, b)` of project `pid` rendered, resampled to `to` Hz (0: left at the project's rate), with its rate.
fn render_at(pid: u32, a: usize, b: usize, to: u32) -> Result<(Vec<Vec<f32>>, u32), String> {
    with(|e| {
        let rate = e.project(pid)?.rate;
        let chans = e.render(pid, a, b)?;
        Ok(if to == 0 || to == rate {
            (chans, rate)
        } else {
            (
                chans
                    .iter()
                    .map(|c| dsp::resample::channel(c, rate, to))
                    .collect(),
                to,
            )
        })
    })
}

/// WAV of `[a, b)` (`bits`: 16, 24, 32 float) into the result buffer; returns its size, or -1.
#[no_mangle]
pub extern "C" fn w_export_wav(pid: u32, a: usize, b: usize, bits: u32) -> i32 {
    match render_at(pid, a, b, 0) {
        Ok((chans, rate)) => result(encode::wav::encode(&chans, rate, bits)),
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

/// `[a, b)` of project `pid` rendered (its effects included) and resampled to `to` Hz, as a new source; returns its
/// id, or -1. The page opens it as a new sound (`w_project_new` at `to`, then `w_load`).
#[no_mangle]
pub extern "C" fn w_resampled(pid: u32, a: usize, b: usize, to: u32) -> i32 {
    if !(1000..=768_000).contains(&to) {
        set_error("a sample rate between 1 000 and 768 000 Hz");
        return -1;
    }
    match render_at(pid, a, b, to).and_then(|(chans, rate)| with(|e| e.add_source(rate, chans))) {
        Ok(sid) => sid as i32,
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

/// `[a, b)` resampled to 48 kHz (for Opus), planar f32 in the result buffer; returns the frames, or -1.
#[no_mangle]
pub extern "C" fn w_render48k(pid: u32, a: usize, b: usize) -> i32 {
    match render_at(pid, a, b, 48000) {
        Ok((chans, _)) => {
            let frames = chans.first().map_or(0, |c| c.len()) as i32;
            result(planar(&chans));
            frames
        }
        Err(m) => {
            set_error(&m);
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn w_ogg_begin(channels: u32, input_rate: u32, preskip: u32) {
    OGG.with(|o| {
        *o.borrow_mut() = Some(encode::ogg::OggOpus::new(
            channels as u8,
            input_rate,
            preskip as u16,
        ))
    });
}

/// # Safety
/// `ptr` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn w_ogg_packet(ptr: *const u8, len: usize, samples48: u32) -> i32 {
    let data = slice(ptr, len);
    OGG.with(|o| match o.borrow_mut().as_mut() {
        Some(m) => {
            m.packet(data, samples48);
            0
        }
        None => {
            set_error("w_ogg_begin was not called");
            -1
        }
    })
}

/// Ends the Ogg stream (`total48`: true length at 48 kHz); the file goes to the result buffer. Returns its size.
#[no_mangle]
pub extern "C" fn w_ogg_finish(total48: f64) -> i32 {
    match OGG.with(|o| o.borrow_mut().take()) {
        Some(m) => result(m.finish(total48 as u64)),
        None => {
            set_error("w_ogg_begin was not called");
            -1
        }
    }
}
