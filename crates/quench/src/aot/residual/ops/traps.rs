//! The operations nothing runs past: a trap the image leaves to the engine's exact fallback, and a field read of
//! `null` or `undefined`, which faults.
use super::*;

/// Whether `instruction` is an operation the image leaves to the engine where the run has an exact fallback: it
/// restarts as the engine's run there (`Emitter::trap`), so nothing runs past it. An indexed read of a run-time
/// string, or of an object of classes (whose elements are fields no class lays out, or a `null` base's TypeError); a
/// throw of a value other than an error record, which no handler of the image catches as one; a read of a field some
/// classes of a union hold as a method and some as a field (`union::load_field`).
pub(super) fn traps(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    // A trap needs the run's exact fallback (`heap::assume`): without one, nothing traps, whatever the operands.
    if !super::super::heap::fallback() {
        return false;
    }
    let element = is_get_index_opcode(instruction)
        && operand(cx, state, instruction.operand_b()).is_ok_and(|base| {
            matches!(
                base,
                Val::Str | Val::Object(_) | Val::Ref(_) | Val::Union(..) | Val::Nullish(Some(_))
            )
        });
    let thrown = || {
        quench_runtime::staged::Operation::is_throw(instruction)
            && !matches!(
                state.get(usize::from(instruction.register_a())),
                Some(Val::Failure | Val::Unset) | None
            )
    };
    (element
        || thrown()
        || mixed_union_read(cx, state, instruction)
        || primitive_store(cx, state, instruction))
        && super::super::heap::assume()
}

/// Whether `instruction` reads a field of a union whose classes disagree on it (`union::load_field` declines).
fn mixed_union_read(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) =
        super::super::heap::field_lookup_if_role(instruction)
    else {
        return false;
    };
    let classes = match base
        .register_index()
        .and_then(|at| state.get(usize::from(at)))
    {
        Some(Val::Union(classes, _)) => classes.get(),
        _ => return false,
    };
    let name = cx.program.atoms.get(atom as usize);
    is_get_field_opcode(instruction)
        && super::super::union::load_field(cx.facts, &classes, atom, name).is_err()
}

/// Whether `instruction` stores a field of a dynamic word that holds no object: a primitive's, which no later read
/// sees, or `null`'s TypeError.
fn primitive_store(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::OWN_FIELD_WRITE)
        && super::super::heap::store_target(cx, state, instruction)
            .is_ok_and(|target| target.primitive_word())
}

/// Whether `instruction` reads a field of a value the solve holds `null` or `undefined` (`heap::load_field`'s nullish
/// arm, whose read of word 0 faults): it raises its TypeError there, and nothing runs past it.
pub(super) fn faults(state: &[Val], instruction: WideInstruction) -> bool {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) =
        super::super::heap::field_lookup_if_role(instruction)
    else {
        return false;
    };
    is_get_field_opcode(instruction)
        && base
            .register_index()
            .and_then(|register| state.get(usize::from(register)))
            .is_some_and(Val::absent)
}
