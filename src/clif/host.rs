//! What the host binary tells the printer about itself: data only, so this crate needs nothing of
//! the interpreter. The interpreter builds it from its own layout constants and prim shims.

/// One primitive's function, in the handlers' convention.
pub struct HostShim {
    pub name: &'static str,
    pub addr: usize,
    pub nargs: usize,
    /// It takes the result slot as its first argument.
    pub out: bool,
    /// It returns a code with its payload in the result slot, not the word itself.
    pub coded: bool,
}

/// A field of the instruction word inside a cell: byte offset and width in bytes.
#[derive(Clone, Copy)]
pub struct Field {
    pub offset: i32,
    pub bytes: u8,
}

/// The cell layout (`vm/code.rs`) and the frame links a resume point writes.
pub struct Layout {
    /// Words every cell starts with (handler and instruction), also where a jump target sits.
    pub head: usize,
    /// The cell word of an inline-cache site, and the words it takes.
    pub site: usize,
    pub site_words: usize,
    pub a: Field,
    pub b: Field,
    pub c: Field,
    /// Byte offsets: `Vm::ci`, then `Ci::pc` (the resume point).
    pub vm_ci: i32,
    pub ci_pc: i32,
}

pub struct Host {
    /// Each handler's name (`Op`, or `Op:Fact` for a variant) and the words of its cell as the
    /// interpreter lays it out, in the order of the host's table.
    pub handlers: Vec<(String, usize)>,
    pub shims: Vec<HostShim>,
    /// The Rust paths the Blocks name (`Arith::Add`) and their values.
    pub consts: Vec<(&'static str, u64)>,
    pub layout: Layout,
    /// `Status::Done` and `Status::Error` as the handlers return them.
    pub done: i64,
    pub error: i64,
}

impl Host {
    pub fn shim(&self, name: &str) -> Option<&HostShim> {
        let i = self.shims.binary_search_by_key(&name, |s| s.name).ok()?;
        Some(&self.shims[i])
    }

    pub fn konst(&self, path: &str) -> Option<u64> {
        self.consts.iter().find(|(p, _)| *p == path).map(|(_, v)| *v)
    }

    pub fn field(&self, name: &str) -> Option<Field> {
        match name {
            "a" => Some(self.layout.a),
            "b" => Some(self.layout.b),
            "c" => Some(self.layout.c),
            _ => None,
        }
    }
}
