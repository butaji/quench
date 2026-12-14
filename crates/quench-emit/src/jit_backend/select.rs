//! Predicate small diamonds of total integer operations and bit representations.
//! Memory, calls, traps and conversions with observable failure remain control flow.

use cranelift_codegen::{flowgraph::ControlFlowGraph, ir};

#[path = "select/cost.rs"]
mod cost;
#[path = "select/diamonds.rs"]
mod diamonds;
#[path = "select/merge.rs"]
mod merge;
#[path = "select/paths.rs"]
mod paths;

use cost::used_values;
use diamonds::predicate_head;
use merge::merge_link;

// A conditional branch and its join jump pay for up to two speculated integer
// operations on the unselected arm. Cranelift folds constants and narrowing.
const BRANCH_WORK: usize = 2;
// Inline capacities cover small diamonds; larger paths and joins grow normally.
const INLINE_ARM_BLOCKS: usize = 4;
const INLINE_ARM_INSTRUCTIONS: usize = 8;

/// Merges each chain of short-circuit tests over total values into one test (`merge_link`), except at the heads in
/// `skipped`. Merging only removes edges, so the original CFG stays conservative for its single-entry tests. Returns
/// the heads that merged.
fn merge_tests(function: &mut ir::Function, skipped: &[ir::Block]) -> Vec<ir::Block> {
    let used = used_values(function);
    let cfg = ControlFlowGraph::with_function(function);
    let heads: Vec<_> = function
        .layout
        .blocks()
        .filter(|head| !skipped.contains(head))
        .collect();
    let mut merged = Vec::new();
    for head in heads {
        while function.layout.is_block_inserted(head) && merge_link(function, &cfg, &used, head) {
            if merged.last() != Some(&head) {
                merged.push(head);
            }
        }
    }
    merged
}

/// Whether `head` still ends in a conditional branch.
fn branches(function: &ir::Function, head: ir::Block) -> bool {
    let last = function
        .layout
        .is_block_inserted(head)
        .then(|| function.layout.last_inst(head))
        .flatten();
    last.is_some_and(|inst| function.dfg.insts[inst].opcode() == ir::Opcode::Brif)
}

/// The pass after Cranelift folds known branches (`Context::after_branches`): merges each chain of short-circuit
/// tests (`merge_tests`), then predicates the diamonds the merged tests leave (`convert`). Returns whether it changed
/// the graph.
///
/// A merge pays only where its head then stops branching: a merged test still branching materializes both truths,
/// joins them and tests the join, more instructions than the two tests it replaced (the first of which often decides
/// alone). Each round therefore merges and predicates a copy, and the heads that still branch there are skipped in
/// the next round; the first round with none left is kept. The skipped heads only grow, so the rounds end.
#[quench_macros::test_visible]
pub(super) fn after_branches(function: &mut ir::Function) -> bool {
    // A short circuit needs both a head and a second conditional test.
    if function.layout.blocks().filter(|&head| branches(function, head)).nth(1).is_none() {
        return false;
    }
    let mut skipped = Vec::new();
    loop {
        let mut trial = function.clone();
        let merged = merge_tests(&mut trial, &skipped);
        if merged.is_empty() {
            return false;
        }
        convert(&mut trial);
        let before = skipped.len();
        skipped.extend(merged.into_iter().filter(|head| branches(&trial, *head)));
        if skipped.len() == before {
            *function = trial;
            return true;
        }
    }
}
// HAND-WRITTEN [emits machine code by hand]
// Why: rewrites branch arms into a single head edge by hand, emitting the control flow itself.
// Delete by: a row's Emit projection through the emit driver (quench-compiled, `compiled/emit_machine`) should own the branch layout.
#[quench_macros::test_visible]
pub(super) fn convert(function: &mut ir::Function) -> usize {
    if !function.layout.blocks().any(|head| branches(function, head)) {
        return 0;
    }
    // Replacing two arm edges by one head edge only reduces join indegrees.
    // The original CFG therefore remains conservative for single-entry tests.
    let used = used_values(function);
    let cfg = ControlFlowGraph::with_function(function);
    let heads: Vec<_> = function.layout.blocks().collect();
    let mut converted = 0;
    for head in heads {
        if function.layout.is_block_inserted(head) && predicate_head(function, &cfg, &used, head) {
            converted += 1;
        }
    }
    converted
}
