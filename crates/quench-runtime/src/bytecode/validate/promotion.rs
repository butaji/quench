//! Which locals a function promotes to registers, and whether each promoted local is a valid entry.

use super::*;

pub(super) fn promoted_local_layout_is_valid(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
) -> bool {
    let promoted = &function.local_registers; // AUDIT(TOD-2540 #46) open work order (do it, then delete this comment; never delete it unfixed): Check only bounds and shape here; take promotable slots from compile/promotion.rs promotable_local_slots instead of re-deriving them.
    if promoted.is_empty() {
        return true;
    }
    let has_dynamic_local_resolution = resolves_promoted_by_name(function, promoted);
    let makes_closures = any_makes_closure(function);
    promotion_eligible(
        function,
        atoms,
        promoted,
        has_dynamic_local_resolution,
        makes_closures,
    ) && promoted_entries_valid(function, atoms, promoted)
}

/// Whether a by-name access of `function` resolves one of its promoted locals, by its atom.
pub(super) fn resolves_promoted_by_name(
    function: &super::super::Function,
    promoted: &[super::super::LocalRegister],
) -> bool {
    function
        .code
        .iter()
        .filter_map(|instruction| instruction_at(function, *instruction))
        .chain(function.wide.iter().copied())
        .any(|instruction| {
            instruction.op().traits().has(Traits::BY_NAME_ACCESS)
                && promoted.iter().any(|entry| {
                    function.local_atoms.get(usize::from(entry.local)) == Some(&instruction.imm())
                })
        })
}

/// Whether a body makes closures, in its code or its wide instructions. // AUDIT(TOD-2540 #16) open work order (do it, then delete this comment; never delete it unfixed): Delete this and makes_any_closure; read the one lazy Function::makes_closure() flag that locals_use_environment also reads.
pub(super) fn any_makes_closure(function: &super::super::Function) -> bool {
    function
        .code
        .iter()
        .any(|instruction| instruction.op().makes_closure())
        || function
            .wide
            .iter()
            .any(|instruction| instruction.op().makes_closure())
}

/// Whether `function`'s locals may be promoted to registers at all: its shape, its by-name and
/// eval uses, and its closures leave its promoted slots alone. // AUDIT(TOD-2540 #46) open work order (do it, then delete this comment; never delete it unfixed): Delete promotion_eligible; the validator reads the promotion pass's eligibility result and checks only its bounds.
pub(super) fn promotion_eligible(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
    promoted: &[super::super::LocalRegister],
    has_dynamic_local_resolution: bool,
    makes_closures: bool,
) -> bool {
    function.parent.is_some()
        // A suspension saves the frame's registers, so async and generator bodies promote too.
        && !function.derived_constructor
        // An arrow inside an initializer owns its locals (`compile/arrow.rs`).
        && !(function.class_initializer && !function.is_arrow)
        // A rest parameter is promoted where the list binds its names directly
        // (`FunctionCompiler::binds_parameters_directly`), each its own slot; a list binding
        // its names apart promotes its hidden argument slots.
        && arguments_permit_promotion(function, atoms)
        && !function.inherited_with_scope
        && function.binding_sites.is_empty()
        && !has_dynamic_local_resolution
        // A function that makes closures promotes only parameters, under a selective capture
        // layout that captures none of them (checked per entry below): its closures reach
        // its environment's slots alone (`Compiler::promoted_local_plan`'s `parameters_only`).
        && closures_leave_parameters(function, promoted, makes_closures)
        && !calls_direct_eval(function)
}

/// Whether the `arguments` object of `function` lets its locals promote: a rest parameter is
/// promoted where the list binds its names directly, and promoted parameters leave their slots,
/// which only an aliasing `arguments` reads.
pub(super) fn arguments_permit_promotion(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
) -> bool {
    function.arguments_own_their_slots(|atom| atoms.get(atom))
        && (function.arguments_slot.is_none() || !function.arguments_alias_parameters())
}

/// Whether a function that makes closures leaves its promoted slots alone: only parameters are
/// promoted, under a selective capture layout that captures none of them.
pub(super) fn closures_leave_parameters(
    function: &super::super::Function,
    promoted: &[super::super::LocalRegister],
    makes_closures: bool,
) -> bool {
    !makes_closures
        || function.selective_capture_slots.is_some()
            && promoted.iter().all(|entry| entry.local < function.params)
}

/// Whether `function` calls `eval` directly, in its code or its wide instructions.
// HAND-WRITTEN [is is_call_with_eval_flags]
// Why: tests the call-with-eval flags and the direct eval flag on each instruction, deciding eval calls by opcode.
// Delete by: an eval flag query on the staged row (staged/operation.rs) answers this, and an edge fact minted at validate replaces the scan.
pub(super) fn calls_direct_eval(function: &super::super::Function) -> bool {
    function
        .code
        .iter()
        .any(|instruction| instruction.op().is_call_with_eval_flags() && instruction.direct_eval())
        || function.wide.iter().any(|instruction| {
            instruction.op().is_call_with_eval_flags()
                && ImmediateLayout::direct_eval(instruction.imm())
        })
}

/// Whether each promoted local is a valid entry of `function`, in register order.
pub(super) fn promoted_entries_valid(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
    promoted: &[super::super::LocalRegister],
) -> bool {
    promoted
        .iter()
        .enumerate()
        .all(|(index, entry)| promoted_entry_valid(function, atoms, promoted, index, entry))
}

/// Whether the promoted local `entry`, at position `index` of `promoted`, is a valid entry of
/// `function`.
pub(super) fn promoted_entry_valid(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
    promoted: &[super::super::LocalRegister],
    index: usize,
    entry: &super::super::LocalRegister,
) -> bool {
    entry.local < function.locals
        && entry.register == index as u16
        && entry.register < function.registers
        && function
            .local_atoms
            .get(usize::from(entry.local))
            .is_some_and(|atom| promoted_atom_valid(function, atoms, entry, atom))
        && function
            .selective_capture_slots
            .as_ref()
            .is_none_or(|slots| slots.binary_search(&entry.local).is_err())
        && (index == 0 || promoted[index - 1].local < entry.local)
}

/// Whether the atom `atom` names the promoted local `entry` of `function`: not a lexical or the
/// `arguments` name, and a hidden argument slot only for a parameter.
pub(super) fn promoted_atom_valid(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
    entry: &super::super::LocalRegister,
    atom: &super::super::Atom,
) -> bool {
    !function.lexical_atoms.contains(atom)
        && usize::try_from(*atom).is_ok_and(|atom| atom < atoms.len())
        && &atoms[*atom as usize] != "arguments"
        // A hidden argument slot is a parameter's own (`arguments_own_their_slots`).
        && (!atoms[*atom as usize].starts_with('\0')
            || entry.local < function.params
                && atoms[*atom as usize].starts_with(super::super::HIDDEN_PARAMETER_PREFIX))
        && entry.local != function.self_binding_slot.unwrap_or(u16::MAX)
}

pub(super) fn instruction_uses_promoted_local(
    instruction: super::super::WideInstruction,
    function: &super::super::Function,
) -> bool {
    instruction
        .addressed_local_slots()
        .any(|slot| function.promoted_register(slot).is_some())
}
