//! A Block as s-expression text: `(head kid ...)`, strings quoted with escapes, `#t`/`#f`, `nil`.
//! The QuenchCode reader reads the text back as the same Block.

use super::read::Atom;
use super::{Blocks, Ref};
use std::fmt::Write;

impl Blocks {
    /// Writes `r`, leaving out each node's first `skip` children (Lua's lines).
    pub fn write(&self, r: Ref, skip: usize, out: &mut String) {
        match self.atom(r) {
            Atom::Node(n) => self.write_node(n, skip, out),
            Atom::Sym(s) => out.push_str(&String::from_utf8_lossy(s)),
            Atom::Str(s) => write_str(s, out),
            Atom::Int(i) => _ = write!(out, "{i}"),
            Atom::Float(f) => _ = write!(out, "{f:?}"),
            Atom::Bool(b) => out.push_str(if b { "#t" } else { "#f" }),
            Atom::Nil => out.push_str("nil"),
        }
    }

    fn write_node(&self, n: u32, skip: usize, out: &mut String) {
        out.push('(');
        if self.head(n) != Ref::NONE {
            self.write(self.head(n), skip, out);
        }
        for &k in self.kids(n).iter().skip(skip) {
            out.push(' ');
            self.write(k, skip, out);
        }
        out.push(')');
    }
}

fn write_str(bytes: &[u8], out: &mut String) {
    out.push('"');
    for &b in bytes {
        match b {
            b'"' | b'\\' => _ = write!(out, "\\{}", b as char),
            b'\n' => out.push_str("\\n"),
            b' '..=b'~' => out.push(b as char),
            _ => _ = write!(out, "\\x{b:02x}"),
        }
    }
    out.push('"');
}
