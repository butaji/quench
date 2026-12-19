//! The names a chunk assigns exactly once. A lambda that is the one `set!` (or `define`) of a name
//! is that name's value for every call through it, so a call of the name inside the lambda is the
//! lambda itself (`call.rs` jumps to its start). A name assigned twice, or in quoted data, counts
//! as assigned more often: that only costs the jump.

use std::collections::{HashMap, HashSet};

use crate::block::{Blocks, Ref};

/// The names that `forms`, and everything nested in them, assign by exactly one `set!` or `define`.
pub fn assigned_once(b: &Blocks, forms: &[Ref]) -> HashSet<String> {
    let mut counts = HashMap::new();
    for &f in forms {
        count(b, f, &mut counts);
    }
    counts.into_iter().filter(|&(_, n)| n == 1).map(|(name, _)| name).collect()
}

fn count(b: &Blocks, e: Ref, counts: &mut HashMap<String, usize>) {
    let Some(items) = b.list(e) else { return };
    if let Some(("set!" | "define", [target, ..])) = b.form(e) {
        if let Some(name) = name_of(b, *target) {
            *counts.entry(name).or_default() += 1;
        }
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
