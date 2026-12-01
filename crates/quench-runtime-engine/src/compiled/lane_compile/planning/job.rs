//! The inputs a lowering job takes from the VM now: its inlined frames' captures, the running
//! program's constants, its leaves and the element reads it observed.

use super::*;

/// The captures of each inlined frame of `unit`.
pub(super) fn frame_captures_of(
    unit: &lane_unit::Unit,
    captures: &dyn Fn(Value) -> (usize, usize),
) -> Vec<(usize, usize)> {
    unit.frames
        .iter()
        .map(|frame| frame.target.identity().map_or((0, 0), captures))
        .collect()
}

/// The running program's constants, when `program` is the running program.
pub(super) fn running_constants(vm: &Vm, program: &LoweringProgram<'_>) -> Vec<Value> {
    let active = vm.active_program;
    vm.programs
        .residual(active)
        .filter(|running| std::ptr::eq(*running, &**program))
        .map_or(Vec::new(), |_| vm.programs.constants(active).to_vec())
}

/// The points where a lowering of `unit` leaves: its entry, its exits and its adding stores.
pub(super) fn lowering_leaves(
    vm: &Vm,
    unit: &lane_unit::Unit,
    entry_left: bool,
    left_at: &[usize],
) -> Vec<usize> {
    left_at
        .iter()
        .copied()
        .chain(entry_left.then(|| lane_region::entry_leave(unit)))
        .chain(vm.adding_stores(unit))
        .collect()
}

/// The element reads a lowering of `unit` observes, by pc: the interpreter's, the results of
/// its direct calls, and the typed reads of its body views.
pub(super) fn observed_number_reads(
    vm: &Vm,
    program: &LoweringProgram<'_>,
    function: u32,
    unit: &lane_unit::Unit,
    arrays: &[(
        quench_runtime::bytecode::Register,
        quench_runtime::typed_ir::Type,
    )],
    direct_sites: &lane_region::DirectSites,
    left_at: &[usize],
) -> Vec<super::super::facts::ObservedRead> {
    let mut number_reads =
        super::super::osr_compile::observed_reads(program, unit, arrays, &[], left_at);
    number_reads.extend(lane_region::call_results(direct_sites, &unit.instructions));
    // A typed element read the interpreter's record observed types its result by the kind (`body_views::typed_reads`).
    let typed = super::super::body_views::typed_reads(vm, function, unit);
    let typed: Vec<_> = typed
        .into_iter()
        .filter(|read| number_reads.iter().all(|seen| seen.pc != read.pc))
        .collect();
    number_reads.extend(typed);
    number_reads.sort_by_key(|read| read.pc);
    number_reads
}
