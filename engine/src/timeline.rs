// timeline.rs — the edit list: an ordered list of segments, each a range of an immutable source.
// Cut / copy / paste / delete only rewrite this list (O(segments)); the audio itself is never touched.

/// A range `[start, start + len)` of frames of the source `src`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub src: u32,
    pub start: usize,
    pub len: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    pub segs: Vec<Segment>,
}

impl Timeline {
    pub fn new() -> Self {
        Self { segs: Vec::new() }
    }

    /// Total length in frames.
    pub fn len(&self) -> usize {
        self.segs.iter().map(|s| s.len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Splits the list so that a segment boundary falls exactly at `at`; returns the index of the first
    /// segment starting at or after `at`.
    fn split_at(&mut self, at: usize) -> usize {
        let mut pos = 0;
        for i in 0..self.segs.len() {
            let s = self.segs[i];
            if at == pos {
                return i;
            }
            if at < pos + s.len {
                let k = at - pos;
                self.segs[i].len = k;
                self.segs.insert(
                    i + 1,
                    Segment {
                        src: s.src,
                        start: s.start + k,
                        len: s.len - k,
                    },
                );
                return i + 1;
            }
            pos += s.len;
        }
        self.segs.len()
    }

    /// The segments covering `[a, b)` (clamped), as a new list.
    pub fn slice(&self, a: usize, b: usize) -> Vec<Segment> {
        let mut out = Vec::new();
        let (a, b) = (a.min(b), b.max(a));
        let mut pos = 0;
        for s in &self.segs {
            let (s0, s1) = (pos, pos + s.len);
            let (lo, hi) = (a.max(s0), b.min(s1));
            if lo < hi {
                out.push(Segment {
                    src: s.src,
                    start: s.start + (lo - s0),
                    len: hi - lo,
                });
            }
            pos = s1;
            if pos >= b {
                break;
            }
        }
        out
    }

    /// Replaces `[a, b)` with `with` (insert when `a == b`, delete when `with` is empty).
    pub fn replace(&mut self, a: usize, b: usize, with: &[Segment]) {
        let n = self.len();
        let (a, b) = (a.min(b).min(n), b.max(a).min(n));
        let i = self.split_at(a);
        let j = self.split_at(b);
        self.segs
            .splice(i..j, with.iter().copied().filter(|s| s.len > 0));
        self.merge();
    }

    pub fn delete(&mut self, a: usize, b: usize) {
        self.replace(a, b, &[]);
    }

    pub fn insert(&mut self, at: usize, with: &[Segment]) {
        self.replace(at, at, with);
    }

    /// Joins neighbours that continue the same source, so repeated edits do not fragment the list.
    fn merge(&mut self) {
        let mut out: Vec<Segment> = Vec::with_capacity(self.segs.len());
        for s in self.segs.drain(..) {
            if let Some(last) = out.last_mut() {
                if last.src == s.src && last.start + last.len == s.start {
                    last.len += s.len;
                    continue;
                }
            }
            out.push(s);
        }
        self.segs = out;
    }

    /// Calls `f(src, src_start, len, timeline_pos)` for each piece of `[a, b)`.
    pub fn for_each(&self, a: usize, b: usize, mut f: impl FnMut(u32, usize, usize, usize)) {
        let mut pos = 0;
        for s in &self.segs {
            let (s0, s1) = (pos, pos + s.len);
            let (lo, hi) = (a.max(s0), b.min(s1));
            if lo < hi {
                f(s.src, s.start + (lo - s0), hi - lo, lo);
            }
            pos = s1;
            if pos >= b {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tl() -> Timeline {
        Timeline {
            segs: vec![Segment {
                src: 0,
                start: 0,
                len: 100,
            }],
        }
    }

    #[test]
    fn delete_middle() {
        let mut t = tl();
        t.delete(10, 20);
        assert_eq!(t.len(), 90);
        assert_eq!(
            t.segs,
            vec![
                Segment {
                    src: 0,
                    start: 0,
                    len: 10
                },
                Segment {
                    src: 0,
                    start: 20,
                    len: 80
                }
            ]
        );
    }

    #[test]
    fn cut_paste_back_merges() {
        let mut t = tl();
        let clip = t.slice(30, 50);
        t.delete(30, 50);
        t.insert(30, &clip);
        assert_eq!(t, tl());
    }

    #[test]
    fn replace_and_slice() {
        let mut t = tl();
        t.replace(
            0,
            10,
            &[Segment {
                src: 1,
                start: 0,
                len: 5,
            }],
        );
        assert_eq!(t.len(), 95);
        assert_eq!(
            t.slice(3, 8),
            vec![
                Segment {
                    src: 1,
                    start: 3,
                    len: 2
                },
                Segment {
                    src: 0,
                    start: 10,
                    len: 3
                }
            ]
        );
    }

    #[test]
    fn clamps_out_of_range() {
        let mut t = tl();
        t.delete(90, 500);
        assert_eq!(t.len(), 90);
        t.insert(
            1000,
            &[Segment {
                src: 2,
                start: 0,
                len: 4,
            }],
        );
        assert_eq!(t.len(), 94);
    }
}
