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
    let makes_closures = super::super::makes_closure_in(function.scanned_instructions());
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
    super::super::control_flow::fold(
        function,
        ByNameAccess {
            function,
            promoted,
            found: false,
        },
    )
}

/// The by-name-access census of a function's instructions, as a fold algebra: found once any
/// instruction, in code or the wide table, resolves a promoted local's atom.
struct ByNameAccess<'a> {
    function: &'a super::super::Function,
    promoted: &'a [super::super::LocalRegister],
    found: bool,
}

impl ByNameAccess<'_> {
    fn note(&mut self, instruction: super::super::WideInstruction) {
        let resolves = instruction.op().traits().has(Traits::BY_NAME_ACCESS)
            && self.promoted.iter().any(|entry| {
                self.function.local_atoms.get(usize::from(entry.local)) == Some(&instruction.imm())
            });
        self.found |= resolves;
    }
}

impl super::super::control_flow::Algebra for ByNameAccess<'_> {
    type Out = bool;

    fn instr(&mut self, _pc: usize, instruction: super::super::WideInstruction) {
        self.note(instruction);
    }

    fn wide(&mut self, instruction: super::super::WideInstruction) {
        self.note(instruction);
    }

    fn finish(self) -> bool {
        self.found
    }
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
#[inline]
pub(super) fn arguments_permit_promotion(
    function: &super::super::Function,
    atoms: &super::super::AtomTable,
) -> bool {
    function.arguments_own_their_slots(|atom| atoms.get(atom))
        && (function.arguments_slot.is_none() || !function.arguments_alias_parameters())
}

/// Whether a function that makes closures leaves its promoted slots alone: only parameters are
/// promoted, under a selective capture layout that captures none of them.
#[inline]
pub(super) fn closures_leave_parameters(
    function: &super::super::Function,
    promoted: &[super::super::LocalRegister],
    makes_closures: bool,
) -> bool {
    !makes_closures
        || function.selective_capture_slots.is_some()
            && promoted.iter().all(|entry| entry.local < function.params)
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

#[inline]
pub(super) fn instruction_uses_promoted_local(
    instruction: super::super::WideInstruction,
    function: &super::super::Function,
) -> bool {
    instruction
        .addressed_local_slots()
        .any(|slot| function.promoted_register(slot).is_some())
}
