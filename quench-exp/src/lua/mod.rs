//! Lua 5.4 source to its syntax tree, built in the Block store.
//!
//! The tree is Blocks (`block`): a node is `(tag line kid...)`, its head a `Head`; the tags and their
//! children, in order (Str: a string atom; a list's or names' items follow its line):
//!
//! ```text
//! chunk      block
//! block      stat*
//! local      names exprs                         (names: a "names" node of Str)
//! attrib     Str(name) Str("const"|"close")      (a local's name in "names" when it has an attrib)
//! assign     targets exprs                       (targets/exprs: "list" nodes)
//! callstat   call                                (a "call" or "method" node)
//! if         cond block (cond block)* [block]    (pairs of test and body; an odd last is the else)
//! while      cond block
//! repeat     block cond
//! fornum     Str start limit step|Nil block
//! forin      names exprs block
//! function   target func                         (target: a "name" or "index" expr)
//! localfunc  Str func
//! return     exprs
//! break
//! goto       Str
//! label      Str
//! do         block
//! nil | true | false | vararg
//! int        Int
//! float      Float
//! str        Str
//! func       names Bool(vararg) block Str(name)   (name: as written, empty when anonymous)
//! name       Str
//! index      obj key
//! call       f exprs
//! method     obj Str exprs
//! + - * / // % ^ .. == ~= < <= > >= & | ~ << >>   l r   (a binary operator is its node's tag)
//! and        l r
//! or         l r
//! neg | not | len | bnot   e                     (unary - not # ~)
//! table      list(items) list(field)             (field: a "field" node: key value)
//! paren      e
//! ```

mod expr;
mod lex;
pub mod load;
mod parse;
mod string;
mod tokens;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod awfy_tests;

use crate::block::{Blocks, Ref};

/// Parses a chunk into `b`. Errors read as lua5.4's: `chunkname:line: message near 'token'`.
pub fn parse(b: &mut Blocks, src: &[u8], chunkname: &str) -> Result<Ref, String> {
    parse::Parser::new(b, src, chunkname)?.chunk()
}

/// A tree as an s-expression without lines: `(tag kid ...)`, strings quoted.
pub fn sexp(b: &Blocks, r: Ref) -> String {
    let mut out = String::new();
    b.write(r, LINE_KIDS, &mut out);
    out
}

/// Children every Lua node starts with: its line.
const LINE_KIDS: usize = 1;
