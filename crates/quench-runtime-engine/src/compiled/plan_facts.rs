//! Plan and facts records of the compiled tiers: construct plans and the length reads.

use super::*;

/// Whether `atom` of `program` names `length`, which a direct array answers from its record.
/// The program's own name decides, so code compiled for no particular VM (a static image's)
/// reads it as natively as a VM's own compile does.
pub(crate) fn names_length(program: &ResidualProgram, atom: Atom) -> bool {
    program.atoms.get(atom as usize) == Some("length")
}

/// Whether `instruction` is a plain read of `length`, which its lowering answers for any base
/// (`Lowering::array_length`), so the base needs no object record.
pub(crate) fn reads_length(program: &ResidualProgram, instruction: WideInstruction) -> bool {
    // Only a field op reads a `length`: `field_lookup` proves that of its reader.
    instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup
        && !instruction.writes_current_this()
        && !instruction.returns_from_frame()
        && matches!(instruction.field_lookup(), Some(FieldLookup::Atom { atom, .. }) if names_length(program, atom))
}

/// The facts of the VM a lowering specializes to, fixed when the VM is built.
#[derive(Clone, Copy)]
pub(crate) struct VmFacts {
    /// Whether the host provides the IsHTMLDDA object (`CapabilityId::IsHTMLDDA`): without
    /// it, loosely only `null` and `undefined` equal `null`.
    pub(crate) html_dda: bool,
}
