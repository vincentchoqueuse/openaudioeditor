// ops.rs — one operation of a project, as kept in its processing list: what it does, on which range, with what it
// needs to be done again (the pasted or inserted segments, an effect's parameters). The project's audio is its base
// (the file as opened) with its operations applied in order, so any operation can be changed, switched off or
// removed and the rest done again (Engine::replay). An effect remembers the input it was rendered from and its
// output: done again on the same input, it reuses the output instead of rendering.

use crate::effects::EFFECTS;
use crate::json::Json;
use crate::timeline::Segment;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Delete,
    Cut,
    /// Keeps only `[a, b)`.
    Trim,
    /// Replaces `[a, b)` with these segments (already in the project's format).
    Paste(Vec<Segment>),
    /// Inserts these segments at `a` (a recording).
    Insert {
        segs: Vec<Segment>,
        what: &'static str,
    },
    /// A catalog effect (index in EFFECTS) on `[a, b)`, with its parameters in the catalog's order. `whole`: on the
    /// whole sound whatever its length (its range follows the crop and the edits before it).
    Effect {
        index: usize,
        params: Vec<f32>,
        on: bool,
        whole: bool,
        cache: Option<Rendered>,
    },
}

/// An effect's last rendering: the input segments and parameters it was rendered from, and the source holding the
/// result.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub input: Vec<Segment>,
    /// The audio the effect also read (the denoiser's noise sample): one list of segments per region.
    pub extra: Vec<Vec<Segment>>,
    pub params: Vec<f32>,
    pub src: u32,
    pub len: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    pub a: usize,
    pub b: usize,
    pub kind: Kind,
}

impl Op {
    /// Every segment the operation needs to be done again (for the garbage collector).
    pub fn segments(&self, mut f: impl FnMut(&[Segment])) {
        match &self.kind {
            Kind::Paste(segs) | Kind::Insert { segs, .. } => f(segs),
            Kind::Effect { cache: Some(r), .. } => {
                f(&r.input);
                f(&[Segment {
                    src: r.src,
                    start: 0,
                    len: r.len,
                }]);
            }
            _ => {}
        }
    }

    /// The operation in the recipe: `{"op": …, "start", "end", …}` in frames at the project's rate. `state` (the
    /// project's info, not its recipe): an effect that changed the length of its range says the length it gave
    /// (`"out"`).
    pub fn json(&self, j: &mut Json, state: bool) {
        let len = |segs: &[Segment]| segs.iter().map(|s| s.len).sum::<usize>() as f64;
        j.obj_open();
        match &self.kind {
            Kind::Insert { segs, what } => {
                j.key("op").str("insert");
                j.key("at").num(self.a as f64);
                j.key("source").str(what);
                j.key("length").num(len(segs));
            }
            kind => {
                let name = match kind {
                    Kind::Delete => "delete",
                    Kind::Cut => "cut",
                    Kind::Trim => "trim",
                    Kind::Paste(_) => "paste",
                    _ => "effect",
                };
                j.key("op").str(name);
                j.key("start").num(self.a as f64);
                j.key("end").num(self.b as f64);
                if let Kind::Paste(segs) = kind {
                    j.key("length").num(len(segs));
                }
                if let Kind::Effect {
                    index,
                    params,
                    on,
                    whole,
                    cache,
                } = kind
                {
                    let e = &EFFECTS[*index];
                    j.key("effect").str(e.id);
                    j.key("params").obj_open();
                    for (d, v) in e.params.iter().zip(params) {
                        j.key(d.id).numf(*v);
                    }
                    j.obj_close();
                    if !on {
                        j.key("on").bool(false);
                    }
                    if *whole {
                        j.key("whole").bool(true);
                    }
                    if let (true, true, Some(r)) = (state, *on, cache) {
                        if r.len != r.input.iter().map(|s| s.len).sum::<usize>() {
                            j.key("out").num(r.len as f64);
                        }
                    }
                }
            }
        }
        j.obj_close();
    }
}
