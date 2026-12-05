//! Which residual functions may collect (`replay_support::collector`): one that calls a collecting edge row
//! (`lower::Edge::collects`) or a function that may collect. A call of a function that never collects is no
//! safepoint, so no live word is spilled around it (`closed_code::quiet_call`). Functions are emitted callees first
//! (`order`), so each call sees whether its callee collects; a callee on a cycle with its caller is taken to collect.
use super::kinds::{Analysis, FunctionKinds};
use quench_runtime::ResidualProgram;

/// The functions each function's calls may run, by function index; `None` where a call's callees are not known.
fn callees(
    program: &ResidualProgram,
    analysis: &Analysis,
    index: u32,
    kinds: &FunctionKinds,
) -> Option<Vec<u32>> {
    let cx = super::kinds::Context {
        program,
        bodies: &analysis.bodies,
        functions: &analysis.functions,
        registers: analysis.bodies.registers(index),
        function: index,
        this: &kinds.this,
        facts: &analysis.facts,
    };
    let mut callees = Vec::new();
    for (pc, instruction) in analysis.bodies.code(index).iter().enumerate() {
        if let Some(Some(state)) = kinds.states.get(pc) {
            callees.extend(super::kinds::called(&cx, state, pc, *instruction)?);
        }
    }
    Some(callees)
}

/// The order to emit `reached` (function indices) in: each function after the functions it calls, where no cycle
/// joins them. Positions in `reached`.
pub(super) fn order(
    program: &ResidualProgram,
    analysis: &Analysis,
    reached: &[(u32, &FunctionKinds)],
) -> Vec<usize> {
    let position = |function: u32| reached.iter().position(|(index, _)| *index == function);
    let edges: Vec<Vec<usize>> = reached
        .iter()
        .map(|(index, kinds)| {
            callees(program, analysis, *index, kinds)
                .unwrap_or_default()
                .into_iter()
                .filter_map(position)
                .collect()
        })
        .collect();
    let mut seen = vec![0u64; reached.len().div_ceil(u64::BITS as usize)];
    let mut order = Vec::with_capacity(reached.len());
    for root in 0..reached.len() {
        visit(root, &edges, &mut seen, &mut order);
    }
    order
}

/// Marks `node` seen in the bitset `seen`: whether it was not yet.
fn first_visit(seen: &mut [u64], node: usize) -> bool {
    let (word, bit) = (
        node / u64::BITS as usize,
        1u64 << (node % u64::BITS as usize),
    );
    let fresh = seen[word] & bit == 0;
    seen[word] |= bit;
    fresh
}

/// Appends `node` to `order` after every node it reaches that is not yet seen (post-order, by an explicit stack).
fn visit(root: usize, edges: &[Vec<usize>], seen: &mut [u64], order: &mut Vec<usize>) {
    if !first_visit(seen, root) {
        return;
    }
    let mut stack = vec![(root, 0usize)];
    while let Some((node, next)) = stack.last_mut() {
        if let Some(callee) = edges[*node].get(*next).copied() {
            *next += 1;
            if first_visit(seen, callee) {
                stack.push((callee, 0));
            }
            continue;
        }
        order.push(*node);
        stack.pop();
    }
}
