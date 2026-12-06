// json.rs — a minimal JSON writer (no dependency): the catalog, project info and recipes are built with it. Commas
// are placed automatically; numbers are written in their shortest exact form, non-finite ones as null.

pub struct Json {
    s: String,
    first: Vec<bool>, // per open container: nothing written in it yet
    after_key: bool,
}

impl Default for Json {
    fn default() -> Self {
        Self::new()
    }
}

impl Json {
    pub fn new() -> Self {
        Json {
            s: String::new(),
            first: Vec::new(),
            after_key: false,
        }
    }

    fn sep(&mut self) {
        if self.after_key {
            self.after_key = false;
            return;
        }
        if let Some(f) = self.first.last_mut() {
            if !*f {
                self.s.push(',');
            }
            *f = false;
        }
    }

    pub fn obj_open(&mut self) -> &mut Self {
        self.sep();
        self.s.push('{');
        self.first.push(true);
        self
    }
    pub fn obj_close(&mut self) -> &mut Self {
        self.s.push('}');
        self.first.pop();
        self
    }
    pub fn arr_open(&mut self) -> &mut Self {
        self.sep();
        self.s.push('[');
        self.first.push(true);
        self
    }
    pub fn arr_close(&mut self) -> &mut Self {
        self.s.push(']');
        self.first.pop();
        self
    }
    pub fn key(&mut self, k: &str) -> &mut Self {
        self.sep();
        self.escaped(k);
        self.s.push(':');
        self.after_key = true;
        self
    }
    pub fn str(&mut self, v: &str) -> &mut Self {
        self.sep();
        self.escaped(v);
        self
    }
    pub fn num(&mut self, v: f64) -> &mut Self {
        self.sep();
        if v.is_finite() {
            if v == v.trunc() && v.abs() < 1e15 {
                self.s.push_str(&format!("{}", v as i64));
            } else {
                self.s.push_str(&format!("{v}"));
            }
        } else {
            self.s.push_str("null");
        }
        self
    }
    /// An f32 in its shortest form (0.1, not 0.10000000149011612).
    pub fn numf(&mut self, v: f32) -> &mut Self {
        self.sep();
        if v.is_finite() {
            self.s.push_str(&format!("{v}"));
        } else {
            self.s.push_str("null");
        }
        self
    }
    pub fn bool(&mut self, v: bool) -> &mut Self {
        self.sep();
        self.s.push_str(if v { "true" } else { "false" });
        self
    }
    /// Inserts already-valid JSON.
    pub fn raw(&mut self, v: &str) -> &mut Self {
        self.sep();
        self.s.push_str(v);
        self
    }

    fn escaped(&mut self, v: &str) {
        self.s.push('"');
        for c in v.chars() {
            match c {
                '"' => self.s.push_str("\\\""),
                '\\' => self.s.push_str("\\\\"),
                '\n' => self.s.push_str("\\n"),
                c if (c as u32) < 0x20 => self.s.push_str(&format!("\\u{:04x}", c as u32)),
                c => self.s.push(c),
            }
        }
        self.s.push('"');
    }

    pub fn finish(self) -> String {
        self.s
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nested() {
        let mut j = super::Json::new();
        j.obj_open();
        j.key("a").num(1.0);
        j.key("b").arr_open();
        j.num(0.5).str("x\"y").bool(true);
        j.arr_close();
        j.key("c").obj_open().obj_close();
        j.obj_close();
        assert_eq!(j.finish(), r#"{"a":1,"b":[0.5,"x\"y",true],"c":{}}"#);
    }
}
