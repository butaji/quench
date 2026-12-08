//! Quench: SSA repair for threading a join whose parameters are read past it (`known_branch::thread`).
//!
//! A join `J(p)` that only branches on a value its predecessors decide is threaded by sending each predecessor
//! straight to the arm it takes. Where `p` is read past `J`, threading would leave those reads undefined. The repair
//! makes `p` flow along the edges instead: each arm takes `p` as a new parameter (which `J`, and each threaded edge in
//! its place, passes), each read dominated by an arm reads that arm's parameter, and the one block where the arms'
//! paths merge takes a parameter its predecessors pass from their arm. Reads anywhere else decline the repair.
//! `out = c ? a : b; in = c ? b : a; in.v = out.v` then tests `c` once.
use crate::dominator_tree::DominatorTree;
use crate::flowgraph::ControlFlowGraph;
use crate::ir::{Block, BlockCall, Function, Inst, InstructionData, Value};
use alloc::vec::Vec;

/// Where a read of a join parameter lies: past arm 0 or arm 1, or past the block where their paths merge.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Arm(usize),
    Merge,
}

/// The arm whose block dominates `block`, if one does.
fn arm_of(domtree: &DominatorTree, arms: [Block; 2], block: Block) -> Option<usize> {
    arms.iter().position(|arm| domtree.block_dominates(*arm, block))
}

/// The block where the arms' paths merge that dominates `block`: its predecessors each lie past one arm.
fn merge_of(cfg: &ControlFlowGraph, domtree: &DominatorTree, arms: [Block; 2], block: Block) -> Option<Block> {
    let mut at = Some(block);
    while let Some(candidate) = at {
        let preds = || cfg.pred_iter(candidate);
        if preds().next().is_some() && preds().all(|pred| arm_of(domtree, arms, pred.block).is_some()) {
            return Some(candidate);
        }
        at = domtree.idom(candidate);
    }
    None
}

/// Each read of one of `params` outside the join's branch `branch`: its instruction and side, and the merge block.
fn reads(
    func: &Function,
    (cfg, domtree): (&ControlFlowGraph, &DominatorTree),
    (params, branch, arms): (&[Value], Inst, [Block; 2]),
) -> Option<(Vec<(Inst, Side)>, Option<Block>)> {
    let (mut found, mut merge) = (Vec::new(), None);
    for block in func.layout.blocks() {
        for inst in func.layout.block_insts(block).filter(|inst| *inst != branch) {
            let reads_param = func.dfg.inst_values(inst).any(|value| params.contains(&func.dfg.resolve_aliases(value)));
            if !reads_param {
                continue;
            }
            let side = match arm_of(domtree, arms, block) {
                Some(arm) => Side::Arm(arm),
                None => {
                    let at = merge_of(cfg, domtree, arms, block)?;
                    (*merge.get_or_insert(at) == at).then_some(Side::Merge)?
                }
            };
            found.push((inst, side));
        }
    }
    Some((found, merge))
}

/// Appends `values` to each edge of `pred` into `block`.
fn pass(func: &mut Function, pred: Inst, block: Block, values: &[Value]) {
    let dfg = &mut func.dfg;
    for dest in dfg.insts[pred].branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables) {
        if dest.block(&dfg.value_lists) == block {
            for value in values {
                dest.append_argument(*value, &mut dfg.value_lists);
            }
        }
    }
}

/// New parameters of `block`, one per value of `params`, of its type.
fn params_of(func: &mut Function, block: Block, params: &[Value]) -> Vec<Value> {
    params.iter().map(|param| { let ty = func.dfg.value_type(*param); func.dfg.append_block_param(block, ty) }).collect()
}

/// Repairs the join `join`, whose lone branch `branch` goes to `arms` and whose `params` are read past it, so that
/// threading its predecessors leaves every read defined; false (and nothing changed) where its reads lie elsewhere.
pub(crate) fn repair(
    func: &mut Function,
    (cfg, domtree): (&ControlFlowGraph, &DominatorTree),
    (join, branch, params): (Block, Inst, &[Value]),
) -> bool {
    let InstructionData::Brif { blocks: calls, .. } = func.dfg.insts[branch] else { return false };
    let arms: [Block; 2] = calls.map(|call: BlockCall| call.block(&func.dfg.value_lists));
    let entered_once = |arm: Block| arm != join && cfg.pred_iter(arm).all(|pred| pred.inst == branch);
    if arms[0] == arms[1] || !arms.iter().all(|arm| entered_once(*arm)) {
        return false;
    }
    let Some((found, merge)) = reads(func, (cfg, domtree), (params, branch, arms)) else { return false };
    // Every operand names its value, not an alias of it, so the renaming below sees each read of a parameter.
    func.dfg.resolve_all_aliases();
    let arm_params = arms.map(|arm| params_of(func, arm, params));
    for arm in arms {
        pass(func, branch, arm, params);
    }
    let merge_params = merge.map(|block| {
        let new = params_of(func, block, params);
        for pred in cfg.pred_iter(block).collect::<Vec<_>>() {
            let arm = arm_of(domtree, arms, pred.block).unwrap_or_default();
            pass(func, pred.inst, block, &arm_params[arm]);
        }
        new
    });
    for (inst, side) in found {
        let renamed = match side {
            Side::Arm(arm) => &arm_params[arm],
            Side::Merge => merge_params.as_ref().expect("a read past the merge names its block"),
        };
        let renamed = renamed.clone();
        func.dfg.map_inst_values(inst, |value| params.iter().position(|param| *param == value).map_or(value, |at| renamed[at]));
    }
    true
}
