//! The edges into a lane body's block leaders, from its bytecode: which edges each block's
//! entry proofs come from, and which blocks every edge into reaches before they are lowered.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// Per block leader, its forward edges (`forward_edges`), and the leaders lowering may seal
/// on arrival: those only forward edges enter, but a loop body its rotated header test
/// enters from the latch (`rotated_bodies`).
pub(crate) fn leader_edges(
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    start: usize,
) -> (Vec<Option<usize>>, quench_runtime::dataflow::BitSet) {
    let forward = forward_edges(instructions, leaders, start);
    let rotated = rotated_bodies(instructions);
    let mut sealable = quench_runtime::dataflow::BitSet::with_capacity(instructions.len());
    for pc in (0..instructions.len()).filter(|pc| forward[*pc].is_some() && !rotated.contains(*pc))
    {
        sealable.insert(pc);
    }
    (forward, sealable)
}

/// Per block leader, the edges into it, all from before it; `None` for one the entry
/// (`start`) or a later PC enters, whose proofs no earlier edge can give.
fn forward_edges(
    instructions: &[WideInstruction],
    leaders: &quench_runtime::dataflow::BitSet,
    start: usize,
) -> Vec<Option<usize>> {
    let mut edges: Vec<Option<usize>> = (0..instructions.len())
        .map(|pc| leaders.contains(pc).then_some(0))
        .collect();
    if let Some(slot) = edges.get_mut(start) {
        *slot = None;
    }
    for (pc, instruction) in instructions.iter().enumerate() {
        for target in successors(pc, *instruction).into_iter() {
            let Some(slot) = edges.get_mut(target) else {
                continue;
            };
            *slot = if target > pc {
                slot.map(|count| count + 1)
            } else {
                None
            };
        }
    }
    add_repeated_test_edges(instructions, &mut edges);
    edges
}

/// The edges a latch's repeated loop-header test adds: a latch whose loop's header is a test repeats it
/// (`rotated_bodies`), so the test's exit past the latch is one more edge into its target, from before it.
// HAND-WRITTEN [Meaning ConditionalJump]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn add_repeated_test_edges(instructions: &[WideInstruction], edges: &mut [Option<usize>]) {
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
        for target in successors(header, test)
            .into_iter()
            .filter(|&target| target > latch)
        {
            if let Some(slot) = edges.get_mut(target) {
                *slot = slot.map(|count| count + 1);
            }
        }
    }
}

/// The first body PC of each loop whose header test a backedge repeats (`Lowering::
/// instruction` rotates it): the repeated test enters it from the latch, an edge
/// `forward_edges` does not see.
// HAND-WRITTEN [Meaning ConditionalJump]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn rotated_bodies(instructions: &[WideInstruction]) -> quench_runtime::dataflow::BitSet {
    let mut bodies = quench_runtime::dataflow::BitSet::with_capacity(instructions.len() + 1);
    for (_, header) in quench_runtime::bytecode::back_edges_of(instructions.iter().copied()) {
        if instructions.get(header).is_some_and(|test| {
            quench_runtime::staged::meaning::means(
                test,
                quench_runtime::staged::meaning::Meaning::ConditionalJump,
            )
        }) {
            bodies.insert(header + 1);
        }
    }
    bodies
}

/// Whether no lowered instruction transfers to `start`: only the native entry reaches it, so
/// the entry's registers, read from the lane frame, hold there.
pub(crate) fn entered_once(
    instructions: &[WideInstruction],
    start: usize,
    lowered: impl Fn(usize) -> bool,
) -> bool {
    instructions
        .iter()
        .enumerate()
        .filter(|(pc, _)| lowered(*pc))
        .all(|(pc, instruction)| {
            successors(pc, *instruction)
                .into_iter()
                .all(|target| target != start)
        })
}
