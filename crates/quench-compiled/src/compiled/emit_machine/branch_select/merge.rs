//! The predicated diamonds' merge side: a short circuit of total tests becomes one test, its instructions hoisted above the branch.

use super::cost::Uses;
use super::paths::shortcut;
use cranelift_codegen::{
    cursor::{Cursor, FuncCursor},
    flowgraph::ControlFlowGraph,
    ir::{self, InstBuilder},
};

/// Places the total instruction `inst` before `branch`, or, where an instruction of the branch's block before it
/// already computes the same operation on the same operands, makes its result that one's.
fn hoist(function: &mut ir::Function, inst: ir::Inst, branch: ir::Inst) {
    let block = function.layout.inst_block(branch).expect("a placed branch");
    let [result] = function.dfg.inst_results(inst) else {
        return function.layout.insert_inst(inst, branch);
    };
    let (result, ty) = (*result, function.dfg.value_type(*result));
    let pool = &function.dfg.value_lists;
    let same = function
        .layout
        .block_insts(block)
        .take_while(|at| *at != branch)
        .find(|at| {
            let results = function.dfg.inst_results(*at);
            function.dfg.insts[*at].eq(&function.dfg.insts[inst], pool)
                && results.len() == 1
                && function.dfg.value_type(results[0]) == ty
        });
    match same {
        Some(at) => {
            let existing = function.dfg.first_result(at);
            function.dfg.clear_results(inst);
            function.dfg.change_to_alias(result, existing);
        }
        None => function.layout.insert_inst(inst, branch),
    }
}

/// The 0/1 truth of a test `value` taken where it is non-zero (`nonzero`) or zero: a comparison's own result, or its
/// complement compared again, so no boolean is compared with 0.
fn truth(cursor: &mut FuncCursor, (value, nonzero): (ir::Value, bool)) -> ir::Value {
    let value = cursor.func.dfg.resolve_aliases(value);
    if let ir::ValueDef::Result(inst, _) = cursor.func.dfg.value_def(value)
        && let ir::InstructionData::IntCompare { cond, args, .. } = cursor.func.dfg.insts[inst]
    {
        return if nonzero {
            value
        } else {
            cursor
                .ins()
                .icmp(ir::condcodes::CondCode::complement(cond), args[0], args[1])
        };
    }
    let cc = if nonzero {
        ir::condcodes::IntCC::NotEqual
    } else {
        ir::condcodes::IntCC::Equal
    };
    cursor.ins().icmp_imm_u(cc, value, 0)
}

/// Moves the link's `instructions` before `branch` and makes it branch to `edges[0]` where the head's test or the
/// link's test sends control there (each test with whether a non-zero value does), else to `edges[1]`.
fn merge(
    function: &mut ir::Function,
    branch: ir::Inst,
    head: (ir::Value, bool),
    link: (ir::Value, bool),
    edges: [ir::BlockCall; 2],
    instructions: &[ir::Inst],
) {
    for inst in instructions {
        function.layout.remove_inst(*inst);
        hoist(function, *inst, branch);
    }
    let mut cursor = FuncCursor::new(function);
    cursor.goto_inst(branch);
    let (first, second) = (truth(&mut cursor, head), truth(&mut cursor, link));
    let either = cursor.ins().bor(first, second);
    let lists = &mut cursor.func.dfg.value_lists;
    let edges = edges.map(|edge| edge.deep_clone(lists));
    cursor.func.dfg.insts[branch] = ir::InstructionData::Brif {
        opcode: ir::Opcode::Brif,
        arg: either,
        blocks: edges,
    };
}

/// Merges a conditional branch with the short circuit one of its edges starts (`shortcut`): the head's test or the
/// link's test sends control to the shared edge, and the link's remaining edge otherwise.
pub(super) fn merge_link(
    function: &mut ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    head: ir::Block,
) -> bool {
    let Some(branch) = function.layout.last_inst(head) else {
        return false;
    };
    let ir::InstructionData::Brif {
        arg, blocks: outer, ..
    } = function.dfg.insts[branch]
    else {
        return false;
    };
    for side in 0..outer.len() {
        let Some(link) = shortcut(function, cfg, used, head, side, outer) else {
            continue;
        };
        merge(
            function,
            branch,
            (arg, side == 1),
            (link.test, link.inner_side == 0),
            [link.shared, link.exit],
            &link.path.instructions,
        );
        for block in link.path.blocks.iter().chain(&link.dropped.blocks) {
            function.layout.remove_block_and_insts(*block);
        }
        return true;
    }
    false
}
