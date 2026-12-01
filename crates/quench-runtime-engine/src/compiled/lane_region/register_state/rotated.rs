//! The edges a rotated loop adds to a loop's carries (`loop_carries`): a latch's edges to its test's targets.

use super::*;

/// The edges a rotated loop adds: a latch whose loop's header is a test repeats the test's edges, from the latch.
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
