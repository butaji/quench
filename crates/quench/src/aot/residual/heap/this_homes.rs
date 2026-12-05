//! The fields of `this` an activation keeps in its homes: what each holds at entry and after a call, what a store
//! through `this` leaves to publish, and what a read of a field forwards.
use super::super::kinds::{self, Context, Val};
use super::environments::{field_homes, forget_captures};
use super::facts::Facts;
use super::fields::written_object;
use quench_runtime::bytecode::{Traits, WideInstruction};

/// The homes a field of `this` takes in an activation: its kind, then whether this activation stored it.
pub(super) const FIELD_HOMES: usize = 2;

/// The offset, from a field's kind home, of its stored flag (`Val::Bool(true)` once this activation stored it).
pub(super) const STORED_HOME: usize = 1;

/// A call or construction leaves this activation: what it wrote of `this` is published first (`publish`), as the
/// callee may read it, and what it knew of its captures and `this`'s fields is what the heap holds after it.
pub(in crate::aot::residual) fn called_out(cx: &Context<'_>, state: &mut [Val], facts: &mut Facts) {
    // A call may pop any array a `pop` shrinks (`Facts::popped`): no bound of one holds past it.
    for kind in state.iter_mut() {
        let holder = match kind {
            Val::Below(bound, _) | Val::Length(bound) if facts.popped.contains(&bound.site) => {
                bound.holder
            }
            _ => continue,
        };
        kinds::unbind(std::slice::from_mut(kind), usize::from(holder));
    }
    publish(cx, state, facts);
    forget_captures(cx, state);
    let Some(class) = this_class(cx) else {
        return;
    };
    for (at, atom) in cx.bodies.this_fields(cx.function).iter().enumerate() {
        let home = field_home(cx, at);
        kinds::unbind(state, home);
        if let Some(home) = state.get_mut(home) {
            *home = facts
                .field(class, *atom)
                .map_or(Val::Unset, |(_, kind)| kind.clone());
        }
    }
}

/// The fields of `this` that `code` reads or writes by name, sorted: each has two homes past the captures'
/// (`this_home`).
pub(in crate::aot::residual) fn this_fields(code: &[WideInstruction]) -> Vec<u32> {
    let mut atoms: Vec<u32> = code
        .iter()
        .filter_map(|instruction| this_atom(*instruction))
        .collect();
    atoms.sort_unstable();
    atoms.dedup();
    atoms
}

/// The field lookup carried by `instruction` when its opcode has `ImmediateRole::FieldLookup`.
pub(in crate::aot::residual) fn field_lookup_if_role(
    instruction: WideInstruction,
) -> Option<quench_runtime::bytecode::FieldLookup> {
    (instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup)
        .then(|| instruction.field_lookup())
        .flatten()
}

/// The field of `this` that `instruction` reads or writes by name.
pub(in crate::aot::residual) fn this_atom(instruction: WideInstruction) -> Option<u32> {
    if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
        return written_object(instruction)
            .is_none()
            .then(|| instruction.atom_index());
    }
    match field_lookup_if_role(instruction)? {
        quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }
            if base == quench_runtime::bytecode::FieldBase::THIS =>
        {
            Some(atom)
        }
        _ => None,
    }
}

/// The class of the object this activation runs on, whose fields it keeps in its homes (`this_home`).
fn this_class(cx: &Context<'_>) -> Option<u32> {
    match cx.this {
        Val::Object(class) => Some(*class),
        _ => None,
    }
}

/// The first home of field `at` of `this` (`this_fields`): its kind, the stored flag after it.
fn field_home(cx: &Context<'_>, at: usize) -> usize {
    field_homes(cx) + FIELD_HOMES * at
}

/// The home where the analysis keeps what field `atom` of `this` holds in this activation: at entry and after a call,
/// the heap's kind of the field; after a store, the value stored. The home after it says whether this activation
/// stored the field since it last published it (`Val::Bool(true)`), or not (`Val::Unset`). A store through `this` is
/// published (joined into the heap's field) only where another can read it, at a call, a return, or a read of the
/// field through another reference (`publish`), so a value the activation overwrites first (a counter past its
/// bound before the wrap) is no value of the heap's.
pub(in crate::aot::residual) fn this_home(cx: &Context<'_>, atom: u32) -> Option<usize> {
    this_class(cx)?;
    let at = cx
        .bodies
        .this_fields(cx.function)
        .iter()
        .position(|field| *field == atom)?;
    Some(field_home(cx, at))
}

/// The homes of `this`'s fields a function's entry starts with: each field's kind in the heap, not yet stored.
pub(in crate::aot::residual) fn entry_fields(
    facts: &Facts,
    this: &Val,
    fields: &[u32],
) -> Vec<Val> {
    let Val::Object(class) = this else {
        return Vec::new();
    };
    fields
        .iter()
        .flat_map(|atom| {
            let kind = facts
                .field(*class, *atom)
                .map_or(Val::Unset, |(_, kind)| kind.clone());
            [kind, Val::Unset]
        })
        .collect()
}

/// Joins what this activation stored of `this`'s fields since it last published them into the heap's fields.
pub(in crate::aot::residual) fn publish(cx: &Context<'_>, state: &mut [Val], facts: &mut Facts) {
    let Some(class) = this_class(cx) else {
        return;
    };
    for (at, atom) in cx.bodies.this_fields(cx.function).iter().enumerate() {
        let home = field_home(cx, at);
        if state.get(home + STORED_HOME) == Some(&Val::Bool(true)) {
            facts.store_field(class, *atom, &state[home]);
            state[home + STORED_HOME] = Val::Unset;
        }
    }
}

/// The value a read of field `atom` of `this` defines, `heap` the field's kind in the heap: what the activation
/// keeps in the field's home where both are int32s (one word representation, the narrower range), else the heap's.
pub(in crate::aot::residual) fn forwarded(
    cx: &Context<'_>,
    state: &mut [Val],
    atom: u32,
    heap: Val,
) -> Val {
    let Some(home) = this_home(cx, atom) else {
        return heap;
    };
    let int32 =
        |kind: &Val| kind.rank() == Some(kinds::RANK_INT32) && !matches!(kind, Val::Wrapped(_));
    match state.get(home) {
        Some(kept) if int32(kept) && int32(&heap) => kept.clone(),
        // A home that holds nothing yet (an entry before the heap knows the field) learns the heap's kind; one that
        // holds a store keeps it, for its publication.
        Some(Val::Unset) => {
            state[home] = heap.clone();
            heap
        }
        _ => heap,
    }
}
