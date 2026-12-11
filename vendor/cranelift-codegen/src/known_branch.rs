//! Quench: a branch whose condition a dominating branch already decided becomes a jump.
//!
//! Where block `B` is reached only through one arm of a dominating `brif` on the same condition
//! (the same value, or the same pure instruction of the same operands), the condition is known in
//! `B`: the arm's target dominates `B` and that branch is its only predecessor, so every path to `B`
//! took that arm. `B`'s own `brif` then always takes the same arm, and becomes a jump to it. The arm
//! it never takes is left to unreachable-code elimination.
//!
//! A block that only branches on one of its own parameters (a boolean two paths joined) is threaded:
//! a predecessor that jumps to it branches on the value it passes instead, and one that passes a
//! constant goes straight to the arm the constant takes. The boolean is never materialized: the
//! comparison that made it feeds the branch.
//!
//! A block that only branches on a value from outside it is threaded where a predecessor already
//! decided that value: the predecessor goes straight to the arm it takes, so a test repeated after
//! the join of the first test's arms runs once.
use crate::dominator_tree::DominatorTree;
use crate::flowgraph::ControlFlowGraph;
use crate::ir::{Block, BlockArg, BlockCall, Function, Inst, InstructionData, Opcode, Value, ValueDef};
use alloc::vec::Vec;
use cranelift_entity::EntitySet;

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

/// Threads every block that only branches (see the module comment); returns whether any edge moved.
pub(crate) fn thread(func: &mut Function, cfg: &ControlFlowGraph, domtree: &DominatorTree) -> bool {
    let mut outside = params_used_outside(func);
    let mut changed = false;
    let blocks: Vec<Block> = func.layout.blocks().collect();
    for join in blocks {
        let Some((inst, index)) = lone_branch(func, join) else { continue };
        let params = func.dfg.block_params(join).to_vec();
        if params.iter().any(|param| outside.contains(*param)) {
            // Reads past the join are repaired (`known_branch_repair`) where a predecessor decides its branch.
            let some_decided = index.is_none()
                && cfg.pred_iter(join).any(|pred| {
                    let InstructionData::Brif { arg, .. } = func.dfg.insts[inst] else { return false };
                    decided(func, cfg, domtree, pred.block, arg).is_some()
                });
            if !some_decided || !crate::known_branch_repair::repair(func, (cfg, domtree), (join, inst, &params)) {
                continue;
            }
            outside = params_used_outside(func);
        }
        let InstructionData::Brif { arg, blocks: arms, .. } = func.dfg.insts[inst] else { continue };
        if arms.iter().any(|arm| arm.block(&func.dfg.value_lists) == join) {
            continue;
        }
        let preds: Vec<(Block, Inst)> = cfg.pred_iter(join).map(|pred| (pred.block, pred.inst)).collect();
        for (block, pred) in preds {
            changed |= match index {
                Some(index) => thread_edge(func, pred, join, (&params, index), arms),
                None => match decided(func, cfg, domtree, block, arg) {
                    Some(taken) => retarget(func, pred, join, &params, arms[usize::from(!taken)]),
                    None => false,
                },
            };
        }
    }
    changed
}

/// The block's one instruction, where it is a `brif`, and the index of the block's own parameter it branches on, or
/// `None` where it branches on a value from outside.
fn lone_branch(func: &Function, block: Block) -> Option<(Inst, Option<usize>)> {
    let inst = func.layout.first_inst(block)?;
    let InstructionData::Brif { arg, .. } = func.dfg.insts[inst] else { return None };
    let arg = func.dfg.resolve_aliases(arg);
    let index = func.dfg.block_params(block).iter().position(|param| *param == arg);
    Some((inst, index))
}

/// Points each of `pred`'s edges into `join` at `arm`, the join's parameters replaced by what the edge passes.
fn retarget(func: &mut Function, pred: Inst, join: Block, params: &[Value], arm: BlockCall) -> bool {
    let dests: Vec<BlockCall> =
        func.dfg.insts[pred].branch_destination(&func.dfg.jump_tables, &func.dfg.exception_tables).to_vec();
    let mut changed = false;
    for (at, dest) in dests.iter().enumerate() {
        if dest.block(&func.dfg.value_lists) != join {
            continue;
        }
        let actuals: Vec<BlockArg> = dest.args(&func.dfg.value_lists).collect();
        let Some(target) = substituted(func, arm, params, &actuals) else { return changed };
        let dfg = &mut func.dfg;
        dfg.insts[pred].branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables)[at] = target;
        changed = true;
    }
    changed
}

/// Block parameters some instruction reads outside a lone branch on its own block's parameter: those a threaded
/// block's arms or later blocks use directly, which threading would leave undefined.
fn params_used_outside(func: &Function) -> EntitySet<Value> {
    let mut outside = EntitySet::new();
    for block in func.layout.blocks() {
        let lone = lone_branch(func, block).map(|(inst, _)| inst);
        for inst in func.layout.block_insts(block) {
            for value in func.dfg.inst_values(inst) {
                let value = func.dfg.resolve_aliases(value);
                let ValueDef::Param(owner, _) = func.dfg.value_def(value) else { continue };
                if Some(inst) != lone || owner != block {
                    outside.insert(value);
                }
            }
        }
    }
    outside
}

/// Rewrites `pred`'s edge into `join`: a jump becomes the join's branch on the value it passes, and a branch arm
/// passing a constant goes to the arm the constant takes. The join's parameters are replaced by what `pred` passes.
fn thread_edge(
    func: &mut Function,
    pred: Inst,
    join: Block,
    (params, index): (&[Value], usize),
    arms: [BlockCall; 2],
) -> bool {
    let opcode = func.dfg.insts[pred].opcode();
    let dests: Vec<BlockCall> = func.dfg.insts[pred]
        .branch_destination(&func.dfg.jump_tables, &func.dfg.exception_tables)
        .to_vec();
    let mut changed = false;
    for (at, dest) in dests.iter().enumerate() {
        if dest.block(&func.dfg.value_lists) != join {
            continue;
        }
        let actuals: Vec<BlockArg> = dest.args(&func.dfg.value_lists).collect();
        let Some(BlockArg::Value(condition)) = actuals.get(index).copied() else { return changed };
        let [then, otherwise] = arms.map(|arm| substituted(func, arm, params, &actuals));
        let Some([then, otherwise]) = then.zip(otherwise).map(|(a, b)| [a, b]) else { return changed };
        match (opcode, constant(func, condition)) {
            (Opcode::Jump, None) => {
                func.dfg.insts[pred] = InstructionData::Brif { opcode: Opcode::Brif, arg: condition, blocks: [then, otherwise] };
                return true;
            }
            (Opcode::Jump | Opcode::Brif, Some(taken)) => {
                let target = if taken { then } else { otherwise };
                let dfg = &mut func.dfg;
                let slots = dfg.insts[pred].branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables);
                slots[at] = target;
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

/// `arm` with each of the join's parameters in its arguments replaced by the value `actuals` passes for it; `None`
/// where an argument is no plain value.
fn substituted(func: &mut Function, arm: BlockCall, params: &[Value], actuals: &[BlockArg]) -> Option<BlockCall> {
    let block = arm.block(&func.dfg.value_lists);
    let mut args = Vec::new();
    for arg in arm.args(&func.dfg.value_lists) {
        let BlockArg::Value(value) = arg else { return None };
        let value = func.dfg.resolve_aliases(value);
        args.push(match params.iter().position(|param| *param == value) {
            Some(at) => *actuals.get(at)?,
            None => arg,
        });
    }
    Some(BlockCall::new(block, args, &mut func.dfg.value_lists))
}

/// The truth of `value` where it is an integer constant.
fn constant(func: &Function, value: Value) -> Option<bool> {
    let ValueDef::Result(inst, 0) = func.dfg.value_def(func.dfg.resolve_aliases(value)) else { return None };
    match func.dfg.insts[inst] {
        InstructionData::UnaryImm { opcode: Opcode::Iconst, imm } => Some(imm.bits() != 0),
        _ => None,
    }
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
