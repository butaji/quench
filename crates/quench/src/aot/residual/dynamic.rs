//! A value whose kind paths disagree on (`Val::Dynamic`): one word that says what it holds, as an engine's boxed value
//! does. Where a join of two kinds has no other arm (an `sc_Pair`'s `car`, a pair on some paths and a symbol, a Number
//! or `null` on others), each kind boxes into the word at the join (`Emitter::conform`), and a use that needs one kind
//! reads the word's tag: a `typeof` test answers from it, and a use of one kind checks it, the run restarting as the
//! engine's where it holds another (`heap::assume`), so the check is an exact fallback, made once per use.
//!
//! The word's encoding and its rows are `staged::residual_word`'s.
use super::kinds::Val;
use std::cell::Cell;

std::thread_local! {
    /// Whether joins box (`joined`): only once the solve over copies has failed (`kinds::analyze`), so a program the
    /// copies make monomorphic keeps its unboxed kinds.
    static ADMITTED: Cell<bool> = const { Cell::new(false) };
}

/// Sets whether joins box, for the solves that follow.
pub(super) fn admit(admitted: bool) {
    ADMITTED.with(|cell| cell.set(admitted));
}

/// Whether joins box.
pub(super) fn admitted() -> bool {
    ADMITTED.with(Cell::get)
}

/// Whether a value of `kind` boxes into a dynamic word: a Number, a boolean, `null`, `undefined`, a string, an object
/// of known classes, or a dynamic word. A kind whose word holds two values alike (`undefined` and `null` as 0, a hole
/// as NaN) does not: the box could not tell them apart.
pub(super) fn boxable(kind: &Val) -> bool {
    match kind {
        Val::Dynamic(_)
        | Val::Null
        | Val::Undefined
        | Val::Bool(_)
        | Val::Boolean
        | Val::Object(_)
        | Val::Ref(_)
        | Val::Union(_, false) => true,
        Val::Wrapped(_) => false,
        kind => kind.string() || kind.rank().is_some(),
    }
}

/// The classes of the objects a boxable kind may hold.
pub(super) fn classes(kind: &Val) -> Vec<u32> {
    match kind {
        Val::Dynamic(classes) | Val::Union(classes, _) => classes.get().to_vec(),
        kind => kind.class().into_iter().collect(),
    }
}

/// The join of two kinds no other arm of `Val::merged` joins: a dynamic word of both's classes, where joins box and
/// both kinds do.
pub(super) fn joined(left: &Val, right: &Val) -> Option<Val> {
    if !(admitted() && boxable(left) && boxable(right)) {
        return None;
    }
    let mut held = classes(left);
    held.extend(classes(right));
    held.sort_unstable();
    held.dedup();
    Some(Val::Dynamic(held.into()))
}

/// The join of a dynamic word with any kind, ahead of every other arm of `Val::merged`: the word, where the kind boxes
/// into it, else `Top`. `None` where neither is a word.
pub(super) fn into_word(left: &Val, right: &Val) -> Option<Val> {
    (matches!(left, Val::Dynamic(_)) || matches!(right, Val::Dynamic(_)))
        .then(|| joined(left, right).unwrap_or(Val::Top))
}
