//! Control-edge, backedge-poll, and Math-intrinsic emission helpers for `u-jit`.

use quench_emit::codegen::ir;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::call_native::{math_of_operands, math_operands};
use quench_runtime::staged::machine::{Binary, Relation};
use quench_runtime::staged::poll::back_edge_poll;
use quench_runtime::staged::{ArithFrame, Domain, Frame, NumericStage, Stage, emit_stage_rules};

use crate::compiled::object_slots::Emit;

use super::entry::{EntryState, POLL_CHUNK};
use super::super::exit::ExitEmitter;
use super::super::frame::UjitFrame;
use super::super::input::{LoopSnapshot, MathSite};
use super::super::plan::RegRep;

pub(super) fn emit_math_site(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    site: MathSite,
    miss: ir::Block,
) -> bool {
    use quench_runtime::staged::call_native::MathCall;
    use quench_runtime::staged::math::FloatUnary;
    let callee = frame.tagged(stage, site.callee);
    let same = stage.eq_imm(callee, site.expected_callee);
    if stage.guard(same, miss).is_none() {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    }
    if frame.plan.exact_mode && matches!(site.call, MathCall::Unary(FloatUnary::Abs)) {
        return emit_exact_abs(stage, frame, site, miss);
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

fn emit_exact_abs(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    site: MathSite,
    miss: ir::Block,
) -> bool {
    use quench_edge::Kind;
    use quench_runtime::staged::math::{FloatUnary, unary};
    use quench_runtime::staged::value::is_kind;
    use super::super::exit::box_register;
    match frame.plan.rep(site.first) {
        RegRep::Int32 => {
            let x = frame.read_var(stage, site.first);
            let Some(abs_x) = emit_i32_abs_guarded(stage, x, miss) else {
                emit_stage_rules::goto(stage.builder, miss, &[]);
                return true;
            };
            frame.write_var(stage, site.result, abs_x, RegRep::Int32);
        }
        RegRep::Float64 { .. } => {
            let x = frame.read_var(stage, site.first);
            let abs_x = unary(stage, FloatUnary::Abs, x);
            frame.write_var(stage, site.result, abs_x, RegRep::Float64 { lua_float: true });
        }
        _ => {
            let tagged = frame.tagged(stage, site.first);
            let is_int = is_kind(stage, tagged, Kind::Int32);
            let Some(res) = stage.choose_leaving(
                is_int,
                |s| {
                    let narrow = s.narrow(tagged);
                    let abs_i = emit_i32_abs_guarded(s, narrow, miss)?;
                    Some(box_register(s, RegRep::Int32, abs_i))
                },
                |s| {
                    let is_dbl = is_kind(s, tagged, Kind::Double);
                    s.guard(is_dbl, miss)?;
                    let f = s.f64_from_bits(tagged);
                    let abs_f = unary(s, FloatUnary::Abs, f);
                    Some(box_register(s, RegRep::Float64 { lua_float: true }, abs_f))
                },
            ) else {
                emit_stage_rules::goto(stage.builder, miss, &[]);
                return true;
            };
            frame.write_var(stage, site.result, res, RegRep::Tagged);
        }
    }
    false
}

fn emit_i32_abs_guarded(
    stage: &mut Emit<'_, '_>,
    x: ir::Value,
    miss: ir::Block,
) -> Option<ir::Value> {
    let not_min =
        emit_stage_rules::compare_imm(stage.builder, Relation::NotEqual, x, i64::from(i32::MIN));
    stage.guard(not_min, miss)?;
    let is_neg = emit_stage_rules::compare_imm(stage.builder, Relation::SignedLess, x, 0);
    let zero = stage.i32_constant(0);
    let neg_x = emit_stage_rules::binary(stage.builder, Binary::Sub, zero, x);
    Some(emit_stage_rules::select(stage.builder, is_neg, neg_x, x))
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

pub(super) fn resolve_edge(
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

pub(super) fn resolve_branch(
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
    let Some(chunk_var) = entry.chunk_var else {
        return;
    };
    let chunk = stage.builder.use_var(chunk_var);
    let next_chunk = emit_stage_rules::binary_imm(stage.builder, Binary::Sub, chunk, 1);
    stage.builder.def_var(chunk_var, next_chunk);
    let fast =
        emit_stage_rules::compare_imm(stage.builder, Relation::SignedGreater, next_chunk, 0);
    let refill_blk = stage.builder.create_block();
    let continue_blk = stage.builder.create_block();
    stage.builder.set_cold_block(refill_blk);
    emit_stage_rules::branch_if(stage.builder, fast, (continue_blk, &[]), (refill_blk, &[]));
    stage.builder.switch_to_block(refill_blk);
    emit_backedge_refill(
        stage,
        entry,
        (chunk_var, entry.remaining_var),
        poll_miss,
        next_chunk,
        continue_blk,
    );
    stage.builder.switch_to_block(continue_blk);
}

fn emit_backedge_refill(
    stage: &mut Emit<'_, '_>,
    entry: &EntryState,
    (chunk_var, remaining_var): (quench_emit::Variable, Option<quench_emit::Variable>),
    poll_miss: ir::Block,
    next_chunk: ir::Value,
    continue_blk: ir::Block,
) {
    let _ = back_edge_poll(stage, entry.attention, poll_miss);
    if let Some(remaining_var) = remaining_var {
        let remaining = stage.builder.use_var(remaining_var);
        let total = emit_stage_rules::binary(stage.builder, Binary::Add, remaining, next_chunk);
        let ok =
            emit_stage_rules::compare_imm(stage.builder, Relation::SignedGreaterEqual, total, 0);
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
        stage.builder.def_var(chunk_var, new_chunk);
        stage.builder.def_var(remaining_var, new_rem);
    } else {
        let chunk_limit = stage.i32_constant(POLL_CHUNK);
        stage.builder.def_var(chunk_var, chunk_limit);
    }
    emit_stage_rules::goto(stage.builder, continue_blk, &[]);
}
