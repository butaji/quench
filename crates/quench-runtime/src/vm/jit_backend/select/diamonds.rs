//! The predicated diamonds: a conditional branch whose two arms exit to one join, replaced by a jump to the join with
//! its arms' instructions speculated above the branch and the join's differing values selected by its test.

use super::BRANCH_WORK;
use super::cost::Uses;
use super::paths::{Arm, arm};
use cranelift_codegen::{
    cursor::{Cursor, FuncCursor},
    flowgraph::ControlFlowGraph,
    ir::{self, InstBuilder},
};

/// A conditional branch on `test` whose arms `left` and `right` both exit to `join`.
struct Diamond {
    branch: ir::Inst,
    test: ir::Value,
    left: Arm,
    right: Arm,
    join: ir::Block,
}

/// The block both arms exit to, unless that is `head` or the arms share a block or the entry block. A branch whose two
/// edges reach one block gives that block one predecessor branch, so both arms name the same blocks; removing them twice
/// would unlink the whole layout. The CFG counts no edge into the entry block either.
fn arms_join(
    function: &ir::Function,
    head: ir::Block,
    left: &Arm,
    right: &Arm,
) -> Option<ir::Block> {
    let join = left.exit.block(&function.dfg.value_lists);
    if join != right.exit.block(&function.dfg.value_lists) || join == head {
        return None;
    }
    let entry = function.layout.entry_block();
    let shared = left.blocks.iter().any(|block| right.blocks.contains(block));
    let enters = left
        .blocks
        .iter()
        .chain(&right.blocks)
        .any(|block| Some(*block) == entry);
    if shared || enters { None } else { Some(join) }
}

/// The diamond the conditional branch ending `head` heads, where both of its edges start an arm (`arm`).
fn diamond_of(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    head: ir::Block,
) -> Option<Diamond> {
    if !function.layout.is_block_inserted(head) {
        return None;
    }
    let branch = function.layout.last_inst(head)?;
    let ir::InstructionData::Brif { arg, blocks, .. } = function.dfg.insts[branch] else {
        return None;
    };
    if blocks
        .iter()
        .any(|edge| edge.args(&function.dfg.value_lists).len() != 0)
    {
        return None;
    }
    let left = arm(
        function,
        cfg,
        used,
        blocks[0].block(&function.dfg.value_lists),
    )?;
    let right = arm(
        function,
        cfg,
        used,
        blocks[1].block(&function.dfg.value_lists),
    )?;
    let join = arms_join(function, head, &left, &right)?;
    Some(Diamond {
        branch,
        test: arg,
        left,
        right,
        join,
    })
}

/// The value pairs the two arms' exits pass to the join, one pair per join parameter; `None` where an exit passes a
/// block argument that is not a value.
fn joined_values(
    function: &ir::Function,
    diamond: &Diamond,
) -> Option<Vec<(ir::Value, ir::Value)>> {
    let lists = &function.dfg.value_lists;
    diamond
        .left
        .exit
        .args(lists)
        .zip(diamond.right.exit.args(lists))
        .map(|pair| match pair {
            (ir::BlockArg::Value(a), ir::BlockArg::Value(b)) => Some((a, b)),
            _ => None,
        })
        .collect()
}

/// Whether at most `BRANCH_WORK` of the pairs differ, each differing pair costing one select.
fn selects_within_budget(function: &ir::Function, pairs: &[(ir::Value, ir::Value)]) -> bool {
    let selects = pairs
        .iter()
        .filter(|(a, b)| function.dfg.resolve_aliases(*a) != function.dfg.resolve_aliases(*b))
        .count();
    selects <= BRANCH_WORK
}

/// Moves the arms' instructions before the branch, and turns the branch into a jump to the join, passing each pair's
/// value, selected by the test where the pair differs.
fn predicate(function: &mut ir::Function, diamond: Diamond, pairs: &[(ir::Value, ir::Value)]) {
    let Diamond {
        branch,
        test,
        left,
        right,
        join,
    } = diamond;
    for inst in left.instructions.iter().chain(&right.instructions) {
        function.layout.remove_inst(*inst);
        function.layout.insert_inst(*inst, branch);
    }
    let mut cursor = FuncCursor::new(function);
    cursor.goto_inst(branch);
    let values: Vec<_> = pairs
        .iter()
        .map(|(a, b)| {
            let a = cursor.func.dfg.resolve_aliases(*a);
            let b = cursor.func.dfg.resolve_aliases(*b);
            ir::BlockArg::Value(if a == b {
                a
            } else {
                cursor.ins().select(test, a, b)
            })
        })
        .collect();
    let destination = cursor.func.dfg.block_call(join, &values);
    cursor.func.dfg.insts[branch] = ir::InstructionData::Jump {
        opcode: ir::Opcode::Jump,
        destination,
    };
    for block in left.blocks.iter().chain(&right.blocks) {
        cursor.func.layout.remove_block_and_insts(*block);
    }
}

/// Predicates the diamond `head` heads, where its join values allow it (`selects_within_budget`); true where it did.
pub(super) fn predicate_head(
    function: &mut ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    head: ir::Block,
) -> bool {
    let Some(diamond) = diamond_of(function, cfg, used, head) else {
        return false;
    };
    let Some(pairs) = joined_values(function, &diamond) else {
        return false;
    };
    if !selects_within_budget(function, &pairs) {
        return false;
    }
    predicate(function, diamond, &pairs);
    true
}
