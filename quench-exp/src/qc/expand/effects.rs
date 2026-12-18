//! QuenchCode is pure: a program never writes. A value is updated by making the updated value
//! (`assoc`, `conj`; `unique.rs` makes that an in-place write where no one else can see it), a
//! loop is a tail call or a fold, and state is a value threaded through them. Effects belong to
//! the object language the programs generate, not to QuenchCode.
//!
//! `(pure)` holds the forms after it to that (a file that starts with it, wherever it is
//! concatenated): an operation whose name ends in `!` (`set!`, `put!`, `cell-set!`, `depend!`)
//! or a `while` there is a compile error. (The marker is the
//! transition: once every program is pure, purity is the default and the marker goes.)

use super::{R, head};
use crate::tree::Tree;

/// The marker of a pure program.
const PURE: &str = "pure";
/// The marker of a writing operation's name.
const WRITE_SUFFIX: char = '!';
/// The loop that only writes can drive.
const WHILE: &str = "while";

/// How to say `op` purely.
fn rewrite(op: &str) -> &'static str {
    match op {
        "set!" => "bind a new name with let, or pass the new value to a tail call",
        "put!" => "make the updated table with (assoc t k v) or (conj l v)",
        WHILE => "recur with a tail call, or fold",
        _ => "return the new state as a value",
    }
}

/// The first write in `e`.
fn first_write(e: &Tree) -> Option<&str> {
    match e {
        Tree::Sym(s) if s.ends_with(WRITE_SUFFIX) || s == WHILE => Some(s),
        Tree::List(items) if !matches!(head(e), Some(("quote", _))) => items.iter().find_map(first_write),
        _ => None,
    }
}

/// The name of the top-level definition `f`, if it is one.
fn defined(f: &Tree) -> &str {
    match head(f) {
        Some(("define", [Tree::List(sig), ..])) => match sig.first() {
            Some(Tree::Sym(n)) => n,
            _ => "a definition",
        },
        Some(("define", [Tree::Sym(n), ..])) => n,
        _ => "a top-level form",
    }
}

/// Checks the forms after `(pure)`; returns the program without the marker.
pub fn check(forms: Vec<Tree>) -> R<Vec<Tree>> {
    let marker = |f: &Tree| matches!(head(f), Some((PURE, [])));
    let Some(from) = forms.iter().position(marker) else { return Ok(forms) };
    let bad: Vec<String> = forms[from..]
        .iter()
        .filter_map(|f| first_write(f).map(|op| format!("{} writes with {op}: {}", defined(f), rewrite(op))))
        .collect();
    if !bad.is_empty() {
        return Err(format!("qc: a pure program does not write:\n  {}", bad.join("\n  ")));
    }
    Ok(forms.into_iter().filter(|f| !marker(f)).collect())
}
