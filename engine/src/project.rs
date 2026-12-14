// project.rs — the engine's state: a pool of immutable sources (with their peak pyramids), the open projects and the
// clipboard. A project is its base (the file as opened) and the list of operations applied to it (ops.rs): its
// timeline is the base with every operation done in order. A new operation is done on the current timeline
// (`commit`); changing, switching off or removing one does them all again from the base (`replay`), effects reusing
// their output when their input has not changed. Every change snapshots the state for undo.

use crate::effects;
use crate::history::{History, State};
use crate::json::Json;
use crate::ops::{Kind, Op, Rendered};
use crate::peaks::Pyramid;
use crate::timeline::{Segment, Timeline};

/// [`Engine::columns`]: the mean of the channels.
pub const MIX: i32 = -1;
/// [`Engine::columns`]: half the difference of the first two channels (the side of a mid/side pair).
pub const SIDE: i32 = -2;

pub struct Source {
    pub rate: u32,
    pub chans: Vec<Vec<f32>>,
    pub peaks: Vec<Pyramid>,
    /// Its number for the life of the engine (ids are reused once a source is freed): what the page files its
    /// audio under (store.rs). Given by `Engine::add_source`.
    pub uid: u32,
}

impl Source {
    pub fn new(rate: u32, chans: Vec<Vec<f32>>) -> Self {
        let peaks = chans.iter().map(|c| Pyramid::build(c)).collect();
        Source {
            rate,
            chans,
            peaks,
            uid: 0,
        }
    }
    pub fn frames(&self) -> usize {
        self.chans.first().map_or(0, |c| c.len())
    }
}

pub struct Project {
    pub rate: u32,
    pub nch: usize,
    /// The audio as opened; the operations apply to its crop (`state.crop`).
    pub base: Timeline,
    pub state: State,
    pub hist: History,
    /// What is heard and drawn instead of the timeline while comparing (`set_monitor`): the sound with no effect,
    /// or with one effect alone. Dropped by any change.
    pub monitor: Option<Timeline>,
}

impl Project {
    /// The timeline heard and drawn: the monitor's while comparing, else the project's. Exports and measures always
    /// read the project's.
    fn heard(&self) -> &Timeline {
        self.monitor.as_ref().unwrap_or(&self.state.tl)
    }
}

/// [`Engine::set_monitor`]: hear the project as it is.
pub const AS_IS: i32 = -1;
/// [`Engine::set_monitor`]: hear the project with every effect off.
pub const NO_EFFECTS: i32 = -2;

pub struct Clip {
    pub rate: u32,
    pub nch: usize,
    pub segs: Vec<Segment>,
}

#[derive(Default)]
pub struct Engine {
    pub sources: Vec<Option<Source>>,
    pub projects: Vec<Option<Project>>,
    pub clip: Option<Clip>,
    /// The last uid given to a source.
    pub next_uid: u32,
}

pub type Res<T> = Result<T, String>;

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    // ---- sources ----

    pub fn add_source(&mut self, rate: u32, chans: Vec<Vec<f32>>) -> Res<u32> {
        if chans.is_empty() || rate == 0 {
            return Err("empty audio".into());
        }
        let n = chans[0].len();
        if chans.iter().any(|c| c.len() != n) {
            return Err("channels of different lengths".into());
        }
        let mut src = Source::new(rate, chans);
        self.next_uid += 1;
        src.uid = self.next_uid;
        if let Some(i) = self.sources.iter().position(|s| s.is_none()) {
            self.sources[i] = Some(src);
            Ok(i as u32)
        } else {
            self.sources.push(Some(src));
            Ok((self.sources.len() - 1) as u32)
        }
    }

    pub fn source(&self, id: u32) -> Res<&Source> {
        self.sources
            .get(id as usize)
            .and_then(|s| s.as_ref())
            .ok_or_else(|| format!("no source {id}"))
    }

    // ---- projects ----

    pub fn new_project(&mut self, rate: u32, nch: usize) -> Res<u32> {
        if rate == 0 || nch == 0 || nch > 32 {
            return Err("bad sample rate or channel count".into());
        }
        let p = Project {
            rate,
            nch,
            base: Timeline::default(),
            state: State::default(),
            hist: History::default(),
            monitor: None,
        };
        if let Some(i) = self.projects.iter().position(|s| s.is_none()) {
            self.projects[i] = Some(p);
            Ok(i as u32)
        } else {
            self.projects.push(Some(p));
            Ok((self.projects.len() - 1) as u32)
        }
    }

    pub fn close_project(&mut self, pid: u32) {
        if let Some(p) = self.projects.get_mut(pid as usize) {
            *p = None;
        }
        self.gc();
    }

    pub fn project(&self, pid: u32) -> Res<&Project> {
        self.projects
            .get(pid as usize)
            .and_then(|p| p.as_ref())
            .ok_or_else(|| format!("no project {pid}"))
    }

    pub(crate) fn project_mut(&mut self, pid: u32) -> Res<&mut Project> {
        self.projects
            .get_mut(pid as usize)
            .and_then(|p| p.as_mut())
            .ok_or_else(|| format!("no project {pid}"))
    }

    pub fn len(&self, pid: u32) -> usize {
        self.project(pid).map_or(0, |p| p.state.tl.len())
    }

    // ---- rendering ----

    /// Planar audio of `segs`, mapped to `nch` channels (mono spread, multichannel averaged to mono, else by index).
    fn render_segs(&self, segs: &[Segment], nch: usize, out: &mut [Vec<f32>], offset: usize) {
        let mut pos = offset;
        for s in segs {
            if let Ok(src) = self.source(s.src) {
                let sn = src.chans.len();
                for (c, o) in out.iter_mut().enumerate().take(nch) {
                    let dst = &mut o[pos..pos + s.len];
                    if sn == nch || sn > 1 && nch > 1 {
                        dst.copy_from_slice(&src.chans[c % sn][s.start..s.start + s.len]);
                    } else if sn == 1 {
                        dst.copy_from_slice(&src.chans[0][s.start..s.start + s.len]);
                    } else {
                        // to mono: the mean of every channel
                        dst.fill(0.0);
                        for ch in &src.chans {
                            for (d, v) in dst.iter_mut().zip(&ch[s.start..s.start + s.len]) {
                                *d += v / sn as f32;
                            }
                        }
                    }
                }
            }
            pos += s.len;
        }
    }

    /// Renders `[a, b)` of a project (clamped) as planar channels.
    pub fn render(&self, pid: u32, a: usize, b: usize) -> Res<Vec<Vec<f32>>> {
        let p = self.project(pid)?;
        let n = p.state.tl.len();
        let (a, b) = (a.min(n), b.min(n).max(a.min(n)));
        let segs = p.state.tl.slice(a, b);
        let mut out = vec![vec![0.0f32; b - a]; p.nch];
        self.render_segs(&segs, p.nch, &mut out, 0);
        Ok(out)
    }

    /// Integrated loudness of `[a, b)` (ITU-R BS.1770-4), LUFS; −inf for silence.
    pub fn loudness(&self, pid: u32, a: usize, b: usize) -> Res<f64> {
        let rate = self.project(pid)?.rate;
        Ok(crate::dsp::loudness::integrated(
            &self.render(pid, a, b)?,
            rate as f32,
        ))
    }

    /// Renders `frames` frames from `at` into `out` (planar, `nch * frames`), zero past the end. Returns the frames
    /// of audio actually there.
    pub fn render_into(&self, pid: u32, at: usize, frames: usize, out: &mut [f32]) -> Res<usize> {
        let p = self.project(pid)?;
        let tl = p.heard();
        let n = tl.len();
        let b = (at + frames).min(n);
        let got = b.saturating_sub(at);
        let mut chans = vec![vec![0.0f32; frames]; p.nch];
        if got > 0 {
            self.render_segs(&tl.slice(at, b), p.nch, &mut chans, 0);
        }
        for (c, ch) in chans.iter().enumerate() {
            out[c * frames..(c + 1) * frames].copy_from_slice(ch);
        }
        Ok(got)
    }

    /// Windows of `win` frames centred on `cols` evenly spaced points of `[a, b)` (for spectrogram tiles),
    /// written one after the other into `out` (`cols * win`), of one signal made from the channels: `which`
    /// [`MIX`] their mean, [`SIDE`] half the difference of the first two (what is not in the centre), else that
    /// channel (the last one past the end).
    #[allow(clippy::too_many_arguments)]
    pub fn columns(
        &self,
        pid: u32,
        a: usize,
        b: usize,
        cols: usize,
        win: usize,
        which: i32,
        out: &mut [f32],
    ) -> Res<()> {
        let p = self.project(pid)?;
        let n = p.state.tl.len();
        let span = b.saturating_sub(a) as f64;
        for i in 0..cols {
            let centre = a as f64 + (i as f64 + 0.5) * span / cols as f64;
            let start = centre as i64 - (win / 2) as i64;
            let dst = &mut out[i * win..(i + 1) * win];
            dst.fill(0.0);
            let lo = start.max(0) as usize;
            let hi = ((start + win as i64).max(0) as usize).min(n);
            if lo >= hi {
                continue;
            }
            let off = (lo as i64 - start) as usize;
            self.signal_into(pid, lo, hi, which, &mut dst[off..off + (hi - lo)])?;
        }
        Ok(())
    }

    /// `[a, b)` (clamped) of one signal made from the channels, as for `columns`: their mean, their side or one.
    pub fn signal(&self, pid: u32, a: usize, b: usize, which: i32) -> Res<Vec<f32>> {
        let n = self.len(pid);
        let (a, b) = (a.min(n), b.min(n).max(a.min(n)));
        let mut out = vec![0.0; b - a];
        self.signal_into(pid, a, b, which, &mut out)?;
        Ok(out)
    }

    /// Writes `[a, b)` (inside the timeline) of the signal `which` into `dst` (`b - a` frames, zeroed).
    fn signal_into(&self, pid: u32, a: usize, b: usize, which: i32, dst: &mut [f32]) -> Res<()> {
        let p = self.project(pid)?;
        let mut chans = vec![vec![0.0f32; b - a]; p.nch];
        self.render_segs(&p.heard().slice(a, b), p.nch, &mut chans, 0);
        match which {
            MIX => {
                for ch in &chans {
                    for (d, v) in dst.iter_mut().zip(ch) {
                        *d += v / p.nch as f32;
                    }
                }
            }
            SIDE if p.nch >= 2 => {
                for ((d, l), r) in dst.iter_mut().zip(&chans[0]).zip(&chans[1]) {
                    *d = 0.5 * (l - r);
                }
            }
            SIDE => {} // mono: nothing off centre
            k => dst.copy_from_slice(&chans[(k.max(0) as usize).min(p.nch - 1)]),
        }
        Ok(())
    }

    /// Min/max per column of `[a, b)` split into `bins` columns, for every channel:
    /// `out[(ch * bins + i) * 2]` = min, `+ 1` = max.
    pub fn peaks(&self, pid: u32, a: usize, b: usize, bins: usize, out: &mut [f32]) -> Res<()> {
        let p = self.project(pid)?;
        self.peaks_of(p.heard(), p.nch, a, b, bins, out);
        Ok(())
    }

    fn peaks_of(
        &self,
        tl: &Timeline,
        nch: usize,
        a: usize,
        b: usize,
        bins: usize,
        out: &mut [f32],
    ) {
        let span = b.saturating_sub(a) as f64;
        for i in 0..bins {
            let c0 = a + (i as f64 * span / bins as f64) as usize;
            let c1 = (a + ((i + 1) as f64 * span / bins as f64) as usize).max(c0 + 1);
            let mut acc = vec![(f32::INFINITY, f32::NEG_INFINITY); nch];
            tl.for_each(c0, c1, |sid, s0, len, _| {
                if let Ok(src) = self.source(sid) {
                    let sn = src.chans.len();
                    for (c, m) in acc.iter_mut().enumerate() {
                        let sc = if sn == nch || sn > 1 { c % sn } else { 0 };
                        let (lo, hi) = src.peaks[sc].minmax(&src.chans[sc], s0, s0 + len);
                        m.0 = m.0.min(lo);
                        m.1 = m.1.max(hi);
                    }
                }
            });
            for (c, (lo, hi)) in acc.iter().enumerate() {
                let o = (c * bins + i) * 2;
                let empty = !lo.is_finite();
                out[o] = if empty { 0.0 } else { *lo };
                out[o + 1] = if empty { 0.0 } else { *hi };
            }
        }
    }

    // ---- operations ----

    /// Does `op` on `tl` (positions clamped to it). An effect renders its input into a new source, unless it was
    /// rendered from the same input before.
    fn apply(&mut self, pid: u32, tl: &mut Timeline, op: &mut Op) -> Res<()> {
        let n = tl.len();
        if let Kind::Effect { whole: true, .. } = op.kind {
            (op.a, op.b) = (0, n);
        }
        let (a, b) = (op.a.min(n), op.b.min(n).max(op.a.min(n)));
        match &mut op.kind {
            Kind::Delete | Kind::Cut => tl.delete(a, b),
            Kind::Trim => {
                tl.delete(b, n);
                tl.delete(0, a);
            }
            Kind::Paste(segs) => tl.replace(a, b, segs),
            Kind::Insert { segs, .. } => tl.insert(a, segs),
            Kind::Effect {
                index,
                params,
                on,
                cache,
                ..
            } => {
                if !*on || a >= b {
                    return Ok(());
                }
                let input = tl.slice(a, b);
                let (rate, nch) = {
                    let p = self.project(pid)?;
                    (p.rate, p.nch)
                };
                // what else the effect reads: the denoiser's noise sample, from the sound before it
                let extra: Vec<Vec<Segment>> = effects::noise_regions(*index, params, rate)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(ra, rb)| (ra.min(n), rb.min(n)))
                    .filter(|(ra, rb)| rb > ra)
                    .map(|(ra, rb)| tl.slice(ra, rb))
                    .collect();
                let out = match cache.take() {
                    Some(r) if r.input == input && r.params == *params && r.extra == extra => r,
                    _ => {
                        let mut chans = vec![vec![0.0f32; b - a]; nch];
                        self.render_segs(&input, nch, &mut chans, 0);
                        let sample: Vec<Vec<Vec<f32>>> = extra
                            .iter()
                            .map(|segs| {
                                let len: usize = segs.iter().map(|s| s.len).sum();
                                let mut c = vec![vec![0.0f32; len]; nch];
                                self.render_segs(segs, nch, &mut c, 0);
                                c
                            })
                            .collect();
                        let ctx = effects::Context {
                            sample: (!sample.is_empty()).then_some(&sample[..]),
                            offset: a,
                        };
                        effects::apply_with(*index, &mut chans, params, rate, ctx);
                        let len = chans[0].len();
                        Rendered {
                            extra,
                            input,
                            params: params.clone(),
                            src: self.add_source(rate, chans)?,
                            len,
                        }
                    }
                };
                tl.replace(
                    a,
                    b,
                    &[Segment {
                        src: out.src,
                        start: 0,
                        len: out.len,
                    }],
                );
                *cache = Some(out);
            }
        }
        Ok(())
    }

    /// A new operation, done on the current timeline.
    fn commit(&mut self, pid: u32, mut op: Op) -> Res<()> {
        let mut tl = self.project(pid)?.state.tl.clone();
        self.apply(pid, &mut tl, &mut op)?;
        let p = self.project_mut(pid)?;
        p.hist.push(&p.state);
        p.state.tl = tl;
        p.state.ops.push(op);
        p.monitor = None;
        Ok(())
    }

    /// The part of the base kept by `crop`, where the operations start from.
    fn cropped(&self, pid: u32, crop: Option<(usize, usize)>) -> Res<Timeline> {
        let base = &self.project(pid)?.base;
        Ok(match crop {
            None => base.clone(),
            Some((a, b)) => {
                let mut tl = Timeline::default();
                tl.insert(0, &base.slice(a, b));
                tl
            }
        })
    }

    /// The timeline of `ops` done in order on the cropped base (their caches updated).
    pub(crate) fn replay(
        &mut self,
        pid: u32,
        ops: &mut [Op],
        crop: Option<(usize, usize)>,
    ) -> Res<Timeline> {
        let mut tl = self.cropped(pid, crop)?;
        for op in ops.iter_mut() {
            self.apply(pid, &mut tl, op)?;
        }
        Ok(tl)
    }

    /// Makes `ops` the project's operations; `checkpoint`: undo comes back to the state before (a first change),
    /// else the state is replaced (the next changes of a live preview).
    fn set_ops(&mut self, pid: u32, ops: Vec<Op>, checkpoint: bool) -> Res<()> {
        let crop = self.project(pid)?.state.crop;
        self.set_state(pid, ops, crop, checkpoint)
    }

    fn set_state(
        &mut self,
        pid: u32,
        mut ops: Vec<Op>,
        crop: Option<(usize, usize)>,
        checkpoint: bool,
    ) -> Res<()> {
        let tl = self.replay(pid, &mut ops, crop)?;
        let p = self.project_mut(pid)?;
        if checkpoint {
            p.hist.push(&p.state);
        }
        p.state = State { tl, ops, crop };
        p.monitor = None;
        self.gc();
        Ok(())
    }

    /// Changes the effect of operation `k`: its range, on / off and parameters (catalog order; missing ones keep
    /// their defaults).
    #[allow(clippy::too_many_arguments)]
    pub fn set_effect(
        &mut self,
        pid: u32,
        k: usize,
        a: usize,
        b: usize,
        on: bool,
        params: &[f32],
        checkpoint: bool,
    ) -> Res<()> {
        let mut ops = self.project(pid)?.state.ops.clone();
        if k >= ops.len() {
            return Err(format!("no operation {k}"));
        }
        // the whole sound where the operation is: from 0 to the length of the timeline it is done on
        let mut at = self.cropped(pid, self.project(pid)?.state.crop)?;
        for prev in ops[..k].iter_mut() {
            self.apply(pid, &mut at, prev)?;
        }
        let op = ops.get_mut(k).ok_or_else(|| format!("no operation {k}"))?;
        let Kind::Effect {
            index,
            params: ps,
            on: o,
            whole,
            ..
        } = &mut op.kind
        else {
            return Err(format!("operation {k} is not an effect"));
        };
        if a >= b {
            return Err("an effect needs a range".into());
        }
        *ps = effects::resolve(&effects::EFFECTS[*index], params);
        *o = on;
        *whole = a == 0 && b >= at.len();
        (op.a, op.b) = (a, b);
        self.set_ops(pid, ops, checkpoint)
    }

    /// Removes operation `k`; the ones after it are done again at their positions.
    pub fn remove_op(&mut self, pid: u32, k: usize) -> Res<()> {
        let mut ops = self.project(pid)?.state.ops.clone();
        if k >= ops.len() {
            return Err(format!("no operation {k}"));
        }
        ops.remove(k);
        self.set_ops(pid, ops, true)
    }

    fn range(&self, pid: u32, a: usize, b: usize) -> Res<(usize, usize)> {
        let n = self.len(pid);
        let (a, b) = (a.min(n), b.min(n));
        if a >= b {
            return Err("select a range first".into());
        }
        Ok((a, b))
    }

    pub fn copy(&mut self, pid: u32, a: usize, b: usize) -> Res<()> {
        let p = self.project(pid)?;
        let clip = Clip {
            rate: p.rate,
            nch: p.nch,
            segs: p.state.tl.slice(a, b),
        };
        self.clip = Some(clip);
        self.gc();
        Ok(())
    }

    pub fn delete(&mut self, pid: u32, a: usize, b: usize) -> Res<()> {
        let (a, b) = self.range(pid, a, b)?;
        self.commit(
            pid,
            Op {
                a,
                b,
                kind: Kind::Delete,
            },
        )
    }

    pub fn cut(&mut self, pid: u32, a: usize, b: usize) -> Res<()> {
        let (a, b) = self.range(pid, a, b)?;
        self.copy(pid, a, b)?;
        self.commit(
            pid,
            Op {
                a,
                b,
                kind: Kind::Cut,
            },
        )
    }

    /// Keeps only `[a, b)`.
    pub fn trim(&mut self, pid: u32, a: usize, b: usize) -> Res<()> {
        let (a, b) = self.range(pid, a, b)?;
        self.commit(
            pid,
            Op {
                a,
                b,
                kind: Kind::Trim,
            },
        )
    }

    /// Segments of `segs` (at `rate`, `nch` channels) usable in project `pid`: as they are when the format matches,
    /// else rendered, resampled and remapped into a new source.
    fn adapt(&mut self, pid: u32, rate: u32, nch: usize, segs: Vec<Segment>) -> Res<Vec<Segment>> {
        let (prate, pnch) = {
            let p = self.project(pid)?;
            (p.rate, p.nch)
        };
        if rate == prate && nch == pnch {
            return Ok(segs);
        }
        let total: usize = segs.iter().map(|s| s.len).sum();
        let mut chans = vec![vec![0.0f32; total]; pnch];
        self.render_segs(&segs, pnch, &mut chans, 0);
        if rate != prate {
            chans = chans
                .iter()
                .map(|c| crate::dsp::resample::channel(c, rate, prate))
                .collect();
        }
        let len = chans[0].len();
        let id = self.add_source(prate, chans)?;
        Ok(vec![Segment {
            src: id,
            start: 0,
            len,
        }])
    }

    /// Replaces `[a, b)` with the clipboard (inserts at `a` when `a == b`).
    pub fn paste(&mut self, pid: u32, a: usize, b: usize) -> Res<()> {
        let clip = self.clip.as_ref().ok_or("the clipboard is empty")?;
        let (rate, nch, segs) = (clip.rate, clip.nch, clip.segs.clone());
        let segs = self.adapt(pid, rate, nch, segs)?;
        let n = self.len(pid);
        let (a, b) = (a.min(n), b.min(n).max(a.min(n)));
        self.commit(
            pid,
            Op {
                a,
                b,
                kind: Kind::Paste(segs),
            },
        )
    }

    /// Inserts a whole source (an import, a recording) at `at`.
    pub fn insert_source(&mut self, pid: u32, at: usize, src: u32, what: &str) -> Res<()> {
        let (rate, nch, len) = {
            let s = self.source(src)?;
            (s.rate, s.chans.len(), s.frames())
        };
        let segs = self.adapt(pid, rate, nch, vec![Segment { src, start: 0, len }])?;
        let at = at.min(self.len(pid));
        let what = if what == "recording" {
            "recording"
        } else {
            "file"
        };
        self.commit(
            pid,
            Op {
                a: at,
                b: at,
                kind: Kind::Insert { segs, what },
            },
        )
    }

    /// Fills an empty project with a source: what was opened, not an edit (nothing to undo, not in the recipe,
    /// which replays on any opened file).
    pub fn load(&mut self, pid: u32, src: u32) -> Res<()> {
        let (rate, nch, len) = {
            let s = self.source(src)?;
            (s.rate, s.chans.len(), s.frames())
        };
        let segs = self.adapt(pid, rate, nch, vec![Segment { src, start: 0, len }])?;
        let p = self.project_mut(pid)?;
        if !p.state.tl.is_empty() || !p.state.ops.is_empty() {
            return Err("load: the project is not empty".into());
        }
        p.base.insert(0, &segs);
        p.state.tl = p.base.clone();
        Ok(())
    }

    /// Runs a catalog effect on `[a, b)`: rendered, processed, stored as a new source.
    pub fn effect(&mut self, pid: u32, a: usize, b: usize, id: &str, params: &[f32]) -> Res<()> {
        let (index, e) = effects::find(id).ok_or_else(|| format!("unknown effect '{id}'"))?;
        let params = effects::resolve(e, params);
        let (a, b) = self.range(pid, a, b)?;
        let whole = a == 0 && b == self.len(pid);
        self.commit(
            pid,
            Op {
                a,
                b,
                kind: Kind::Effect {
                    index,
                    params,
                    on: true,
                    whole,
                    cache: None,
                },
            },
        )
    }

    /// Keeps `[a, b)` of the file as opened (frames of the base; the whole of it: no crop). The operations are done
    /// again on it, each where it was on the sound (moved by what the start moved), an effect on the whole sound
    /// on all of it.
    pub fn set_crop(&mut self, pid: u32, a: usize, b: usize, checkpoint: bool) -> Res<()> {
        let p = self.project(pid)?;
        let n = p.base.len();
        let (a, b) = (a.min(n), b.min(n));
        if a >= b {
            return Err("the crop needs a range".into());
        }
        let old = p.state.crop.map_or(0, |c| c.0);
        let crop = if a == 0 && b == n { None } else { Some((a, b)) };
        let mut ops = p.state.ops.clone();
        for op in &mut ops {
            let shift = |x: usize| (x + old).saturating_sub(a);
            (op.a, op.b) = (shift(op.a), shift(op.b));
        }
        self.set_state(pid, ops, crop, checkpoint)
    }

    /// What is heard and drawn, to compare: the project as it is ([`AS_IS`]), with every effect off ([`NO_EFFECTS`]),
    /// or with effect operation `which` alone (the others off, that one on). The edits stay, so the positions match.
    /// Measures and exports keep the project's audio. Any change of the project ends it.
    pub fn set_monitor(&mut self, pid: u32, which: i32) -> Res<()> {
        let monitor = if which == AS_IS {
            None
        } else {
            let state = &self.project(pid)?.state;
            let (mut ops, crop) = (state.ops.clone(), state.crop);
            for (k, op) in ops.iter_mut().enumerate() {
                if let Kind::Effect { on, .. } = &mut op.kind {
                    *on = k as i32 == which;
                }
            }
            Some(self.replay(pid, &mut ops, crop)?)
        };
        self.project_mut(pid)?.monitor = monitor;
        self.gc();
        Ok(())
    }

    /// Min/max of the file as opened (all of it, whatever the crop) in `bins` columns, as `peaks`.
    pub fn base_peaks(
        &self,
        pid: u32,
        a: usize,
        b: usize,
        bins: usize,
        out: &mut [f32],
    ) -> Res<()> {
        let p = self.project(pid)?;
        let b = b.min(p.base.len());
        self.peaks_of(&p.base, p.nch, a.min(b), b, bins, out);
        Ok(())
    }

    pub fn undo(&mut self, pid: u32) -> Res<bool> {
        let p = self.project_mut(pid)?;
        p.monitor = None;
        Ok(p.hist.undo(&mut p.state))
    }

    pub fn redo(&mut self, pid: u32) -> Res<bool> {
        let p = self.project_mut(pid)?;
        p.monitor = None;
        Ok(p.hist.redo(&mut p.state))
    }

    /// Frees the sources that no timeline, history or clipboard refers to.
    pub fn gc(&mut self) {
        let mut used = vec![false; self.sources.len()];
        let mut mark = |segs: &[Segment]| {
            for s in segs {
                if let Some(u) = used.get_mut(s.src as usize) {
                    *u = true;
                }
            }
        };
        for p in self.projects.iter().flatten() {
            mark(&p.base.segs);
            if let Some(m) = &p.monitor {
                mark(&m.segs);
            }
            let mut state = |st: &State| {
                mark(&st.tl.segs);
                st.ops.iter().for_each(|op| op.segments(&mut mark));
            };
            state(&p.state);
            p.hist.each(&mut state);
        }
        if let Some(c) = &self.clip {
            mark(&c.segs);
        }
        for (s, u) in self.sources.iter_mut().zip(used) {
            if !u {
                *s = None;
            }
        }
    }

    // ---- JSON views ----

    pub fn info(&self, pid: u32) -> Res<String> {
        let p = self.project(pid)?;
        let mut j = Json::new();
        j.obj_open();
        j.key("length").num(p.state.tl.len() as f64);
        j.key("rate").num(p.rate as f64);
        j.key("channels").num(p.nch as f64);
        j.key("canUndo").bool(p.hist.can_undo());
        j.key("canRedo").bool(p.hist.can_redo());
        j.key("monitor").bool(p.monitor.is_some());
        j.key("edits").num(p.state.ops.len() as f64);
        j.key("segments").num(p.state.tl.segs.len() as f64);
        // the file as opened and the part of it kept
        j.key("full").num(p.base.len() as f64);
        let (ca, cb) = p.state.crop.unwrap_or((0, p.base.len()));
        j.key("crop").arr_open();
        j.num(ca as f64);
        j.num(cb as f64);
        j.arr_close();
        j.key("ops").arr_open();
        for op in &p.state.ops {
            op.json(&mut j, true);
        }
        j.arr_close();
        j.key("clipboard").num(
            self.clip
                .as_ref()
                .map_or(0, |c| c.segs.iter().map(|s| s.len).sum::<usize>()) as f64,
        );
        j.obj_close();
        Ok(j.finish())
    }

    /// The recipe: every edit applied since the project was opened, in order (frames at the project's rate).
    pub fn recipe(&self, pid: u32) -> Res<String> {
        let p = self.project(pid)?;
        let mut j = Json::new();
        j.obj_open();
        j.key("format").str("oaeditor-recipe");
        j.key("version").num(1.0);
        j.key("rate").num(p.rate as f64);
        j.key("channels").num(p.nch as f64);
        j.key("ops").arr_open();
        for op in &p.state.ops {
            op.json(&mut j, false);
        }
        j.arr_close();
        j.obj_close();
        Ok(j.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(n: usize) -> Vec<f32> {
        (0..n).map(|i| i as f32 / n as f32).collect()
    }

    fn setup() -> (Engine, u32) {
        let mut e = Engine::new();
        let s = e.add_source(48000, vec![ramp(1000), ramp(1000)]).unwrap();
        let p = e.new_project(48000, 2).unwrap();
        e.insert_source(p, 0, s, "test").unwrap();
        (e, p)
    }

    #[test]
    fn the_monitor_hears_no_effect_or_one_alone_and_ends_with_a_change() {
        let mut e = Engine::new();
        let s = e.add_source(48000, vec![vec![0.5; 1000]]).unwrap();
        let p = e.new_project(48000, 1).unwrap();
        e.load(p, s).unwrap();
        e.effect(p, 0, 1000, "gain", &[-6.0]).unwrap();
        e.effect(p, 0, 500, "silence", &[]).unwrap();
        let heard = |e: &Engine, i: usize| {
            let mut out = vec![0.0; 1];
            e.render_into(p, i, 1, &mut out).unwrap();
            out[0]
        };
        let half = 0.5 * 10f32.powf(-6.0 / 20.0);
        assert_eq!(heard(&e, 100), 0.0);
        e.set_monitor(p, NO_EFFECTS).unwrap();
        assert_eq!(heard(&e, 100), 0.5, "no effect: the file");
        assert_eq!(
            e.render(p, 100, 101).unwrap()[0][0],
            0.0,
            "exports keep the project's audio"
        );
        e.set_monitor(p, 0).unwrap();
        assert!((heard(&e, 100) - half).abs() < 1e-6, "the gain alone");
        e.set_monitor(p, 1).unwrap();
        assert_eq!(
            (heard(&e, 100), heard(&e, 700)),
            (0.0, 0.5),
            "the silence alone"
        );
        assert!(e.info(p).unwrap().contains(r#""monitor":true"#));
        e.undo(p).unwrap();
        assert!(
            e.info(p).unwrap().contains(r#""monitor":false"#),
            "a change ends it"
        );
        e.set_monitor(p, NO_EFFECTS).unwrap();
        e.set_monitor(p, AS_IS).unwrap();
        assert!((heard(&e, 100) - half).abs() < 1e-6);
    }

    #[test]
    fn a_crop_keeps_part_of_the_file_and_the_operations_follow_the_sound() {
        let mut e = Engine::new();
        let s = e.add_source(48000, vec![ramp(1000)]).unwrap();
        let p = e.new_project(48000, 1).unwrap();
        e.load(p, s).unwrap();
        e.effect(p, 0, 1000, "gain", &[-6.0]).unwrap(); // on the whole sound
        e.effect(p, 600, 700, "silence", &[]).unwrap(); // on a part of it
        let at = |e: &Engine, i: usize| e.render(p, i, i + 1).unwrap()[0][0];
        let half = 10f32.powf(-6.0 / 20.0);

        e.set_crop(p, 200, 900, true).unwrap();
        assert_eq!(e.len(p), 700);
        assert!(
            (at(&e, 0) - ramp(1000)[200] * half).abs() < 1e-6,
            "starts at 200, the gain still on it"
        );
        assert_eq!(
            at(&e, 450),
            0.0,
            "the silence is where it was on the sound: 650 of the file"
        );
        assert!(at(&e, 550) != 0.0);
        let ops = &e.project(p).unwrap().state.ops;
        assert_eq!(
            (ops[0].a, ops[0].b),
            (0, 700),
            "the whole-sound effect covers the crop"
        );
        assert_eq!((ops[1].a, ops[1].b), (400, 500));
        assert!(e
            .info(p)
            .unwrap()
            .contains(r#""full":1000,"crop":[200,900]"#));

        // the start moved back: everything moves with the sound
        e.set_crop(p, 100, 900, false).unwrap();
        assert_eq!(e.len(p), 800);
        assert_eq!(at(&e, 550), 0.0, "still at 650 of the file");
        // undo comes back to before the crop (the second change replaced the first's state)
        e.undo(p).unwrap();
        assert_eq!(e.len(p), 1000);
        assert_eq!(at(&e, 650), 0.0);
        assert!(e.info(p).unwrap().contains(r#""crop":[0,1000]"#));
        let mut pk = vec![0.0; 2 * 4];
        e.base_peaks(p, 0, 1000, 4, &mut pk).unwrap();
        assert!(
            pk[7] > 0.99 * ramp(1000)[999],
            "the base's peaks: the whole file"
        );
        e.base_peaks(p, 0, 500, 4, &mut pk).unwrap();
        assert!(pk[7] < 0.51 * ramp(1000)[999], "a range of the base");
        assert!(e.set_crop(p, 500, 500, true).is_err());
    }

    #[test]
    fn the_columns_are_of_the_channel_asked_for() {
        let mut e = Engine::new();
        let s = e
            .add_source(48000, vec![vec![1.0; 1000], vec![0.5; 1000]])
            .unwrap();
        let p = e.new_project(48000, 2).unwrap();
        e.load(p, s).unwrap();
        let mut out = vec![0.0; 2 * 64];
        for (which, want) in [(MIX, 0.75), (SIDE, 0.25), (0, 1.0), (1, 0.5), (7, 0.5)] {
            e.columns(p, 0, 1000, 2, 64, which, &mut out).unwrap();
            // the first window starts before the file: zeros, then the signal
            assert_eq!(out[63], want, "which {which}");
            assert_eq!(out[64 + 32], want, "which {which}");
            assert_eq!(
                e.signal(p, 10, 20, which).unwrap(),
                vec![want; 10],
                "signal {which}"
            );
        }
    }

    #[test]
    fn an_opened_file_is_not_an_edit() {
        let mut e = Engine::new();
        let s = e.add_source(48000, vec![ramp(1000)]).unwrap();
        let p = e.new_project(48000, 1).unwrap();
        e.load(p, s).unwrap();
        assert_eq!(e.len(p), 1000);
        let info = e.info(p).unwrap();
        assert!(
            info.contains("\"canUndo\":false") && info.contains("\"edits\":0"),
            "{info}"
        );
        assert!(e.load(p, s).is_err(), "only an empty project is loaded");
    }

    #[test]
    fn cut_paste_undo_redo() {
        let (mut e, p) = setup();
        let orig = e.render(p, 0, 1000).unwrap();
        e.cut(p, 100, 300).unwrap();
        assert_eq!(e.len(p), 800);
        e.paste(p, 0, 0).unwrap();
        assert_eq!(e.len(p), 1000);
        assert_eq!(e.render(p, 0, 200).unwrap()[0], orig[0][100..300].to_vec());
        assert!(e.undo(p).unwrap());
        assert!(e.undo(p).unwrap());
        assert_eq!(e.render(p, 0, 1000).unwrap(), orig);
        assert!(e.redo(p).unwrap());
        assert_eq!(e.len(p), 800);
    }

    #[test]
    fn effect_is_non_destructive() {
        let (mut e, p) = setup();
        let orig = e.render(p, 0, 1000).unwrap();
        e.effect(p, 0, 500, "gain", &[-6.0206]).unwrap();
        let x = e.render(p, 0, 1000).unwrap();
        assert!((x[0][400] - orig[0][400] * 0.5).abs() < 1e-5);
        assert_eq!(x[0][600], orig[0][600]);
        e.undo(p).unwrap();
        assert_eq!(e.render(p, 0, 1000).unwrap(), orig);
        assert!(!e.recipe(p).unwrap().contains("\"effect\""));
        assert_eq!(
            e.project(p).unwrap().state.ops.len(),
            1,
            "undo drops the operation"
        );
    }

    fn loaded(n: usize) -> (Engine, u32) {
        let mut e = Engine::new();
        let s = e.add_source(48000, vec![ramp(n)]).unwrap();
        let p = e.new_project(48000, 1).unwrap();
        e.load(p, s).unwrap();
        (e, p)
    }

    #[test]
    fn an_effect_can_be_changed_switched_off_and_removed() {
        let (mut e, p) = loaded(1000);
        let orig = e.render(p, 0, 1000).unwrap();
        e.effect(p, 0, 500, "gain", &[-6.0206]).unwrap();
        e.delete(p, 900, 1000).unwrap();
        // −12 dB instead: the effect is done again, the delete after it too
        e.set_effect(p, 0, 0, 500, true, &[-12.0412], true).unwrap();
        let x = e.render(p, 0, 900).unwrap();
        assert!((x[0][400] - orig[0][400] * 0.25).abs() < 1e-5);
        assert_eq!(e.len(p), 900);
        // a wider range, then off: the base's audio again where the effect was
        e.set_effect(p, 0, 0, 800, true, &[-12.0412], false)
            .unwrap();
        assert!((e.render(p, 700, 701).unwrap()[0][0] - orig[0][700] * 0.25).abs() < 1e-5);
        e.set_effect(p, 0, 0, 800, false, &[-12.0412], false)
            .unwrap();
        assert_eq!(e.render(p, 0, 900).unwrap()[0], orig[0][..900].to_vec());
        assert!(e.recipe(p).unwrap().contains(r#""on":false"#));
        // one undo takes the whole change back (one checkpoint for the three changes)
        assert!(e.undo(p).unwrap());
        assert!((e.render(p, 400, 401).unwrap()[0][0] - orig[0][400] * 0.5).abs() < 1e-5);
        // removing the effect keeps the delete after it
        e.remove_op(p, 0).unwrap();
        assert_eq!(e.render(p, 0, 900).unwrap()[0], orig[0][..900].to_vec());
        assert_eq!(e.project(p).unwrap().state.ops.len(), 1);
    }

    #[test]
    fn an_effect_on_the_same_input_is_not_rendered_again() {
        let (mut e, p) = loaded(1000);
        e.effect(p, 0, 100, "invert", &[]).unwrap();
        e.effect(p, 500, 600, "gain", &[-6.0]).unwrap();
        let sources = e.sources.iter().flatten().count();
        // changing the second effect: the first one's input has not changed, its output is reused
        e.set_effect(p, 1, 500, 600, true, &[-3.0], true).unwrap();
        e.gc();
        assert_eq!(
            e.sources.iter().flatten().count(),
            sources + 1,
            "one new rendering, for the gain only"
        );
    }

    #[test]
    fn removing_a_cut_does_the_later_operations_again() {
        let (mut e, p) = loaded(1000);
        let orig = e.render(p, 0, 1000).unwrap();
        e.cut(p, 0, 100).unwrap();
        e.effect(p, 0, 100, "invert", &[]).unwrap();
        e.remove_op(p, 0).unwrap();
        let x = e.render(p, 0, 1000).unwrap();
        assert_eq!(e.len(p), 1000);
        assert_eq!(
            x[0][50], -orig[0][50],
            "the invert at its recorded position, on the uncut audio"
        );
        assert_eq!(x[0][150], orig[0][150]);
    }

    #[test]
    fn an_effect_can_shorten_its_range() {
        // a second of ramp, two of silence, a second of ramp, at 8 kHz
        let mut e = Engine::new();
        let mut x: Vec<f32> = (0..8000).map(|i| 0.2 + (i % 100) as f32 / 200.0).collect();
        x.extend(vec![0.0; 16000]);
        x.extend((0..8000).map(|i| 0.2 + (i % 100) as f32 / 200.0));
        let src = e.add_source(8000, vec![x.clone()]).unwrap();
        let pid = e.new_project(8000, 1).unwrap();
        e.load(pid, src).unwrap();
        // the pause cut down to 0.2 s: the sound is 2.2 s, both sides as they were
        e.effect(pid, 0, 32000, "silences", &[-40.0, 0.5, 0.2])
            .unwrap();
        assert_eq!(e.len(pid), 17600);
        let y = e.render(pid, 0, 17600).unwrap();
        assert_eq!(y[0][..8000], x[..8000]);
        assert_eq!(y[0][9600..], x[24000..]);
        assert!(e
            .info(pid)
            .unwrap()
            .contains("\"whole\":true,\"out\":17600"));
        assert!(!e.recipe(pid).unwrap().contains("\"out\""));
        // changed after the fact, it is done again on the whole sound as it was before it
        e.set_effect(pid, 0, 0, 32000, true, &[-40.0, 0.5, 1.0], true)
            .unwrap();
        assert_eq!(e.len(pid), 24000);
        e.set_effect(pid, 0, 0, 32000, false, &[-40.0, 0.5, 1.0], true)
            .unwrap();
        assert_eq!(e.len(pid), 32000);
        assert!(!e.info(pid).unwrap().contains("\"out\""));
        // an effect after it acts on the shortened sound; one step of undo each
        e.set_effect(pid, 0, 0, 32000, true, &[-40.0, 0.5, 0.2], true)
            .unwrap();
        e.effect(pid, 0, 17600, "gain", &[-6.0]).unwrap();
        assert_eq!(e.len(pid), 17600);
        e.undo(pid).unwrap();
        e.undo(pid).unwrap();
        assert_eq!(e.len(pid), 32000);
    }

    #[test]
    fn recipe_lists_edits() {
        let (mut e, p) = setup();
        e.delete(p, 0, 10).unwrap();
        e.effect(p, 0, 100, "fade_in", &[]).unwrap();
        let r = e.recipe(p).unwrap();
        assert!(r.starts_with(r#"{"format":"oaeditor-recipe","version":1,"rate":48000,"channels":2,"ops":[{"op":"insert""#), "{r}");
        assert!(r.contains(r#"{"op":"delete","start":0,"end":10}"#), "{r}");
        assert!(
            r.contains(r#""effect":"fade_in","params":{"curve":2}}"#),
            "{r}"
        );
    }

    #[test]
    fn peaks_and_render_into() {
        let (e, p) = setup();
        let mut out = vec![0.0; 2 * 4 * 2];
        e.peaks(p, 0, 1000, 4, &mut out).unwrap();
        assert_eq!(out[0], 0.0);
        assert!((out[1] - 249.0 / 1000.0).abs() < 1e-6);
        let mut buf = vec![9.0; 2 * 10];
        assert_eq!(e.render_into(p, 995, 10, &mut buf).unwrap(), 5);
        assert_eq!(buf[5..10], [0.0; 5]);
    }

    #[test]
    fn paste_across_rates_resamples() {
        let (mut e, p) = setup();
        let s = e.add_source(24000, vec![vec![0.5; 500]]).unwrap();
        let q = e.new_project(24000, 1).unwrap();
        e.insert_source(q, 0, s, "mono").unwrap();
        e.copy(q, 0, 500).unwrap();
        e.paste(p, 1000, 1000).unwrap();
        assert_eq!(e.len(p), 2000);
        let x = e.render(p, 1200, 1800).unwrap();
        assert!(x[1].iter().all(|v| (v - 0.5).abs() < 1e-3));
    }

    #[test]
    fn gc_frees_unreferenced_sources() {
        let (mut e, p) = setup();
        e.effect(p, 0, 100, "invert", &[]).unwrap();
        let before = e.sources.iter().flatten().count();
        e.close_project(p);
        e.clip = None;
        e.gc();
        assert!(e.sources.iter().flatten().count() < before);
        assert_eq!(e.sources.iter().flatten().count(), 0);
    }
}
