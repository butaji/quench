//! Quench: a branch whose condition a dominating branch already decided becomes a jump.
//!
//! Where block `B` is reached only through one arm of a dominating `brif` on the same condition
//! (the same value, or the same pure instruction of the same operands), the condition is known in
//! `B`: the arm's target dominates `B` and that branch is its only predecessor, so every path to `B`
//! took that arm. `B`'s own `brif` then always takes the same arm, and becomes a jump to it. The arm
//! it never takes is left to unreachable-code elimination.
use crate::dominator_tree::DominatorTree;
use crate::flowgraph::ControlFlowGraph;
use crate::ir::{Block, Function, Inst, InstructionData, Value, ValueDef};
use alloc::vec::Vec;

/// Folds every decided branch; returns whether any changed.
pub(crate) fn run(func: &mut Function, cfg: &ControlFlowGraph, domtree: &DominatorTree) -> bool {
    let mut folds: Vec<(Inst, bool)> = Vec::new();
    for block in func.layout.blocks() {
        let Some(inst) = func.layout.last_inst(block) else { continue };
        let InstructionData::Brif { arg, .. } = func.dfg.insts[inst] else { continue };
        if let Some(taken) = decided(func, cfg, domtree, block, arg) {
            folds.push((inst, taken));
        }
    }
    for &(inst, taken) in &folds {
        let InstructionData::Brif { blocks, .. } = func.dfg.insts[inst] else { continue };
        let target = blocks[usize::from(!taken)];
        func.dfg.insts[inst] = InstructionData::Jump {
            opcode: crate::ir::Opcode::Jump,
            destination: target,
        };
    }
    !folds.is_empty()
}

/// Whether the branch on `condition` ending `block` is decided by a dominating branch: `true` where
/// every path to `block` took a dominator's true arm on the same condition, `false` its false arm.
fn decided(
    func: &Function,
    cfg: &ControlFlowGraph,
    domtree: &DominatorTree,
    block: Block,
    condition: Value,
) -> Option<bool> {
    let mut at = block;
    while let Some(dominator) = domtree.idom(at) {
        at = dominator;
        let Some(inst) = func.layout.last_inst(dominator) else { continue };
        let InstructionData::Brif { arg, blocks, .. } = func.dfg.insts[inst] else { continue };
        if !same_condition(func, arg, condition) {
            continue;
        }
        let [then, otherwise] = blocks.map(|call| call.block(&func.dfg.value_lists));
        if then == otherwise {
            return None;
        }
        for (arm, taken) in [(then, true), (otherwise, false)] {
            let only = cfg.pred_iter(arm).all(|pred| pred.inst == inst);
            if only && domtree.block_dominates(arm, block) {
                return Some(taken);
            }
        }
        return None;
    }
    None
}

/// Whether `a` and `b` are one condition: the same value, or results of the same pure instruction
/// with the same operands.
fn same_condition(func: &Function, a: Value, b: Value) -> bool {
    let (a, b) = (func.dfg.resolve_aliases(a), func.dfg.resolve_aliases(b));
    if a == b {
        return true;
    }
    let (ValueDef::Result(left, 0), ValueDef::Result(right, 0)) = (func.dfg.value_def(a), func.dfg.value_def(b))
    else {
        return false;
    };
    let pure = |inst: Inst| {
        let opcode = func.dfg.insts[inst].opcode();
        !opcode.can_load() && !opcode.can_store() && !opcode.can_trap() && !opcode.other_side_effects() && !opcode.is_call()
    };
    pure(left)
        && func.dfg.value_type(a) == func.dfg.value_type(b)
        && func.dfg.insts[left].eq(&func.dfg.insts[right], &func.dfg.value_lists)
}
