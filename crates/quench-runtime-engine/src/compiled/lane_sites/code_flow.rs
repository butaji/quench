//! The control flow of a unit's code the lane sites read: where jumps enter, and the definition a callee register takes.
use super::*;
use quench_runtime::vm::global_facts::GlobalRead;

/// The PCs a jump or a branch table enters: where control may arrive other than by falling through.
pub(super) fn branch_targets(
    code: &[quench_runtime::bytecode::WideInstruction],
) -> quench_runtime::dataflow::BitSet {
    let mut entered = quench_runtime::dataflow::BitSet::with_capacity(code.len());
    for (pc, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |successor| {
            if successor != pc + 1 {
                entered.insert(successor);
            }
        });
    }
    entered
}

/// The PC of the instruction defining the callee register of the call at `call`, if it is the only
/// one reaching it: the nearest before the call that writes the register, with no jump landing
/// between the two.
pub(super) fn straight_definition(
    code: &[quench_runtime::bytecode::WideInstruction],
    entered: &quench_runtime::dataflow::BitSet,
    call: usize,
) -> Option<usize> {
    let callee = code[call].register_b();
    let defined = (0..call).rev().find(|pc| {
        code[*pc]
            .written_registers()
            .any(|register| register == callee)
    })?;
    (defined + 1..=call)
        .all(|pc| !entered.contains(pc))
        .then_some(defined)
}

/// The by-name loads of a global object a folded member read holds (`GlobalRead::NativeMember`'s `cell`): a Stable read at `pc` whose
/// member read at `pc + 1` holds the same cell fact. The base table keeps these as held rows (`globals::global_row`), with no live slot
/// read per use; the body subscribes to the fact, so a reassignment retires it.
pub(super) fn held_objects(loads: &[(usize, GlobalRead)]) -> Vec<usize> {
    loads.iter().filter_map(|(pc, read)| {
        let GlobalRead::Stable { fact, .. } = read else { return None };
        let member = |next: &(usize, GlobalRead)| next.0 == pc + 1 && matches!(next.1, GlobalRead::NativeMember { cell: Some(cell), .. } if cell.fact == *fact);
        loads.iter().any(member).then_some(*pc)
    }).collect()
}
