//! A term's type is its fact signature (spec decision 11): the facts of four kinds about it,
//! `type` (what it yields), `stage` (when it is known), `effect` (what evaluating it may do)
//! and `cost` (estimated instructions per evaluation). They are ordinary facts in lattices
//! declared as data (`declare`), so they rise and retire like any other fact. A block's inputs
//! are its parameters' signatures; an argument fits a parameter when its signature entails the
//! parameter's, kind by kind.

use crate::kernel::Machine;
use crate::term::T;

/// The fact kinds that make up a signature.
pub const KINDS: [&str; 4] = ["type", "stage", "effect", "cost"];

/// The signature of `t`: its fact of each kind, `None` where nothing is known.
pub fn signature(m: &mut Machine, t: T) -> [Option<T>; 4] {
    KINDS.map(|kind| {
        let kind = m.store.sym(kind);
        m.facts.get(t, kind)
    })
}

/// A term with signature `have` may stand where `need` is required: every kind `need` states
/// is known of `have` and sits under it.
pub fn entails(m: &mut Machine, have: [Option<T>; 4], need: [Option<T>; 4]) -> bool {
    KINDS.iter().zip(have).zip(need).all(|((kind, have), need)| {
        let kind = m.store.sym(kind);
        match (have, need) {
            (_, None) => true,
            (None, Some(_)) => false,
            (Some(have), Some(need)) => m.facts.leq(&mut m.store, kind, have, need),
        }
    })
}

/// `arg` fits the parameter `param` of a block.
pub fn fits(m: &mut Machine, arg: T, param: T) -> bool {
    let (have, need) = (signature(m, arg), signature(m, param));
    entails(m, have, need)
}

/// The lattices of the signature kinds that are the same for every language: binding times
/// (`static` known while specializing, under `dynamic`) and effects (the kernel's `Effect`
/// rows, under `any`). Type lattices come from each language; cost is a number (a constant
/// sits under `int`).
pub fn declare(m: &mut Machine) {
    const EDGES: [(&str, &str, &str); 7] = [
        ("stage", "static", "dynamic"),
        ("effect", "pure", "read"),
        ("effect", "read", "write"),
        ("effect", "alloc", "write"),
        ("effect", "write", "any"),
        ("effect", "fact", "any"),
        ("effect", "emit", "any"),
    ];
    for (kind, child, parent) in EDGES {
        let kind = m.store.sym(kind);
        let (child, parent) = (m.store.atom(child), m.store.atom(parent));
        m.facts.declare(kind, child, parent);
    }
}
