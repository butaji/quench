//! Predicate small diamonds of total integer operations and bit representations.
//! Memory, calls, traps and conversions with observable failure remain control flow.

use cranelift_codegen::{
    bitset::CompoundBitSet,
    cursor::{Cursor, FuncCursor},
    entity::EntityRef,
    flowgraph::ControlFlowGraph,
    ir::{self, InstBuilder},
};
use smallvec::SmallVec;

// A conditional branch and its join jump pay for up to two speculated integer
// operations on the unselected arm. Cranelift folds constants and narrowing.
const BRANCH_WORK: usize = 2;
// Inline capacities cover small diamonds; larger paths and joins grow normally.
const INLINE_ARM_BLOCKS: usize = 4;
const INLINE_ARM_INSTRUCTIONS: usize = 8;

struct Arm {
    blocks: SmallVec<[ir::Block; INLINE_ARM_BLOCKS]>,
    instructions: SmallVec<[ir::Inst; INLINE_ARM_INSTRUCTIONS]>,
    exit: ir::BlockCall,
}

fn constant(function: &ir::Function, value: ir::Value) -> bool {
    let ir::ValueDef::Result(inst, _) = function.dfg.value_def(function.dfg.resolve_aliases(value))
    else {
        return false;
    };
    function.dfg.insts[inst].opcode() == ir::Opcode::Iconst
}

/// Resolve aliases before recording uses, including successor arguments. Rewrites
/// only reuse existing live operands; newly created results are charged below.
struct Uses {
    live: CompoundBitSet,
    original_values: usize,
}

fn used_values(function: &ir::Function) -> Uses {
    let original_values = function.dfg.num_values();
    let mut live: CompoundBitSet = CompoundBitSet::with_capacity(original_values);
    for block in function.layout.blocks() {
        for inst in function.layout.block_insts(block) {
            for value in function.dfg.inst_values(inst) {
                live.insert(function.dfg.resolve_aliases(value).index());
            }
        }
    }
    if let Some(labels) = &function.dfg.values_labels {
        for value in labels.keys() {
            live.insert(function.dfg.resolve_aliases(*value).index());
        }
    }
    Uses {
        live,
        original_values,
    }
}

fn arm(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    mut block: ir::Block,
) -> Option<Arm> {
    let mut blocks = SmallVec::new();
    let mut instructions = SmallVec::new();
    let mut work = 0;
    loop {
        if cfg.pred_iter(block).take(2).count() != 1 || !function.dfg.block_params(block).is_empty()
        {
            return None;
        }
        let last = function.layout.last_inst(block)?;
        if function.dfg.insts[last].opcode() != ir::Opcode::Jump {
            return None;
        }
        blocks.push(block);
        for inst in function.layout.block_insts(block) {
            if let ir::InstructionData::Jump { destination, .. } = function.dfg.insts[inst] {
                let next = destination.block(&function.dfg.value_lists);
                if cfg.pred_iter(next).take(2).count() != 1
                    || destination.args(&function.dfg.value_lists).len() != 0
                {
                    return Some(Arm {
                        blocks,
                        instructions,
                        exit: destination,
                    });
                }
                block = next;
                break;
            }
            let opcode = function.dfg.insts[inst].opcode();
            let representation = matches!(
                opcode,
                ir::Opcode::Ireduce
                    | ir::Opcode::Uextend
                    | ir::Opcode::Sextend
                    | ir::Opcode::Bitcast
            );
            if !representation
                && !matches!(
                    opcode,
                    ir::Opcode::Iconst
                        | ir::Opcode::Iadd
                        | ir::Opcode::Isub
                        | ir::Opcode::Band
                        | ir::Opcode::Bor
                        | ir::Opcode::Bxor
                        | ir::Opcode::Ishl
                        | ir::Opcode::Ushr
                        | ir::Opcode::Sshr
                        | ir::Opcode::Icmp
                        | ir::Opcode::Select
                )
            {
                return None;
            }
            if !function.dfg.inst_results(inst).iter().all(|value| {
                let ty = function.dfg.value_type(*value);
                (ty.is_int() || (opcode == ir::Opcode::Bitcast && ty.is_float()))
                    && ty.bits() <= ir::types::I64.bits()
            }) {
                return None;
            }
            // Icmp's I8 result alone does not bound its operand width. Keep
            // wide/vector comparisons and select conditions out of this cost model.
            if matches!(opcode, ir::Opcode::Icmp | ir::Opcode::Select)
                && !function.dfg.inst_args(inst).iter().all(|value| {
                    let ty = function.dfg.value_type(*value);
                    ty.is_int() && ty.bits() <= ir::types::I64.bits()
                })
            {
                return None;
            }
            // Pure unused boxing can precede a predicate before egraph cleanup.
            // Keep every instruction and all effect exclusions; only discount
            // genuinely unused total work. New SSA results are conservatively live.
            let live = function.dfg.inst_results(inst).iter().any(|value| {
                let index = function.dfg.resolve_aliases(*value).index();
                index >= used.original_values || used.live.contains(index)
            });
            work += usize::from(
                live && opcode != ir::Opcode::Iconst
                    && !representation
                    && !function
                        .dfg
                        .inst_args(inst)
                        .iter()
                        .all(|value| constant(function, *value)),
            );
            if work > BRANCH_WORK {
                return None;
            }
            instructions.push(inst);
        }
    }
}

// HAND-WRITTEN [emits machine code by hand]
// Why: rewrites branch arms into a single head edge by hand, emitting the control flow itself.
// Delete by: a row's Emit projection through the emit driver (compiled/emit_machine) should own the branch layout.
pub(super) fn convert(function: &mut ir::Function) -> usize {
    // Replacing two arm edges by one head edge only reduces join indegrees.
    // The original CFG therefore remains conservative for single-entry tests.
    let used = used_values(function);
    let cfg = ControlFlowGraph::with_function(function);
    let heads: Vec<_> = function.layout.blocks().collect();
    let mut converted = 0;
    for head in heads {
        if !function.layout.is_block_inserted(head) {
            continue;
        }
        let Some(branch) = function.layout.last_inst(head) else {
            continue;
        };
        let ir::InstructionData::Brif { arg, blocks, .. } = function.dfg.insts[branch] else {
            continue;
        };
        if blocks
            .iter()
            .any(|edge| edge.args(&function.dfg.value_lists).len() != 0)
        {
            continue;
        }
        let Some(left) = arm(
            function,
            &cfg,
            &used,
            blocks[0].block(&function.dfg.value_lists),
        ) else {
            continue;
        };
        let Some(right) = arm(
            function,
            &cfg,
            &used,
            blocks[1].block(&function.dfg.value_lists),
        ) else {
            continue;
        };
        let join = left.exit.block(&function.dfg.value_lists);
        if join != right.exit.block(&function.dfg.value_lists) || join == head {
            continue;
        }
        // A branch whose two edges reach one block gives that block one predecessor
        // branch, so both arms name the same blocks; removing them twice would unlink the
        // whole layout. The CFG counts no edge into the entry block either.
        let entry = function.layout.entry_block();
        if left.blocks.iter().any(|block| right.blocks.contains(block))
            || left
                .blocks
                .iter()
                .chain(&right.blocks)
                .any(|block| Some(*block) == entry)
        {
            continue;
        }
        let pairs: Vec<_> = left
            .exit
            .args(&function.dfg.value_lists)
            .zip(right.exit.args(&function.dfg.value_lists))
            .collect();
        if pairs
            .iter()
            .any(|(a, b)| !matches!((a, b), (ir::BlockArg::Value(_), ir::BlockArg::Value(_))))
        {
            continue;
        }
        let selects = pairs
            .iter()
            .filter(|(a, b)| match (a, b) {
                (ir::BlockArg::Value(a), ir::BlockArg::Value(b)) => {
                    function.dfg.resolve_aliases(*a) != function.dfg.resolve_aliases(*b)
                }
                _ => false,
            })
            .count();
        if selects > BRANCH_WORK {
            continue;
        }
        for inst in left.instructions.iter().chain(&right.instructions) {
            function.layout.remove_inst(*inst);
            function.layout.insert_inst(*inst, branch);
        }
        let mut cursor = FuncCursor::new(function);
        cursor.goto_inst(branch);
        let values: Vec<_> = pairs
            .into_iter()
            .map(|(a, b)| {
                let (ir::BlockArg::Value(a), ir::BlockArg::Value(b)) = (a, b) else {
                    unreachable!()
                };
                let a = cursor.func.dfg.resolve_aliases(a);
                let b = cursor.func.dfg.resolve_aliases(b);
                ir::BlockArg::Value(if a == b {
                    a
                } else {
                    cursor.ins().select(arg, a, b)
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
        converted += 1;
    }
    converted
}

#[cfg(test)]
mod tests;
