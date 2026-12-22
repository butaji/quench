//! Trees for the two Rust edges, the JS front end's lowering (src/js) and the Cranelift printer's
//! machine forms (src/clif/print.rs): lists, strings, symbols, numbers and booleans in one arena,
//! named by `Ref`. The printer's forms come from QC as kernel values (`of_value`).

use std::fmt::Write;

use crate::kernel::Value;

/// A tree: an atom, or a list in its `Blocks`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ref {
    Nil,
    Bool(bool),
    Int(i64),
    /// A float, by its bits.
    Float(u64),
    Str(u32),
    Sym(u32),
    Node(u32),
}

impl Ref {
    pub const NIL: Ref = Ref::Nil;
    pub const FALSE: Ref = Ref::Bool(false);
    pub const TRUE: Ref = Ref::Bool(true);
}

/// What a `Ref` is, with its contents.
pub enum Atom<'a> {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(&'a [u8]),
    Sym(&'a [u8]),
    Node(&'a [Ref]),
}

#[derive(Default)]
pub struct Blocks {
    texts: Vec<Vec<u8>>,
    nodes: Vec<Vec<Ref>>,
}

impl Blocks {
    pub fn int(&mut self, i: i64) -> Ref {
        Ref::Int(i)
    }
    pub fn float(&mut self, f: f64) -> Ref {
        Ref::Float(f.to_bits())
    }
    fn text(&mut self, b: &[u8]) -> u32 {
        self.texts.push(b.to_vec());
        self.texts.len() as u32 - 1
    }
    pub fn string(&mut self, b: &[u8]) -> Ref {
        Ref::Str(self.text(b))
    }
    pub fn symbol(&mut self, b: &[u8]) -> Ref {
        Ref::Sym(self.text(b))
    }
    pub fn node_of(&mut self, items: &[Ref]) -> Ref {
        self.nodes.push(items.to_vec());
        Ref::Node(self.nodes.len() as u32 - 1)
    }
    /// The number of lists made so far.
    pub fn nodes(&self) -> u32 {
        self.nodes.len() as u32
    }

    pub fn atom(&self, r: Ref) -> Atom<'_> {
        match r {
            Ref::Nil => Atom::Nil,
            Ref::Bool(t) => Atom::Bool(t),
            Ref::Int(i) => Atom::Int(i),
            Ref::Float(f) => Atom::Float(f64::from_bits(f)),
            Ref::Str(s) => Atom::Str(&self.texts[s as usize]),
            Ref::Sym(s) => Atom::Sym(&self.texts[s as usize]),
            Ref::Node(n) => Atom::Node(&self.nodes[n as usize]),
        }
    }
    pub fn list(&self, r: Ref) -> Option<&[Ref]> {
        if let Ref::Node(n) = r { Some(&self.nodes[n as usize]) } else { None }
    }
    pub fn sym(&self, r: Ref) -> Option<&str> {
        if let Atom::Sym(s) = self.atom(r) { std::str::from_utf8(s).ok() } else { None }
    }
    /// A list headed by a symbol: its name and the rest.
    pub fn form(&self, r: Ref) -> Option<(&str, &[Ref])> {
        let (&head, args) = self.list(r)?.split_first()?;
        Some((self.sym(head)?, args))
    }

    /// The tree of a kernel value: `#t` and `#f` are booleans, other symbols names.
    pub fn of_value(&mut self, v: &Value) -> Ref {
        match v {
            Value::Int(i) => Ref::Int(*i),
            Value::Float(f) => Ref::Float(f.to_bits()),
            Value::Sym(s) if s.as_str() == "#t" => Ref::TRUE,
            Value::Sym(s) if s.as_str() == "#f" => Ref::FALSE,
            Value::Sym(s) => self.symbol(s.as_bytes()),
            Value::Pair(_) => {
                let mut items = Vec::new();
                let mut rest = v;
                while let Value::Pair(p) = rest {
                    items.push(self.of_value(&p.0));
                    rest = &p.1;
                }
                self.node_of(&items)
            }
            Value::Nil | Value::Obj(_) => Ref::Nil,
        }
    }

    /// The tree's text: lists in parentheses, strings as literals.
    pub fn write(&self, r: Ref, out: &mut String) {
        match self.atom(r) {
            Atom::Nil => out.push_str("nil"),
            Atom::Bool(t) => out.push_str(if t { "#t" } else { "#f" }),
            Atom::Int(i) => _ = write!(out, "{i}"),
            Atom::Float(f) => _ = write!(out, "{f:?}"),
            Atom::Sym(s) => out.push_str(&String::from_utf8_lossy(s)),
            Atom::Str(s) => _ = write!(out, "{:?}", String::from_utf8_lossy(s)),
            Atom::Node(items) => {
                out.push('(');
                for (i, &x) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    self.write(x, out);
                }
                out.push(')');
            }
        }
    }
}
