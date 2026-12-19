//! How often a chunk binds each name by `set!`, `define` or `letrec*`. A lambda that is the one
//! such binding of a name is that name's value for every call through it, so a call of the name
//! inside the lambda is the lambda itself (`call.rs` jumps to its start), and the uniqueness pass
//! (`expand/unique.rs`) knows its parameters at every call; a name never so bound keeps the value
//! its `let` or parameter gave it (`compile/forms.rs` shares its register). A name bound in quoted
//! data counts as bound: that only costs the jump, the in-place updates and a register.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use crate::block::{Blocks, Head, Ref};
use crate::hash::WordHasher;

/// Binding counts by name (an interned symbol).
pub type Bound = HashMap<Ref, u32, BuildHasherDefault<WordHasher>>;

/// How often `forms`, and everything nested in them, bind each name.
pub fn bindings(b: &Blocks, forms: &[Ref]) -> Bound {
    let mut counts = Bound::default();
    forms.iter().for_each(|&f| count(b, f, &mut counts));
    counts
}

fn count(b: &Blocks, e: Ref, counts: &mut Bound) {
    let Some(items) = b.list(e) else { return };
    match b.head_form(e) {
        Some((Head::Set | Head::Define, [target, ..])) => bump(b, *target, counts),
        Some((Head::Letrec, [bindings, ..])) => b.list(*bindings).unwrap_or_default().iter().filter_map(|&x| b.list(x)?.first().copied()).for_each(|t| bump(b, t, counts)),
        _ => {}
    }
    items.iter().for_each(|&i| count(b, i, counts));
}

/// Counts the name a `set!` target or a `define` head names: `x`, or `(x params...)`.
fn bump(b: &Blocks, target: Ref, counts: &mut Bound) {
    let name = b.list(target).map_or(Some(target), |sig| sig.first().copied());
    if let Some(n) = name.filter(|&n| b.sym(n).is_some()) {
        *counts.entry(n).or_default() += 1;
    }
}
