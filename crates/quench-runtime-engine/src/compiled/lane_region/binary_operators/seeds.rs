//! The constants a loop's entry seeds (`seed_constant_entries`): the registers a loop writes, and the Number-less type of a constant definition.

use super::*;

/// The registers the instructions in `inside` define.
pub(super) fn registers_written_in(
    instructions: &[WideInstruction],
    inside: std::ops::RangeInclusive<usize>,
) -> std::collections::BTreeSet<Register> {
    instructions
        .get(inside)
        .into_iter()
        .flatten()
        .filter_map(|instruction| instruction.defined_register())
        .collect()
}

/// The Number type a constant-table definition holds, where the table types it as one.
pub(super) fn constant_entry_type(
    program: &ResidualProgram,
    instruction: &WideInstruction,
) -> Option<Type> {
    // A definition by a constant-table index (the staged row of a heap constant, a string, has no
    // stage word to decode, so the instruction's layout names it); the table types it.
    (instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::ConstantIndex)
        .then(|| program.constants.get(instruction.constant_index()))
        .flatten()
        .map(super::super::facts::constant_type)
        .filter(|ty| super::super::facts::numberless(*ty))
}
