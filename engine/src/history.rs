// history.rs — undo / redo by snapshots. A state is the timeline, the part of the file kept (the crop) and the list
// of operations that made it; all small (segments, parameters), so a whole copy per edit is cheap and undo is exact. Kept: the last 1000 edits.

use crate::ops::Op;
use crate::timeline::Timeline;

const KEEP: usize = 1000;

#[derive(Clone, Debug, Default)]
pub struct State {
    pub tl: Timeline,
    pub ops: Vec<Op>,
    /// The frames of the file as opened that the operations start from, `[a, b)`; `None`: all of it.
    pub crop: Option<(usize, usize)>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<State>,
    redo: Vec<State>,
}

impl History {
    /// Records `state` as the one to come back to; a new edit drops what could be redone.
    pub fn push(&mut self, state: &State) {
        self.undo.push(state.clone());
        if self.undo.len() > KEEP {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, state: &mut State) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(core::mem::replace(state, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, state: &mut State) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(core::mem::replace(state, next));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Visits every state kept (for the garbage collector).
    pub fn each(&self, mut f: impl FnMut(&State)) {
        self.undo.iter().chain(self.redo.iter()).for_each(&mut f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::Segment;

    #[test]
    fn undo_redo_and_branch() {
        let mut h = History::default();
        let mut s = State::default();
        h.push(&s);
        s.tl.segs.push(Segment {
            src: 0,
            start: 0,
            len: 10,
        });
        assert!(h.undo(&mut s));
        assert!(s.tl.is_empty());
        assert!(h.redo(&mut s));
        assert_eq!(s.tl.len(), 10);
        assert!(h.undo(&mut s));
        h.push(&s); // a new edit
        assert!(!h.can_redo());
    }
}
