//! Marker guard emission and unboxed inlined-return emission for `u-jit`.

use quench_edge::ShapeId;
use quench_emit::codegen::ir;
use quench_runtime::Value;
use quench_runtime::bytecode::{Atom, FieldBase, FieldLookup, Register};
use quench_runtime::staged::{Frame, Operation, Stage, Step, emit_stage_rules, step};

use crate::compiled::object_slots::Emit;

use super::super::emit_loop::EntryState;
use super::super::frame::UjitFrame;
use super::super::plan::RegRep;
use super::{CallSiteGuard, GuardKind, InlinedReceiver, InlinedReturn};

/// Emits the inline guard, binds the callee's `this` variable, and copies argument registers.
/// Returns `true` if a guard statically failed and jumped to `miss`.
pub(in crate::compiled::u_jit) fn emit_marker_guard(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    guard: &CallSiteGuard,
    miss: ir::Block,
) -> bool {
    let recv_word = resolve_receiver_word(stage, frame, guard.receiver);
    let guarded_shape = match &guard.guard {
        GuardKind::Identity { callee_reg, expected_callee } => {
            match guard_identity(stage, frame, (*callee_reg, *expected_callee), miss) {
                Some(shape) => shape,
                None => return terminate_miss(stage, miss),
            }
        }
        GuardKind::MethodInherited { shape, .. } => {
            if guard_method_step(stage, frame, guard.receiver, None).is_none() {
                return terminate_miss(stage, miss);
            }
            Some(*shape)
        }
        GuardKind::MethodOwn { entry: read, expected_callee } => {
            if guard_method_step(stage, frame, guard.receiver, Some(*expected_callee)).is_none() {
                return terminate_miss(stage, miss);
            }
            Some(read.shape)
        }
    };
    stage.builder.def_var(entry.inlined_this[guard.frame], recv_word);
    frame.this_word = recv_word;
    reset_this_caches(frame, guarded_shape);
    bind_inline_args(stage, frame, &guard.args);
    false
}

fn guard_identity(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    (callee_reg, expected_callee): (Register, u64),
    miss: ir::Block,
) -> Option<Option<ShapeId>> {
    let callee = frame.tagged(stage, callee_reg);
    let same = stage.eq_imm(callee, expected_callee);
    stage.guard(same, miss)?;
    Some(None)
}

fn guard_method_step(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    receiver: InlinedReceiver,
    expected_callee: Option<u64>,
) -> Option<()> {
    let base = match receiver {
        InlinedReceiver::Reg(r) => FieldBase::register(r),
        InlinedReceiver::ParentThis => FieldBase::THIS,
        InlinedReceiver::Undefined => return None,
    };
    let op = Operation::GetField {
        destination: Register::from_raw(0),
        base,
        lookup: FieldLookup::Atom {
            atom: Atom::from_raw(0),
            base,
            cache_site: 0,
        },
    };
    frame.override_plan = Some(super::super::frame::PlanOverride::Marker(frame.current_off));
    let outcome = step(stage, frame, op);
    frame.override_plan = None;
    let Step::Value(loaded) = outcome else {
        return None;
    };
    if let Some(expected) = expected_callee {
        let same = stage.eq_imm(loaded, expected);
        stage.guard(same, frame.current_miss)?;
    }
    Some(())
}

/// Emits an unboxed return move + jump for an inlined callee `Return` instruction.
pub(in crate::compiled::u_jit) fn emit_inlined_return(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    loop_blocks: &[Option<ir::Block>],
    ret: InlinedReturn,
    value_reg: Register,
) {
    if let Some(return_pc) = ret.return_pc {
        let boxed = frame.tagged(stage, value_reg);
        match entry.payload {
            Some(payload) => frame.exits.emit_return(stage, payload, return_pc, boxed),
            None => emit_stage_rules::goto(stage.builder, frame.current_miss, &[]),
        }
        return;
    }
    if let Some(dst) = ret.result {
        let raw = frame.read_var(stage, value_reg);
        let src_rep = frame.plan.rep(value_reg);
        frame.write_var(stage, dst, raw, src_rep);
    }
    if let Some(blk) = loop_blocks.get(ret.continuation).copied().flatten() {
        emit_stage_rules::goto(stage.builder, blk, &[]);
    } else {
        emit_stage_rules::goto(stage.builder, frame.current_miss, &[]);
    }
}

fn resolve_receiver_word(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    recv: InlinedReceiver,
) -> ir::Value {
    match recv {
        InlinedReceiver::Reg(r) => frame.tagged(stage, r),
        InlinedReceiver::ParentThis => frame.this_word,
        InlinedReceiver::Undefined => stage.constant(Value::UNDEFINED.to_bits()),
    }
}

fn reset_this_caches(frame: &mut UjitFrame<'_, '_>, guarded_shape: Option<ShapeId>) {
    frame.block_shapes.retain(|&(o, _)| o != quench_runtime::staged::property::Owner::This);
    frame.block_layouts.retain(|&(o, _, _)| o != quench_runtime::staged::property::Owner::This);
    if let Some(shape) = guarded_shape {
        frame.block_shapes.push((quench_runtime::staged::property::Owner::This, shape));
    }
}

fn bind_inline_args(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    args: &[(Register, Option<Register>)],
) {
    let undef = stage.constant(Value::UNDEFINED.to_bits());
    for &(dst, src_opt) in args {
        match src_opt {
            Some(src) => {
                let val = frame.read_var(stage, src);
                let src_rep = frame.plan.rep(src);
                frame.write_var(stage, dst, val, src_rep);
            }
            None => frame.write_var(stage, dst, undef, RegRep::Tagged),
        }
    }
}

fn terminate_miss(stage: &mut Emit<'_, '_>, miss: ir::Block) -> bool {
    emit_stage_rules::goto(stage.builder, miss, &[]);
    true
}
