//! The edges a rotated loop adds to a loop's carries (`loop_carries`): a latch's edges to its test's targets.

use super::*;

/// The edges a rotated loop adds: a latch whose loop's header is a test repeats the test's edges, from the latch.
// HAND-WRITTEN [Meaning ConditionalJump]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn rotated_edges(instructions: &[WideInstruction], add: &mut impl FnMut(usize, usize)) {
    for (latch, header) in quench_runtime::bytecode::back_edges_of(instructions.iter().copied()) {
        let Some(&test) = instructions.get(header) else {
            continue;
        };
        if !quench_runtime::staged::meaning::means(
            test,
            quench_runtime::staged::meaning::Meaning::ConditionalJump,
        ) {
            continue;
        }
        for target in successors(header, test) {
            add(latch, target);
        }
    }
}
