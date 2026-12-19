//! QuenchCode is pure: a program never writes. A value is updated by making the updated value
//! (`assoc`, `conj`; `unique.rs` makes that an in-place write where no one else can see it), a
//! loop is a tail call or a fold, and state is a value threaded through them. Effects belong to
//! the object language the programs generate, not to QuenchCode.
//!
//! `(pure form...)` holds its forms to that (a file wrapped in it stays so wherever it is
//! concatenated), and splices them into the program: an operation whose name ends in `!`
//! (`set!`, `put!`, `cell-set!`, `depend!`) or a `while` there is a compile error. The wrapper is
//! the transition: once every program is pure, purity is the default and the wrapper goes.

use super::R;
use crate::block::{Blocks, Head, Kind, Ref};

/// The marker of a writing operation's name.
const WRITE_SUFFIX: char = '!';

/// How to say `op` purely.
fn rewrite(op: &str) -> &'static str {
    match op {
        "set!" => "bind a new name with let, or pass the new value to a tail call",
        "put!" => "make the updated table with (assoc t k v) or (conj l v)",
        "while" => "recur with a tail call, or fold",
        _ => "return the new state as a value",
    }
}

/// The first write in `e`.
fn first_write(b: &Blocks, e: Ref) -> Option<&str> {
    if e.kind() == Kind::Sym {
        return b.sym(e).filter(|s| s.ends_with(WRITE_SUFFIX) || e == Ref::head(Head::While));
    }
    let items = b.list(e)?;
    if b.quoted(e).is_some() {
        return None;
    }
    items.iter().find_map(|&x| first_write(b, x))
}

/// The name of top-level form `f` when it defines one.
fn defined(b: &Blocks, f: Ref) -> &str {
    let target = match b.list(f) {
        Some(&[d, t, ..]) if d == Ref::head(Head::Define) => t,
        _ => return "a top-level form",
    };
    let name = b.list(target).and_then(|sig| sig.first().copied()).unwrap_or(target);
    b.sym(name).unwrap_or("a definition")
}

/// Checks the forms of each `(pure ...)`; returns the program with them spliced in.
pub fn check(b: &Blocks, forms: Vec<Ref>) -> R<Vec<Ref>> {
    let mut out = Vec::with_capacity(forms.len());
    let mut bad = Vec::new();
    for f in forms {
        match b.list(f) {
            Some(&[h, ref body @ ..]) if h == Ref::head(Head::Pure) => {
                bad.extend(body.iter().filter_map(|&d| first_write(b, d).map(|op| format!("{} writes with {op}: {}", defined(b, d), rewrite(op)))));
                out.extend_from_slice(body);
            }
            _ => out.push(f),
        }
    }
    if !bad.is_empty() {
        return Err(format!("qc: a pure program does not write:\n  {}", bad.join("\n  ")));
    }
    Ok(out)
}
