//! Lua 5.4 source to the Lua AST `Tree` (see `tree.rs` for the encoding).

mod expr;
mod lex;
pub mod load;
mod parse;
mod string;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod awfy_tests;

use crate::tree::{Build, Tree, Trees};
use std::fmt::Write;

/// Parses a chunk. Errors read as lua5.4's: `chunkname:line: message near 'token'`.
pub fn parse(src: &[u8], chunkname: &str) -> Result<Tree, String> {
    parse_into(&mut Trees, src, chunkname)
}

/// Parses a chunk straight into what `b` builds.
pub fn parse_into<B: Build>(b: &mut B, src: &[u8], chunkname: &str) -> Result<B::T, String> {
    parse::Parser::new(src, chunkname, b)?.chunk()
}

/// A tree as an s-expression, without lines: `(tag kid ...)` for a node, `(item ...)` for a list,
/// `"..."` for a string, `#t`/`#f` for booleans and `nil`.
pub fn sexp(t: &Tree) -> String {
    let mut out = String::new();
    write_sexp(&mut out, t);
    out
}

fn write_sexp(out: &mut String, t: &Tree) {
    match t {
        Tree::Node(tag, _, kids) => write_list(out, Some(tag), kids),
        Tree::List(items) => write_list(out, None, items),
        Tree::Sym(s) => out.push_str(s),
        Tree::Str(bytes) => write_str(out, bytes),
        Tree::Int(i) => _ = write!(out, "{i}"),
        Tree::Float(f) => _ = write!(out, "{f:?}"),
        Tree::Bool(b) => out.push_str(if *b { "#t" } else { "#f" }),
        Tree::Nil => out.push_str("nil"),
    }
}

fn write_list(out: &mut String, head: Option<&str>, items: &[Tree]) {
    out.push('(');
    let mut sep = "";
    if let Some(h) = head {
        out.push_str(h);
        sep = " ";
    }
    for item in items {
        out.push_str(sep);
        write_sexp(out, item);
        sep = " ";
    }
    out.push(')');
}

fn write_str(out: &mut String, bytes: &[u8]) {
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
