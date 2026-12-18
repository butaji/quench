//! Staged `Emit` lowering for `Depth::Full` `u-jit` loop regions.

mod entry;

use std::sync::Arc;

use quench_emit::Builder;
use quench_emit::call_signature::word_signature;
use quench_emit::codegen::ir;
use quench_emit::codegen::ir::types;
use quench_emit::codegen::isa::TargetIsa;
use quench_emit::jit_backend::{builder as jit_builder, compile_function, target_isa};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::call_native::{math_of_operands, math_operands};
use quench_runtime::staged::machine::{Binary, Relation};
use quench_runtime::staged::poll::back_edge_poll;
use quench_runtime::staged::{
    ArithFrame, DecodeContext, Domain, Frame, NumericStage, Operation, Stage, Step,
    emit_stage_rules, step,
};

use crate::compiled::object_slots::Emit;
use crate::compiled::{EmitProof, NativeCompileRejection};

use self::entry::{EntryState, POLL_CHUNK, load_entry_state};
use super::UjitLowered;
use super::exit::ExitEmitter;
use super::frame::{LoopControl, UjitFrame};
use super::input::{LoopSnapshot, MathSite, lookup_sorted};
use super::plan::{LoopPlan, RegRep};

const REGION_PARAMS: usize = 4;
const REGION_RETURNS: usize = 2;
const ENTRY_PARAM_CONTEXT: usize = 0;
const ENTRY_PARAM_THIS: usize = 1;
const ENTRY_PARAM_REGISTERS: usize = 3;

/// Lowers and compiles `snapshot` into executable machine code for a `Depth::Full` loop region.
pub fn compile_loop(snapshot: LoopSnapshot) -> UjitLowered {
    let plan = super::plan::analyze(&snapshot);
    let Some(isa) = target_isa() else {
        return refused_lowered(snapshot, NativeCompileRejection::Cranelift);
    };
    lower_with_isa(snapshot, &plan, isa)
}

fn refused_lowered(snapshot: LoopSnapshot, err: NativeCompileRejection) -> UjitLowered {
    UjitLowered {
        stable: snapshot.stable,
        roots: snapshot.roots,
        clif: None,
        exits: 0,
        code: Err(err),
    }
}

fn lower_with_isa(
    snapshot: LoopSnapshot,
    plan: &LoopPlan,
    isa: Arc<dyn TargetIsa>,
) -> UjitLowered {
    let sig = word_signature(isa.default_call_conv(), REGION_PARAMS, REGION_RETURNS, types::I64);
    let mut func = ir::Function::with_name_signature(ir::UserFuncName::default(), sig);
    let exits = build_function(&mut func, &*isa, &snapshot, plan);
    let clif = snapshot.dump_clif.then(|| func.display().to_string());
    let code = compile_function(func, &*isa, Some(snapshot.max_code_bytes), |compiled, _| {
        Ok(compiled.code_buffer().to_vec())
    });
    UjitLowered {
        stable: snapshot.stable,
        roots: snapshot.roots,
        clif,
        exits,
        code,
    }
}

fn build_function(
    func: &mut ir::Function,
    isa: &dyn TargetIsa,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
) -> usize {
    jit_builder::build(func, isa, |builder, params| {
        let entry_miss = builder.create_block();
        let entry_args = (
            params[ENTRY_PARAM_CONTEXT],
            params[ENTRY_PARAM_THIS],
            params[ENTRY_PARAM_REGISTERS],
        );
        let entry = load_entry_state(builder, snapshot, plan, entry_args, entry_miss);
        let loop_blocks = create_loop_blocks(builder, plan, snapshot.instructions.len());
        if let Some(header_block) = loop_blocks[0] {
            emit_stage_rules::goto(builder, header_block, &[]);
        }
        let mut exits = ExitEmitter {
            snapshot,
            plan,
            context: entry.context,
            registers: entry.registers,
            chunk_var: entry.chunk_var,
            remaining_var: entry.remaining_var,
            vars: &entry.vars,
            entry_miss,
            exits: Vec::new(),
        };
        emit_body_blocks(builder, snapshot, plan, &entry, &mut exits, &loop_blocks);
        exits.finish_exits(builder)
    })
}

fn create_loop_blocks(
    builder: &mut Builder<'_>,
    plan: &LoopPlan,
    len: usize,
) -> Box<[Option<ir::Block>]> {
    (0..len)
        .map(|off| {
            (plan.reachable.contains(off) && plan.branch_targets.contains(off))
                .then(|| builder.create_block())
        })
        .collect()
}

fn emit_body_blocks<'a>(
    builder: &mut Builder<'_>,
    snapshot: &'a LoopSnapshot,
    plan: &'a LoopPlan,
    entry: &'a EntryState,
    exits: &mut ExitEmitter<'a>,
    loop_blocks: &[Option<ir::Block>],
) {
    let mut stage = Emit {
        builder,
        property_values: None,
        gate: entry.payload,
        payload: entry.payload,
        counts_clear_proven: entry.hoisted.store_watch_clean,
    };
    let mut frame = new_frame(snapshot, plan, entry, exits);
    let mut terminated = true;
    for off in 0..snapshot.instructions.len() {
        if !plan.reachable.contains(off) {
            continue;
        }
        let pc = snapshot.header + off as u32;
        if let Some(blk) = loop_blocks[off] {
            if !terminated {
                emit_stage_rules::goto(stage.builder, blk, &[]);
            }
            stage.builder.switch_to_block(blk);
            frame.reset_block_caches(pc);
            terminated = false;
        }
        if !terminated {
            terminated = emit_instruction(&mut stage, &mut frame, entry, loop_blocks, (off, pc));
        }
    }
    if !terminated {
        let exit = frame.exits.block_for(stage.builder, snapshot.backedge + 1);
        emit_stage_rules::goto(stage.builder, exit, &[]);
    }
}

fn new_frame<'a, 'b>(
    snapshot: &'a LoopSnapshot,
    plan: &'a LoopPlan,
    entry: &'a EntryState,
    exits: &'b mut ExitEmitter<'a>,
) -> UjitFrame<'a, 'b> {
    let entry_miss = exits.entry_miss;
    UjitFrame {
        snapshot,
        plan,
        hoisted: &entry.hoisted,
        exits,
        vars: &entry.vars,
        this_word: entry.this_word,
        capture_word: entry.capture_word,
        current_pc: snapshot.header,
        current_off: 0,
        current_miss: entry_miss,
        current_element_base: None,
        block_views: Vec::new(),
        block_shapes: Vec::new(),
        block_layouts: Vec::new(),
    }
}

fn emit_instruction(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    loop_blocks: &[Option<ir::Block>],
    (off, pc): (usize, u32),
) -> bool {
    let snapshot = frame.snapshot;
    let miss = frame.exits.block_for(stage.builder, pc);
    frame.current_pc = pc;
    frame.current_off = off;
    frame.current_miss = miss;
    if !snapshot.admitted.contains(off) {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    }
    if let Some(&math_site) = lookup_sorted(&snapshot.math_calls, pc) {
        return emit_math_site(stage, frame, math_site, miss);
    }
    emit_staged_insn(stage, frame, entry, loop_blocks, (off, pc), miss)
}

fn emit_staged_insn(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    loop_blocks: &[Option<ir::Block>],
    (off, pc): (usize, u32),
    miss: ir::Block,
) -> bool {
    let snapshot = frame.snapshot;
    let insn = snapshot.instructions[off];
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    let Some(op) = Operation::<ir::Value, EmitProof>::decode_projected(
        insn,
        ctx,
        (|| EmitProof::Allocation, EmitProof::GlobalRead),
        false,
    ) else {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    };
    let post_write = post_write_dest(&op);
    frame.current_element_base = element_base_of(&op);
    let outcome = step(stage, frame, op);
    frame.current_element_base = None;
    handle_step_outcome(
        stage,
        frame,
        entry,
        loop_blocks,
        (pc, insn.jump_target(), post_write),
        outcome,
    )
}

fn post_write_dest(op: &Operation<ir::Value, EmitProof>) -> Option<Register> {
    match *op {
        Operation::GetField { destination, .. } | Operation::ElementRead { destination, .. } => {
            Some(destination)
        }
        _ => None,
    }
}

fn element_base_of(op: &Operation<ir::Value, EmitProof>) -> Option<Register> {
    match *op {
        Operation::ElementRead { base, .. } | Operation::ElementWrite { base, .. } => Some(base),
        _ => None,
    }
}

fn handle_step_outcome(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    loop_blocks: &[Option<ir::Block>],
    (pc, taken_pc, post_write): (u32, u32, Option<Register>),
    outcome: Step<ir::Value, LoopControl>,
) -> bool {
    match outcome {
        Step::Value(word) => {
            if let Some(dest) = post_write {
                frame.write_var(stage, dest, word, RegRep::Tagged);
            }
            false
        }
        Step::Control(ctrl) => {
            resolve_step_control(stage, frame, entry, loop_blocks, (pc, taken_pc), ctrl)
        }
        Step::Unresolved => {
            emit_stage_rules::goto(stage.builder, frame.current_miss, &[]);
            true
        }
    }
}

fn resolve_step_control(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    loop_blocks: &[Option<ir::Block>],
    (pc, taken_pc): (u32, u32),
    ctrl: LoopControl,
) -> bool {
    match ctrl {
        LoopControl::Jump => {
            resolve_edge(stage, frame.exits, entry, frame.snapshot, loop_blocks, pc, taken_pc);
            true
        }
        LoopControl::Branch(cond) => {
            let (exits, snap) = (&mut *frame.exits, frame.snapshot);
            resolve_branch(stage, exits, entry, snap, loop_blocks, (pc, taken_pc, pc + 1), cond)
        }
        LoopControl::Return(val) => {
            match entry.payload {
                Some(payload) => frame.exits.emit_return(stage, payload, pc, val),
                None => emit_stage_rules::goto(stage.builder, frame.current_miss, &[]),
            }
            true
        }
    }
}

fn emit_math_site(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    site: MathSite,
    miss: ir::Block,
) -> bool {
    let callee = frame.tagged(stage, site.callee);
    let same = stage.eq_imm(callee, site.expected_callee);
    if stage.guard(same, miss).is_none() {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    }
    let Some((domain, word)) = eval_math_operands(stage, frame, site, miss) else {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    };
    let rep = match domain {
        Domain::Int32 => RegRep::Int32,
        Domain::Float64 => RegRep::Float64 { lua_float: frame.plan.exact_mode },
    };
    frame.write_var(stage, site.result, word, rep);
    false
}

fn eval_math_operands(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    site: MathSite,
    miss: ir::Block,
) -> Option<(Domain, ir::Value)> {
    let a = read_math_arg(stage, frame, site, site.first, miss)?;
    if let Some(second) = site.second {
        let b = read_math_arg(stage, frame, site, second, miss)?;
        math_of_operands(stage, site.call, &[a, b])
    } else {
        math_of_operands(stage, site.call, &[a])
    }
}

fn read_math_arg(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    site: MathSite,
    reg: Register,
    miss: ir::Block,
) -> Option<ir::Value> {
    let op = Operand::register(reg);
    match math_operands(site.call) {
        Domain::Int32 => frame.int32_operand(stage, op, miss).map(|v| v.word()),
        Domain::Float64 => frame.number_operand(stage, op, miss).map(|v| v.word()),
    }
}

fn resolve_edge(
    stage: &mut Emit<'_, '_>,
    exits: &mut ExitEmitter<'_>,
    entry: &EntryState,
    snapshot: &LoopSnapshot,
    loop_blocks: &[Option<ir::Block>],
    from_pc: u32,
    target_pc: u32,
) {
    let Some(target_block) = target_pc
        .checked_sub(snapshot.header)
        .and_then(|off| loop_blocks.get(off as usize).copied().flatten())
    else {
        let exit = exits.block_for(stage.builder, target_pc);
        emit_stage_rules::goto(stage.builder, exit, &[]);
        return;
    };
    if target_pc <= from_pc {
        let poll_miss = exits.block_for(stage.builder, target_pc);
        emit_backedge_poll(stage, entry, poll_miss);
    }
    emit_stage_rules::goto(stage.builder, target_block, &[]);
}

fn resolve_branch(
    stage: &mut Emit<'_, '_>,
    exits: &mut ExitEmitter<'_>,
    entry: &EntryState,
    snapshot: &LoopSnapshot,
    loop_blocks: &[Option<ir::Block>],
    (from_pc, taken_pc, fall_pc): (u32, u32, u32),
    cond: ir::Value,
) -> bool {
    let taken_blk = branch_target_block(stage, exits, snapshot, loop_blocks, taken_pc);
    let fall_off = fall_pc.checked_sub(snapshot.header).map(|o| o as usize);
    let (fall_blk, cont) = match fall_off.filter(|_| fall_pc <= snapshot.backedge) {
        Some(o) if loop_blocks[o].is_some() => (loop_blocks[o].expect("checked"), None),
        Some(_) => {
            let blk = stage.builder.create_block();
            (blk, Some(blk))
        }
        None => (exits.block_for(stage.builder, fall_pc), None),
    };
    let taken_is_back =
        taken_pc <= from_pc && taken_pc >= snapshot.header && taken_pc <= snapshot.backedge;
    let final_taken = if taken_is_back { stage.builder.create_block() } else { taken_blk };
    emit_stage_rules::branch_if(stage.builder, cond, (final_taken, &[]), (fall_blk, &[]));
    if taken_is_back {
        stage.builder.switch_to_block(final_taken);
        let poll_miss = exits.block_for(stage.builder, taken_pc);
        emit_backedge_poll(stage, entry, poll_miss);
        emit_stage_rules::goto(stage.builder, taken_blk, &[]);
    }
    if let Some(cont_blk) = cont {
        stage.builder.switch_to_block(cont_blk);
        return false;
    }
    true
}

fn branch_target_block(
    stage: &mut Emit<'_, '_>,
    exits: &mut ExitEmitter<'_>,
    snapshot: &LoopSnapshot,
    loop_blocks: &[Option<ir::Block>],
    target_pc: u32,
) -> ir::Block {
    target_pc
        .checked_sub(snapshot.header)
        .and_then(|off| loop_blocks.get(off as usize).copied().flatten())
        .unwrap_or_else(|| exits.block_for(stage.builder, target_pc))
}

fn emit_backedge_poll(stage: &mut Emit<'_, '_>, entry: &EntryState, poll_miss: ir::Block) {
    let chunk = stage.builder.use_var(entry.chunk_var);
    let next_chunk = emit_stage_rules::binary_imm(stage.builder, Binary::Sub, chunk, 1);
    stage.builder.def_var(entry.chunk_var, next_chunk);
    let fast =
        emit_stage_rules::compare_imm(stage.builder, Relation::SignedGreater, next_chunk, 0);
    let refill_blk = stage.builder.create_block();
    let continue_blk = stage.builder.create_block();
    stage.builder.set_cold_block(refill_blk);
    emit_stage_rules::branch_if(stage.builder, fast, (continue_blk, &[]), (refill_blk, &[]));
    stage.builder.switch_to_block(refill_blk);
    emit_backedge_refill(stage, entry, poll_miss, next_chunk, continue_blk);
    stage.builder.switch_to_block(continue_blk);
}

fn emit_backedge_refill(
    stage: &mut Emit<'_, '_>,
    entry: &EntryState,
    poll_miss: ir::Block,
    next_chunk: ir::Value,
    continue_blk: ir::Block,
) {
    let _ = back_edge_poll(stage, entry.attention, poll_miss);
    let remaining = stage.builder.use_var(entry.remaining_var);
    let total = emit_stage_rules::binary(stage.builder, Binary::Add, remaining, next_chunk);
    let ok = emit_stage_rules::compare_imm(stage.builder, Relation::SignedGreaterEqual, total, 0);
    let _ = stage.guard(ok, poll_miss);
    let chunk_limit = stage.i32_constant(POLL_CHUNK);
    let over = emit_stage_rules::compare_imm(
        stage.builder,
        Relation::SignedGreater,
        total,
        i64::from(POLL_CHUNK),
    );
    let new_chunk = emit_stage_rules::select(stage.builder, over, chunk_limit, total);
    let new_rem = emit_stage_rules::binary(stage.builder, Binary::Sub, total, new_chunk);
    stage.builder.def_var(entry.chunk_var, new_chunk);
    stage.builder.def_var(entry.remaining_var, new_rem);
    emit_stage_rules::goto(stage.builder, continue_blk, &[]);
}
