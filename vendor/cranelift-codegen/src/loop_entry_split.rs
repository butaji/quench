//! Quench: a float defined outside a call-free loop and read inside it enters the loop as a header parameter.
//!
//! No float register survives a call in the System V and AAPCS64 conventions, so a float that is live across a
//! call before the loop lives on the stack, and the allocator reloads it at every read inside the loop. As a
//! header parameter its value is copied once on the entry edge (one reload) and the loop's own range, with no
//! call to clobber it, stays in a register. Constants are left alone: they rematerialize, or fold into the
//! instruction as a memory operand, which a register would only displace.
use crate::flowgraph::ControlFlowGraph;
use crate::ir::{Block, Function, Opcode, Value, ValueDef};
use crate::loop_analysis::{Loop, LoopAnalysis};
use alloc::vec::Vec;
use cranelift_entity::{EntitySet, SecondaryMap};

/// The most floats one loop takes as parameters, below the 16 float registers the loop's own values share.
const MOST_ENTRY_FLOATS: usize = 6;

pub(crate) fn run(func: &mut Function, cfg: &ControlFlowGraph, loops: &LoopAnalysis) {
    if loops.loops().next().is_none() {
        return;
    }
    let calling = calling_loops(func, loops);
    let chosen: Vec<Loop> = loops
        .loops()
        .filter(|lp| !calling.contains(*lp))
        .filter(|lp| loops.loop_parent(*lp).is_none_or(|parent| calling.contains(parent)))
        .collect();
    for lp in chosen {
        split(func, cfg, loops, lp);
    }
}

/// The loops holding a call, with every loop around them.
fn calling_loops(func: &Function, loops: &LoopAnalysis) -> EntitySet<Loop> {
    let mut calling = EntitySet::new();
    for block in func.layout.blocks() {
        if !func.layout.block_insts(block).any(|inst| func.dfg.insts[inst].opcode().is_call()) {
            continue;
        }
        let mut containing = loops.innermost_loop(block);
        while let Some(lp) = containing {
            if !calling.insert(lp) {
                break;
            }
            containing = loops.loop_parent(lp);
        }
    }
    calling
}

/// The block that defines `value`.
fn defining_block(func: &Function, value: Value) -> Option<Block> {
    match func.dfg.value_def(value) {
        ValueDef::Result(inst, _) => func.layout.inst_block(inst),
        ValueDef::Param(block, _) => Some(block),
        _ => None,
    }
}

/// Whether `value` is a float constant, which rematerializes on its own.
fn constant(func: &Function, value: Value) -> bool {
    match func.dfg.value_def(value) {
        ValueDef::Result(inst, _) => matches!(
            func.dfg.insts[inst].opcode(),
            Opcode::F32const | Opcode::F64const | Opcode::Vconst
        ),
        _ => false,
    }
}

/// The floats defined outside `lp` that its blocks read, in first-read order.
fn entry_floats(func: &Function, loops: &LoopAnalysis, blocks: &[Block], lp: Loop) -> Vec<Value> {
    let mut seen = EntitySet::<Value>::new();
    let mut floats = Vec::new();
    for &block in blocks {
        for inst in func.layout.block_insts(block) {
            for value in func.dfg.inst_values(inst) {
                let value = func.dfg.resolve_aliases(value);
                let ty = func.dfg.value_type(value);
                if !ty.is_float() || constant(func, value) || !seen.insert(value) {
                    continue;
                }
                if defining_block(func, value).is_some_and(|def| !loops.is_in_loop(def, lp)) {
                    floats.push(value);
                }
            }
        }
    }
    floats.truncate(MOST_ENTRY_FLOATS);
    floats
}

/// Gives `lp`'s header a parameter for each float it reads from outside: the outside value on each entry edge,
/// the parameter itself on each back edge, and the parameter in place of the value at each read in the loop.
fn split(func: &mut Function, cfg: &ControlFlowGraph, loops: &LoopAnalysis, lp: Loop) {
    let header = loops.loop_header(lp);
    let preds: Vec<_> = cfg.pred_iter(header).collect();
    let plain = preds.iter().all(|pred| {
        matches!(func.dfg.insts[pred.inst].opcode(), Opcode::Jump | Opcode::Brif | Opcode::BrTable)
    });
    if !plain {
        return;
    }
    let blocks: Vec<Block> = func.layout.blocks().filter(|block| loops.is_in_loop(*block, lp)).collect();
    let floats = entry_floats(func, loops, &blocks, lp);
    if floats.is_empty() {
        return;
    }
    let mut param = SecondaryMap::<Value, Option<Value>>::new();
    for &value in &floats {
        let ty = func.dfg.value_type(value);
        param[value] = Some(func.dfg.append_block_param(header, ty));
    }
    for &block in &blocks {
        let insts: Vec<_> = func.layout.block_insts(block).collect();
        for inst in insts {
            func.dfg.map_inst_values(inst, |value| param[value].unwrap_or(value));
        }
    }
    for pred in preds {
        let back = loops.is_in_loop(pred.block, lp);
        let args: Vec<Value> = floats
            .iter()
            .map(|value| if back { param[*value].unwrap() } else { *value })
            .collect();
        let dfg = &mut func.dfg;
        for call in dfg.insts[pred.inst].branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables) {
            if call.block(&dfg.value_lists) != header {
                continue;
            }
            for &arg in &args {
                call.append_argument(arg, &mut dfg.value_lists);
            }
        }
    }
}
