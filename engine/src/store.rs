// store.rs — a project written down and brought back: what the page keeps in the browser's storage so a sound and
// its processing are there at the next visit. Saved: the format, the sources the project stands on (the file as
// opened, what was pasted or inserted: their audio is kept by the page, one file per source, named by its uid),
// the base, the crop and the operations with what each needs to be done again. Not saved: what can be made again
// (the effects' renderings: `restore` replays the operations) and the undo history. Little-endian u32 throughout:
//
//   "OAEP", version, rate, channels, n sources, n × (uid, id, rate, channels, frames)
//   base: n segments, n × (source index, start, length)
//   crop: 0 | 1, start, end
//   n operations, each: start, end, kind — 0 delete, 1 cut, 2 trim, 3 paste (segments), 4 insert (0 file |
//   1 recording, segments), 5 effect (on, whole, its id, n parameters × (id, f32)); a string: its length, its bytes
//
// An effect is saved by its id and its parameters by theirs, so a catalog that has since gained an effect or a
// parameter still reads an older project (a missing parameter takes its default; an unknown effect is left out).

use crate::effects;
use crate::history::{History, State};
use crate::ops::{Kind, Op};
use crate::project::{Engine, Project, Res};
use crate::timeline::{Segment, Timeline};

const MAGIC: &[u8; 4] = b"OAEP";
const VERSION: u32 = 1;
/// Bytes of the header before the sources' table, and of each of its rows (what the page reads).
pub const HEAD: usize = 20;
pub const ROW: usize = 20;

#[derive(Default)]
struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn u32(&mut self, v: usize) {
        self.out.extend_from_slice(&(v as u32).to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len());
        self.out.extend_from_slice(s.as_bytes());
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len());
        let end = end.ok_or("the saved project is cut short")?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u32(&mut self) -> Res<usize> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
    }
    fn f32(&mut self) -> Res<f32> {
        let s = self.take(4)?;
        Ok(f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn str(&mut self) -> Res<&'a str> {
        let n = self.u32()?;
        core::str::from_utf8(self.take(n)?).map_err(|_| "the saved project is damaged".into())
    }
    /// A count of things of at least `each` bytes: never more than what is left can hold.
    fn count(&mut self, each: usize) -> Res<usize> {
        let n = self.u32()?;
        if n > (self.b.len() - self.at) / each.max(1) {
            return Err("the saved project is damaged".into());
        }
        Ok(n)
    }
}

impl Engine {
    /// The uid of a source: unique for the life of the engine (ids are reused), what its audio is filed under.
    pub fn source_uid(&self, id: u32) -> Res<u32> {
        Ok(self.source(id)?.uid)
    }

    /// Gives a source brought back from storage the uid it was saved under; the next new ones come after it.
    pub fn set_source_uid(&mut self, id: u32, uid: u32) -> Res<()> {
        self.sources
            .get_mut(id as usize)
            .and_then(|s| s.as_mut())
            .ok_or_else(|| format!("no source {id}"))?
            .uid = uid;
        self.next_uid = self.next_uid.max(uid);
        Ok(())
    }

    /// Project `pid` written down (the format at the top of this file).
    pub fn save(&self, pid: u32) -> Res<Vec<u8>> {
        let p = self.project(pid)?;
        // the sources it stands on, in the order they are met
        let mut table: Vec<u32> = Vec::new();
        let mut note = |segs: &[Segment]| {
            for s in segs {
                if !table.contains(&s.src) {
                    table.push(s.src);
                }
            }
        };
        note(&p.base.segs);
        for op in &p.state.ops {
            if let Kind::Paste(segs) | Kind::Insert { segs, .. } = &op.kind {
                note(segs);
            }
        }
        let mut w = Writer::default();
        w.out.extend_from_slice(MAGIC);
        w.u32(VERSION as usize);
        w.u32(p.rate as usize);
        w.u32(p.nch);
        w.u32(table.len());
        for &id in &table {
            let s = self.source(id)?;
            w.u32(s.uid as usize);
            w.u32(id as usize);
            w.u32(s.rate as usize);
            w.u32(s.chans.len());
            w.u32(s.frames());
        }
        let segments = |w: &mut Writer, segs: &[Segment]| {
            w.u32(segs.len());
            for s in segs {
                w.u32(table.iter().position(|&id| id == s.src).unwrap_or(0));
                w.u32(s.start);
                w.u32(s.len);
            }
        };
        segments(&mut w, &p.base.segs);
        let (a, b) = p.state.crop.unwrap_or((0, 0));
        w.u32(p.state.crop.is_some() as usize);
        w.u32(a);
        w.u32(b);
        w.u32(p.state.ops.len());
        for op in &p.state.ops {
            w.u32(op.a);
            w.u32(op.b);
            match &op.kind {
                Kind::Delete => w.u32(0),
                Kind::Cut => w.u32(1),
                Kind::Trim => w.u32(2),
                Kind::Paste(segs) => {
                    w.u32(3);
                    segments(&mut w, segs);
                }
                Kind::Insert { segs, what } => {
                    w.u32(4);
                    w.u32((*what == "recording") as usize);
                    segments(&mut w, segs);
                }
                Kind::Effect {
                    index,
                    params,
                    on,
                    whole,
                    ..
                } => {
                    let e = &effects::EFFECTS[*index];
                    w.u32(5);
                    w.u32(*on as usize);
                    w.u32(*whole as usize);
                    w.str(e.id);
                    w.u32(e.params.len().min(params.len()));
                    for (d, v) in e.params.iter().zip(params) {
                        w.str(d.id);
                        w.f32(*v);
                    }
                }
            }
        }
        Ok(w.out)
    }

    /// A saved project brought back as a new one; `ids`: the sources of its table, loaded again, in its order. The
    /// operations are done again on the base (the effects rendered); nothing to undo.
    pub fn restore(&mut self, bytes: &[u8], ids: &[u32]) -> Res<u32> {
        let mut r = Reader { b: bytes, at: 0 };
        if r.take(4)? != MAGIC {
            return Err("not a saved project".into());
        }
        if r.u32()? != VERSION as usize {
            return Err("a saved project of another version".into());
        }
        let (rate, nch) = (r.u32()? as u32, r.u32()?);
        if r.count(ROW)? != ids.len() {
            return Err("the saved project's sources are not all there".into());
        }
        for &id in ids {
            let s = self.source(id)?;
            let (_uid, _id, srate, snch, frames) =
                (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
            if s.rate as usize != srate || s.chans.len() != snch || s.frames() != frames {
                return Err("a saved sound is not the one the project was made on".into());
            }
        }
        // segments, each inside its source
        let lens: Vec<usize> = ids
            .iter()
            .map(|&id| self.source(id).map_or(0, |s| s.frames()))
            .collect();
        let segments = |r: &mut Reader| -> Res<Vec<Segment>> {
            let n = r.count(12)?;
            let mut segs = Vec::with_capacity(n);
            for _ in 0..n {
                let (i, start, len) = (r.u32()?, r.u32()?, r.u32()?);
                let room = *lens.get(i).ok_or("the saved project is damaged")?;
                if start.checked_add(len).is_none_or(|end| end > room) {
                    return Err("the saved project is damaged".into());
                }
                segs.push(Segment {
                    src: ids[i],
                    start,
                    len,
                });
            }
            Ok(segs)
        };
        let base = Timeline {
            segs: segments(&mut r)?,
        };
        let (cropped, a, b) = (r.u32()?, r.u32()?, r.u32()?);
        let crop = (cropped == 1 && a <= b && b <= base.len()).then_some((a, b));
        let mut ops = Vec::new();
        for _ in 0..r.count(12)? {
            let (a, b) = (r.u32()?, r.u32()?);
            let kind = match r.u32()? {
                0 => Kind::Delete,
                1 => Kind::Cut,
                2 => Kind::Trim,
                3 => Kind::Paste(segments(&mut r)?),
                4 => Kind::Insert {
                    what: if r.u32()? == 1 { "recording" } else { "file" },
                    segs: segments(&mut r)?,
                },
                5 => {
                    let (on, whole, id) = (r.u32()? == 1, r.u32()? == 1, r.str()?);
                    let mut given = Vec::new();
                    for _ in 0..r.count(8)? {
                        given.push((r.str()?, r.f32()?));
                    }
                    // an effect this catalog does not have: left out
                    let Some((index, e)) = effects::find(id) else {
                        continue;
                    };
                    let by_id: Vec<f32> = e
                        .params
                        .iter()
                        .map(|d| {
                            let v = given.iter().find(|(k, _)| *k == d.id);
                            v.map_or(f32::NAN, |(_, v)| *v)
                        })
                        .collect();
                    Kind::Effect {
                        index,
                        params: effects::resolve(e, &by_id),
                        on,
                        whole,
                        cache: None,
                    }
                }
                _ => return Err("the saved project is damaged".into()),
            };
            ops.push(Op { a, b, kind });
        }
        let pid = self.new_project(rate, nch)?;
        self.project_mut(pid)?.base = base;
        match self.replay(pid, &mut ops, crop) {
            Ok(tl) => {
                let p: &mut Project = self.project_mut(pid)?;
                p.state = State { tl, ops, crop };
                p.hist = History::default();
                Ok(pid)
            }
            Err(m) => {
                self.close_project(pid);
                Err(m)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, f: f32) -> Vec<f32> {
        (0..n).map(|i| (i as f32 * f).sin() * 0.5).collect()
    }

    /// A project with a crop, an effect on a range, a cut, a paste from another project and an effect switched off.
    fn busy() -> (Engine, u32) {
        let mut e = Engine::new();
        let other = e.new_project(8000, 1).unwrap();
        let s = e.add_source(8000, vec![tone(900, 0.31)]).unwrap();
        e.load(other, s).unwrap();
        let pid = e.new_project(8000, 1).unwrap();
        let s = e.add_source(8000, vec![tone(4000, 0.05)]).unwrap();
        e.load(pid, s).unwrap();
        e.set_crop(pid, 200, 3800, true).unwrap();
        e.effect(pid, 500, 1500, "gain", &[-6.0]).unwrap();
        e.cut(pid, 2000, 2300).unwrap();
        e.copy(other, 100, 400).unwrap();
        e.paste(pid, 1000, 1000).unwrap();
        e.effect(pid, 0, e.len(pid), "fade_in", &[]).unwrap();
        let k = e.project(pid).unwrap().state.ops.len() - 1;
        let n = e.len(pid);
        e.set_effect(pid, k, 0, n, false, &[], true).unwrap();
        (e, pid)
    }

    /// The sources of a saved project loaded into `into`, in the table's order (as the page does from its files).
    fn sources(from: &Engine, bytes: &[u8], into: &mut Engine) -> Vec<u32> {
        let n = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
        (0..n)
            .map(|k| {
                let row = &bytes[HEAD + k * ROW..];
                let u = |i: usize| u32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap());
                let s = from.source(u(1)).unwrap();
                assert_eq!((s.uid, s.rate, s.frames()), (u(0), u(2), u(4) as usize));
                let id = into.add_source(s.rate, s.chans.clone()).unwrap();
                into.set_source_uid(id, u(0)).unwrap();
                id
            })
            .collect()
    }

    #[test]
    fn a_saved_project_comes_back_the_same() {
        let (e, pid) = busy();
        let bytes = e.save(pid).unwrap();
        let mut f = Engine::new();
        let ids = sources(&e, &bytes, &mut f);
        assert_eq!(ids.len(), 2, "the file and what was pasted from the other");
        let q = f.restore(&bytes, &ids).unwrap();
        // the same sound, to the sample, and the same processing list
        let n = e.len(pid);
        assert_eq!(f.len(q), n);
        assert_eq!(f.render(q, 0, n).unwrap(), e.render(pid, 0, n).unwrap());
        assert_eq!(f.recipe(q).unwrap(), e.recipe(pid).unwrap());
        assert_eq!(
            f.project(q).unwrap().state.crop,
            e.project(pid).unwrap().state.crop
        );
        assert!(!f.project(q).unwrap().hist.can_undo());
        // and it can be worked on: the effect switched back on, then saved again as it is
        let k = f.project(q).unwrap().state.ops.len() - 1;
        f.set_effect(q, k, 0, n, true, &[], true).unwrap();
        assert_ne!(f.render(q, 0, 100).unwrap(), e.render(pid, 0, 100).unwrap());
        f.undo(q).unwrap();
        assert_eq!(f.save(q).unwrap().len(), bytes.len());
        // a new source comes after the uids brought back
        let fresh = f.add_source(8000, vec![vec![0.0; 8]]).unwrap();
        let top = ids.iter().map(|&i| f.source_uid(i).unwrap()).max().unwrap();
        assert!(f.source_uid(fresh).unwrap() > top);
    }

    #[test]
    fn a_damaged_or_foreign_save_is_refused_without_a_panic() {
        let (e, pid) = busy();
        let bytes = e.save(pid).unwrap();
        let mut f = Engine::new();
        let ids = sources(&e, &bytes, &mut f);
        // cut short anywhere, or its bytes changed one by one: an error or a project, never a panic
        for n in 0..bytes.len() {
            assert!(f.restore(&bytes[..n], &ids).is_err(), "cut at {n}");
        }
        for i in 0..bytes.len() {
            let mut b = bytes.clone();
            b[i] ^= 0xff;
            if let Ok(q) = f.restore(&b, &ids) {
                let n = f.len(q);
                f.render(q, 0, n).unwrap();
                f.close_project(q);
            }
        }
        assert!(f.restore(b"RIFFsomething else", &ids).is_err());
        // not its sources: refused
        assert!(f.restore(&bytes, &ids[..1]).is_err());
        let wrong = f.add_source(8000, vec![vec![0.0; 10]]).unwrap();
        assert!(f.restore(&bytes, &[wrong, ids[1]]).is_err());
        // nothing left behind by the refusals
        assert_eq!(f.projects.iter().flatten().count(), 0);
    }

    #[test]
    fn an_effect_the_catalog_no_longer_has_is_left_out() {
        let mut e = Engine::new();
        let pid = e.new_project(8000, 1).unwrap();
        let s = e.add_source(8000, vec![tone(1000, 0.05)]).unwrap();
        e.load(pid, s).unwrap();
        e.effect(pid, 0, 1000, "gain", &[-6.0]).unwrap();
        e.effect(pid, 0, 1000, "invert", &[]).unwrap();
        let mut bytes = e.save(pid).unwrap();
        // "gain" renamed in the file: an effect of a later version
        let at = bytes.windows(4).position(|w| w == b"gain").unwrap();
        bytes[at..at + 4].copy_from_slice(b"gone");
        let mut f = Engine::new();
        let ids = sources(&e, &bytes, &mut f);
        let q = f.restore(&bytes, &ids).unwrap();
        assert_eq!(f.project(q).unwrap().state.ops.len(), 1);
        let (x, y) = (f.render(q, 0, 1000).unwrap(), tone(1000, 0.05));
        assert!(x[0].iter().zip(&y).all(|(a, b)| (a + b).abs() < 1e-6));
    }
}
