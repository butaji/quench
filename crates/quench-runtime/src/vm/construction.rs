use super::*;

#[path = "array_construction.rs"]
mod array_construction;
mod closure_creation;
mod closure_scope;
mod construct_dispatch;
#[cfg(test)]
#[path = "derived_construct_tests.rs"]
mod derived_construct_tests;
mod function_names;
mod inline_construct;
mod native_construct;
mod prototype_lookup;
mod realm_records;
mod shortcut;

/// The shapes an ordinary closure's own properties step through as `Vm::closure_in_realm`
/// defines them, each with its final attributes: `length`, then `name`, then for a
/// constructor `prototype`, paired with its prototype object's shape once `constructor` is
/// defined. Recorded from the first such closure built property by property; a later one
/// is allocated with its values under them (`Vm::finished_closure_object`).
#[derive(Clone, Copy)]
pub(super) struct ClosureShapes {
    length: u32,
    name: u32,
    prototype: Option<(u32, u32)>,
}

/// A `super(...)` pushed in place (`Vm::inline_super_construct_target`): the parent's program,
/// function and environment, the `new.target` it constructs with, the `this` its frame starts
/// with (the receiver made from `new.target` for a base parent, `undefined` for a derived one,
/// which binds its own), and the completion of its pending call.
pub struct SuperConstruction {
    pub target: (ProgramId, u32, Value),
    pub new_target: Value,
    pub this: Value,
    pub completion: CallCompletion,
}

/// What a recorded ordinary closure of one nested function in one realm is made of, apart
/// from its environment (`Vm::closure_in_realm`): its own properties' values under their
/// named shape, its `[[Prototype]]`, its kind, and for a constructor its prototype object's
/// parent and the shape `constructor` gives it.
#[derive(Clone, Copy)]
pub struct ClosureTemplate {
    program: ProgramId,
    function: u32,
    realm: Value,
    function_prototype: Value,
    /// The closure object's headers (`InlineObjectHeader`) under its named shape: inline, for
    /// own properties that fit its inline slots (`finished_closure_fits`), else over a run.
    header: crate::heap::InlineObjectHeader,
    run_header: crate::heap::InlineObjectHeader,
    length: Value,
    name: Value,
    kind: FunctionKind,
    /// The prototype object's header: its parent, under the shape `constructor` gives it.
    prototype: Option<crate::heap::InlineObjectHeader>,
    /// What the closures read of the activation that makes them (`MakerReads`): an
    /// environment activation makes those reading nothing of its own environment over
    /// another (`Vm::maker_free_closure`).
    maker_reads: crate::bytecode::MakerReads,
    /// Whether the function's closures are call-only where the lane makes them
    /// (`Value::known_closure`), which no template makes.
    call_only: bool,
    /// The environment of no slots that `MakerReads::Outer` closures of one maker share: the
    /// maker's parent and it. Cleared at each collection (`forget_outer_environments`).
    outer_environment: Option<(Value, Value)>,
}

/// The closure template slot of a program's function: functions of different programs share
/// ids, so the program is mixed in by a multiplicative hash (the 32-bit golden ratio).
#[inline]
fn closure_template_index(program: ProgramId, function: u32) -> usize {
    const PROGRAM_MIX: u32 = 0x9E37_79B9;
    (function ^ program.raw().wrapping_mul(PROGRAM_MIX)) as usize & (CLOSURE_TEMPLATES - 1)
}

/// A closure's own `length` and `name`, which the recorded shapes add first; its `prototype`,
/// when it has one, follows them.
const FINISHED_CLOSURE_NAMED_SLOTS: usize = 2;

/// A closure's own properties: `length` and `name`, then its `prototype` when it has one.
const FINISHED_CLOSURE_SLOTS: usize = FINISHED_CLOSURE_NAMED_SLOTS + 1;

/// Whether a closure's own properties fit its inline slots.
#[inline]
fn finished_closure_fits(prototype: Option<Value>) -> bool {
    FINISHED_CLOSURE_NAMED_SLOTS + usize::from(prototype.is_some())
        <= crate::value_vec::INLINE_PROPERTY_COUNT
}

/// The inline slots of a closure whose own properties fit them (`finished_closure_fits`).
fn finished_closure_slots(
    named: &[Value; FINISHED_CLOSURE_NAMED_SLOTS],
    prototype: Option<Value>,
) -> [Value; crate::value_vec::INLINE_PROPERTY_COUNT] {
    debug_assert!(finished_closure_fits(prototype));
    let mut slots = [Value::UNDEFINED; crate::value_vec::INLINE_PROPERTY_COUNT];
    slots[..FINISHED_CLOSURE_NAMED_SLOTS].copy_from_slice(named);
    if let (Some(prototype), Some(slot)) = (prototype, slots.get_mut(FINISHED_CLOSURE_NAMED_SLOTS))
    {
        *slot = prototype;
    }
    slots
}
