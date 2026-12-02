use super::*;

/// Whether the instruction stores a global name (`true`) or reads one for `typeof` (`false`); `None` for others.
// HAND-WRITTEN [Operation GlobalTypeof; Operation GlobalWrite; dispatches per opcode or row]
// Why: matches GlobalWrite and GlobalTypeof by hand to tell a global store from a typeof read, instead of the staged row.
// Delete by: a store or read query on the staged row (staged/global.rs) returns this flag, and the decode-and-match goes.
pub(super) fn global_store_flag(instruction: WideInstruction) -> Option<bool> {
    // A strict code's reference (`strict_reference_step`): its store (no register defined) holds the slot as a
    // `StoreName` does, its resolution reads it.
    Some(
        if quench_runtime::staged::strict_reference_step(instruction) {
            instruction.written_registers().next().is_none()
        } else {
            match quench_runtime::staged::Operation::<(), ()>::decode(
                instruction,
                quench_runtime::staged::DecodeContext::EMPTY,
            )? {
                quench_runtime::staged::Operation::GlobalWrite {
                    initialize: false, ..
                } => true,
                quench_runtime::staged::Operation::GlobalTypeof { .. } => false,
                _ => return None,
            }
        },
    )
}

/// The by-name global loads of `unit`, each with the read it takes: a constant where the name is
/// an immutable global, else the slot a store of the unit holds, else the cell it reads now.
pub(super) fn name_load_reads(
    vm: &mut Vm,
    program: &ResidualProgram,
    function: u32,
    unit: &lane_unit::Unit,
    stored: &std::collections::HashMap<quench_runtime::bytecode::Atom, GlobalRead>,
) -> Vec<(usize, GlobalRead)> {
    let immutable = quench_runtime::vm::builtins::immutable_globals();
    vm.global_name_loads(program, function, unit)
        .into_iter()
        .map(|(pc, atom, site)| {
            let name = vm.atom_name(atom);
            let read = match immutable.iter().find(|(global, _)| *global == name) {
                Some((_, value)) => GlobalRead::Constant(*value),
                None => match stored.get(&atom) {
                    Some(slot) => *slot,
                    None => vm.stable_global_read(program, atom, site),
                },
            };
            (pc, read)
        })
        .collect()
}

/// The instructions of `unit` that name a native method, each with the read the method takes.
pub(super) fn method_native_reads(vm: &mut Vm, unit: &lane_unit::Unit) -> Vec<(usize, GlobalRead)> {
    unit.instructions
        .iter()
        .enumerate()
        .filter_map(|(pc, instruction)| Some((pc, vm.method_native(instruction)?)))
        .collect()
}
