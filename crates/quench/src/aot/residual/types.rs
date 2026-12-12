//! The ECMAScript Types a kind's values may have, a bit each: a strict comparison of values no Type of which is shared
//! is false, and a loose one of `null` with a value never absent is too (`ops::decided_comparison`).
use super::kinds::Val;

/// ECMAScript's Types, a bit each, of which a kind's values may have some (`types`).
const NUMBER_TYPE: u8 = 1 << 0;
const STRING_TYPE: u8 = 1 << 1;
const BOOLEAN_TYPE: u8 = 1 << 2;
const OBJECT_TYPE: u8 = 1 << 3;
const NULL_TYPE: u8 = 1 << 4;
const UNDEFINED_TYPE: u8 = 1 << 5;

/// The Types (`NUMBER_TYPE`..) the values of `kind` may have, where the kind bounds them.
pub(super) fn types(kind: &Val) -> Option<u8> {
    Some(present_types(kind)? | absent_types(kind))
}

/// The Types other than Null and Undefined the values of `kind` may have, where the kind bounds them.
fn present_types(kind: &Val) -> Option<u8> {
    Some(match kind {
        kind if kind.rank().is_some() => NUMBER_TYPE,
        Val::Optional(..) => NUMBER_TYPE,
        kind if kind.string() => STRING_TYPE,
        Val::NullishStr => STRING_TYPE,
        Val::Bool(_) | Val::Boolean => BOOLEAN_TYPE,
        Val::Object(_) | Val::Ref(_) | Val::Union(..) | Val::Nullish(Some(_)) => OBJECT_TYPE,
        // A function is an object.
        Val::Closure(_) | Val::Closures(..) => OBJECT_TYPE,
        Val::Null | Val::Undefined | Val::Nullish(None) => 0,
        _ => return None,
    })
}

/// Which of Null and Undefined the values of `kind` may have.
fn absent_types(kind: &Val) -> u8 {
    match kind {
        Val::Null | Val::Ref(_) => NULL_TYPE,
        Val::Undefined => UNDEFINED_TYPE,
        Val::Nullish(_) | Val::Union(_, true) | Val::NullishStr | Val::Closures(_, true) => {
            NULL_TYPE | UNDEFINED_TYPE
        }
        Val::Optional(_, null) => UNDEFINED_TYPE | (NULL_TYPE * u8::from(*null)),
        _ => 0,
    }
}

/// Whether a kind's values are never `undefined` or `null`.
pub(super) fn never_absent(kind: &Val) -> bool {
    types(kind).is_some_and(|types| types & (NULL_TYPE | UNDEFINED_TYPE) == 0)
}
