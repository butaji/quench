//! Preheader loading, live-at-entry unboxing, realm guards, and invariant hoisting for `u-jit`.

use std::mem::offset_of;

use quench_edge::Kind;
use quench_emit::codegen::ir;
use quench_emit::codegen::ir::types;
use quench_emit::{Builder, Variable};
use quench_runtime::Value;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::frame::{CONTEXT_BODY, VALUE_WORD_BYTES};
use quench_runtime::staged::machine::{Binary, Lane, Relation};
use quench_runtime::staged::region::Region;
use quench_runtime::staged::value::is_kind;
use quench_runtime::staged::{NumericStage, Stage, emit_stage_rules};
use quench_runtime::vm::engine_types::CallContext;

use crate::compiled::Crossing;
use crate::compiled::object_slots::Emit;

use super::super::frame::{emit_unbox_bool, emit_unbox_f64};
use super::super::input::LoopSnapshot;
use super::super::plan::{LoopPlan, RegRep};
use super::super::property::{HoistedState, hoist_preheader};

pub(super) const POLL_CHUNK: i32 = 1024;

/// Runtime header words and hoisted preheader data held across a compiled `u-jit` loop body.
pub struct EntryState {
    pub context: ir::Value,
    pub this_word: ir::Value,
    pub registers: ir::Value,
    pub attention: ir::Value,
    pub capture_word: Option<ir::Value>,
    pub payload: Option<ir::Value>,
    pub chunk_var: Variable,
    pub remaining_var: Variable,
    pub vars: Vec<Variable>,
    pub hoisted: HoistedState,
}

pub fn load_entry_state(
    builder: &mut Builder<'_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    (context, this_word, registers): (ir::Value, ir::Value, ir::Value),
    entry_miss: ir::Block,
) -> EntryState {
    let mut stage = Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
        counts_clear_proven: false,
    };
    let attention = load_attention(&mut stage, context);
    let (chunk_var, remaining_var) = init_budget_vars(&mut stage, context);
    let payload = load_adapter_payload(&mut stage, snapshot, context);
    stage.payload = payload;
    stage.gate = payload;
    guard_realm(&mut stage, snapshot, context, entry_miss);
    let capture_word = load_capture_word(&mut stage, snapshot, registers);
    let vars = init_entry_vars(&mut stage, snapshot, plan, registers, entry_miss);
    let hoisted = hoist_preheader(&mut stage, snapshot, plan, &vars, entry_miss);
    EntryState {
        context,
        this_word,
        registers,
        attention,
        capture_word,
        payload,
        chunk_var,
        remaining_var,
        vars,
        hoisted,
    }
}

fn load_attention(stage: &mut Emit<'_, '_>, context: ir::Value) -> ir::Value {
    let interrupt_off = offset_of!(CallContext, head.interrupt) as i32;
    stage.load_u64(Region::Dispatch.readonly(), context, interrupt_off)
}

fn init_budget_vars(stage: &mut Emit<'_, '_>, context: ir::Value) -> (Variable, Variable) {
    let backedges_off = offset_of!(CallContext, head.backedges) as i32;
    let flags = stage.builder.region_flags(Region::Dispatch.mutable(), backedges_off);
    let budget = emit_stage_rules::load(stage.builder, Lane::I32, flags, context, backedges_off);
    let chunk_limit = stage.i32_constant(POLL_CHUNK);
    let over = emit_stage_rules::compare_imm(
        stage.builder,
        Relation::SignedGreater,
        budget,
        i64::from(POLL_CHUNK),
    );
    let chunk = emit_stage_rules::select(stage.builder, over, chunk_limit, budget);
    let remaining = emit_stage_rules::binary(stage.builder, Binary::Sub, budget, chunk);
    let chunk_var = stage.builder.declare_var(types::I32);
    let remaining_var = stage.builder.declare_var(types::I32);
    stage.builder.def_var(chunk_var, chunk);
    stage.builder.def_var(remaining_var, remaining);
    (chunk_var, remaining_var)
}

fn load_adapter_payload(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    context: ir::Value,
) -> Option<ir::Value> {
    if snapshot.crossing == Crossing::Bare {
        return None;
    }
    let off = offset_of!(CallContext, head.adapter_payload) as i32;
    Some(stage.load_u64(Region::Dispatch.readonly(), context, off))
}

fn guard_realm(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    context: ir::Value,
    entry_miss: ir::Block,
) {
    let Some((expected_global, realm_offset)) = snapshot.realm_proof else {
        return;
    };
    let vm_off = offset_of!(CallContext, head.vm) as i32;
    let vm = stage.load_u64(Region::Dispatch.readonly(), context, vm_off);
    let globals = stage.load_u64(Region::Dispatch.mutable(), vm, realm_offset);
    let same = stage.eq_imm(globals, expected_global);
    let _ = stage.guard(same, entry_miss);
}

fn load_capture_word(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    registers: ir::Value,
) -> Option<ir::Value> {
    if !snapshot.uses_captures {
        return None;
    }
    let offset = -((CONTEXT_BODY as i32) * (VALUE_WORD_BYTES as i32));
    Some(stage.load_u64(Region::Frame.readonly(), registers, offset))
}

fn init_entry_vars(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    registers: ir::Value,
    entry_miss: ir::Block,
) -> Vec<Variable> {
    let mut vars = Vec::with_capacity(usize::from(snapshot.register_count));
    for idx in 0..snapshot.register_count {
        let reg = Register::from_raw(idx);
        let rep = plan.rep(reg);
        let var = stage.builder.declare_var(rep.clif_type());
        if snapshot.is_live_at(snapshot.header, idx) {
            let offset = i32::from(idx) * (VALUE_WORD_BYTES as i32);
            let tagged = stage.load_u64(Region::Frame.mutable(), registers, offset);
            if let Some(val) = unbox_entry_value(stage, tagged, rep, entry_miss) {
                stage.builder.def_var(var, val);
            }
        } else if plan.modified_regs.contains(usize::from(idx)) {
            let val = default_entry_value(stage, rep);
            stage.builder.def_var(var, val);
        }
        vars.push(var);
    }
    vars
}

fn unbox_entry_value(
    stage: &mut Emit<'_, '_>,
    tagged: ir::Value,
    rep: RegRep,
    entry_miss: ir::Block,
) -> Option<ir::Value> {
    match rep {
        RegRep::Tagged => Some(tagged),
        RegRep::Int32 => {
            let is_int = is_kind(stage, tagged, Kind::Int32);
            stage.guard(is_int, entry_miss)?;
            Some(stage.narrow(tagged))
        }
        RegRep::Bool => emit_unbox_bool(stage, tagged, entry_miss),
        RegRep::Float64 { lua_float } => emit_unbox_f64(stage, tagged, lua_float, entry_miss),
    }
}

fn default_entry_value(stage: &mut Emit<'_, '_>, rep: RegRep) -> ir::Value {
    match rep {
        RegRep::Int32 => stage.i32_constant(0),
        RegRep::Bool => emit_stage_rules::constant(stage.builder, Lane::I8, 0),
        RegRep::Float64 { .. } => stage.f64_constant(0.0),
        RegRep::Tagged => stage.constant(Value::UNDEFINED.to_bits()),
    }
}
