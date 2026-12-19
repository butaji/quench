//! The names a chunk binds exactly once. A lambda that is the one `set!`, `define` or `letrec*`
//! binding of a name is that name's value for every call through it, so a call of the name inside
//! the lambda is the lambda itself (`call.rs` jumps to its start), and the uniqueness pass
//! (`expand/unique.rs`) knows its parameters at every call. A name bound twice, or in quoted data,
//! counts as bound more often: that only costs the jump and the in-place updates.

use std::collections::{HashMap, HashSet};

use crate::block::{Blocks, Ref};

/// The names that `forms`, and everything nested in them, bind by exactly one `set!`, `define` or
/// `letrec*` binding.
pub fn assigned_once(b: &Blocks, forms: &[Ref]) -> HashSet<String> {
    bindings(b, forms).into_iter().filter(|&(_, n)| n == 1).map(|(name, _)| name).collect()
}

/// How often `forms`, and everything nested in them, bind each name by `set!`, `define` or
/// `letrec*`: a name absent here is never assigned once bound by `let` or as a parameter.
pub fn bindings(b: &Blocks, forms: &[Ref]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for &f in forms {
        count(b, f, &mut counts);
    }
    counts
}

fn count(b: &Blocks, e: Ref, counts: &mut HashMap<String, usize>) {
    let Some(items) = b.list(e) else { return };
    let targets: Vec<Ref> = match b.form(e) {
        Some(("set!" | "define", [target, ..])) => vec![*target],
        Some(("letrec*", [bindings, ..])) => b.list(*bindings).unwrap_or_default().iter().filter_map(|&x| b.list(x)?.first().copied()).collect(),
        _ => Vec::new(),
    };
    for name in targets.into_iter().filter_map(|t| name_of(b, t)) {
        *counts.entry(name).or_default() += 1;
    }
    for &i in items {
        count(b, i, counts);
    }
}

/// The name a `set!` target or a `define` head names: `x`, or `(x params...)`.
fn name_of(b: &Blocks, target: Ref) -> Option<String> {
    let name = match b.list(target) {
        Some(sig) => *sig.first()?,
        None => target,
    };
    b.sym(name).map(str::to_owned)
}
