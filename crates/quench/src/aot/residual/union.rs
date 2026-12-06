//! Objects of a closed set of classes (`Val::Union`) and elements read at an index of a
//! bounded range (`Val::Int`) in a residual program. The set of classes a value may be of is a fact of the
//! closed program the analysis joins (Futamura: the polymorphic site specialized to the classes
//! that reach it), so a field the classes keep at one place reads with one load, and a method
//! call picks its callee by the object's class word among direct calls: no lookup, no cache, no
//! miss path. A class whose objects flow into a union carries its class in its first word
//! (`tagged`); the rest keep their layout.
use super::heap::{FIELD_BYTES, Facts};
use super::kinds::{Analysis, Context, FunctionKinds, Val, register};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{FieldBase, FieldLookup, Register, WideInstruction};
use quench_runtime::staged::meaning_residual::is_get_field_opcode;
use quench_runtime::vm::native_rows::object_prototype_has;
mod arrays;
mod fields;
mod layout;
mod methods;

pub(super) use self::arrays::{
    last_distinct, link_arrays, masked_element, union_site, union_values,
};
pub(super) use self::fields::{load_field, store_field};
pub(super) use self::layout::align_fields;
pub(super) use self::methods::{Target, call, callees, not_callable, targets, thrown_by};

/// The join of objects of classes `a` and `b`: one class's object, or their union.
pub(super) fn union(a: &[u32], b: &[u32]) -> Val {
    let mut classes: Vec<u32> = a.iter().chain(b).copied().collect();
    classes.sort_unstable();
    classes.dedup();
    match classes.as_slice() {
        [class] => Val::Object(*class),
        _ => Val::Union(classes.into(), false),
    }
}

/// The join of objects of classes `a` and `b`, either of which may be `null` or `undefined` where `absent` says so:
/// one class's maybe-absent object (`Val::Nullish`), or a maybe-absent union.
pub(super) fn nullable(a: &[u32], b: &[u32], absent: bool) -> Val {
    match (union(a, b), absent) {
        (joined, false) => joined,
        (Val::Object(class), true) => Val::Nullish(Some(class)),
        (Val::Union(classes, _), true) => Val::Union(classes, true),
        (other, true) => other,
    }
}

/// Whether each of `parts` is held as `whole` is: its numeric rank, or a pointer (`undefined` among maybe-`undefined`
/// objects their 0).
pub(super) fn alike(parts: &[Val], whole: &Val) -> bool {
    parts
        .iter()
        .all(|part| *part == Val::Unset || held_as(part, whole))
}

/// Whether `part` is held as `whole` is: in the same word, as `undefined` among `whole`'s objects (their word 0), or as
/// a hole-carrying `whole` holds it (`holed`).
fn held_as(part: &Val, whole: &Val) -> bool {
    same_word(part, whole)
        // A hole of `new Array(n)` among objects is their word 0 (`Emitter::holes`).
        || (*part == Val::Undefined && whole.holds_undefined())
        || holed(part, whole)
}

/// Whether `part` and `whole` are held in the same word: one numeric rank, both pointers, both booleans, or one value.
fn same_word(part: &Val, whole: &Val) -> bool {
    (part.rank().is_some() && part.rank() == whole.rank())
        || (part.is_pointer() && whole.is_pointer())
        || (*part == Val::Boolean && *whole == Val::Boolean)
        || (part.whole() && part == whole)
}

/// Whether `part` is held as the hole-carrying `whole` is: an int32 or `undefined` of an `Optional`, a binary64 or
/// `undefined` of a `NumberOptional`, each a binary64 with its hole NaN.
fn holed(part: &Val, whole: &Val) -> bool {
    match whole {
        Val::Optional(..) => {
            part.rank() == Some(super::kinds::RANK_INT32)
                || matches!(part, Val::Undefined | Val::Optional(..))
        }
        Val::NumberOptional(_) => {
            part.rank().is_some()
                || matches!(
                    part,
                    Val::Undefined | Val::Optional(..) | Val::NumberOptional(_)
                )
        }
        _ => false,
    }
}

/// Every kind the solved functions and the facts hold, except the values the growing arrays hold (`Facts::grown`).
fn held_kinds<'a>(
    functions: &'a [Option<FunctionKinds>],
    facts: &'a Facts,
) -> impl Iterator<Item = &'a Val> + 'a {
    let kinds = functions.iter().flatten().flat_map(|kinds| {
        kinds
            .params
            .iter()
            .chain([&kinds.this, &kinds.returns])
            .chain(kinds.states.iter().flatten().flatten())
    });
    let held = facts
        .classes
        .iter()
        .chain(&facts.methods)
        .flatten()
        .map(|(_, kind)| kind)
        .chain(facts.arrays.iter().flat_map(|(_, elements)| elements))
        .chain(facts.env.iter().flatten());
    kinds.chain(held)
}

/// The classes whose objects carry their class in their first word: those of every union the
/// solved kinds hold, so a method call on the union reads it (sorted).
pub(super) fn tagged(functions: &[Option<FunctionKinds>], facts: &Facts) -> Vec<u32> {
    let mut classes: Vec<u32> = held_kinds(functions, facts)
        .filter_map(|kind| match kind {
            Val::Union(classes, _) => Some(classes.get().to_vec()),
            _ => None,
        })
        .flatten()
        .collect();
    classes.sort_unstable();
    classes.dedup();
    classes
}
