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

/// Whether `u-jit` enters via a `BodyEntry` register window or via `fast_entry` register args.
pub enum EntryMode {
    Registers(ir::Value),
    FastParams {
        args: Vec<ir::Value>,
        spill_slot: ir::StackSlot,
        self_func: Option<ir::FuncRef>,
    },
}

/// Runtime header words and hoisted preheader data held across a compiled `u-jit` loop or body.
pub struct EntryState {
    pub context: ir::Value,
    pub this_word: ir::Value,
    pub registers: Option<ir::Value>,
    pub spill_slot: Option<ir::StackSlot>,
    pub self_func: Option<ir::FuncRef>,
    pub attention: ir::Value,
    pub capture_word: Option<ir::Value>,
    pub payload: Option<ir::Value>,
    pub chunk_var: Option<Variable>,
    pub remaining_var: Option<Variable>,
    pub vars: Vec<Variable>,
    pub inlined_this: Vec<Variable>,
    pub hoisted: HoistedState,
}

pub fn load_entry_state(
    builder: &mut Builder<'_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    (context, this_param, captures_param): (ir::Value, ir::Value, ir::Value),
    mode: EntryMode,
    entry_miss: ir::Block,
) -> EntryState {
    let mut stage = Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
        counts_clear_proven: false,
    };
    let (registers, spill_slot, self_func) = match &mode {
        EntryMode::Registers(r) => (Some(*r), None, None),
        EntryMode::FastParams { spill_slot, self_func, .. } => {
            super::super::calls::emit::emit_stack_limit_guard(&mut stage, context, *spill_slot, entry_miss);
            (None, Some(*spill_slot), *self_func)
        }
    };
    let attention = load_attention(&mut stage, context);
    let (chunk_var, remaining_var) = init_loop_poll_vars(&mut stage, snapshot, context);
    let payload = load_adapter_payload(&mut stage, snapshot, context);
    stage.payload = payload;
    stage.gate = payload;
    guard_realm(&mut stage, snapshot, context, entry_miss);
    let (this_word, capture_word) =
        entry_this_and_captures(&mut stage, snapshot, this_param, captures_param, registers, entry_miss);
    let vars = init_entry_vars(&mut stage, snapshot, plan, &mode, entry_miss);
    let inlined_this = init_inlined_this(&mut stage, snapshot);
    let hoisted = hoist_preheader(&mut stage, snapshot, plan, &vars, this_word, entry_miss);
    EntryState {
        context,
        this_word,
        registers,
        spill_slot,
        self_func,
        attention,
        capture_word,
        payload,
        chunk_var,
        remaining_var,
        vars,
        inlined_this,
        hoisted,
    }
}

fn init_inlined_this(stage: &mut Emit<'_, '_>, snapshot: &LoopSnapshot) -> Vec<Variable> {
    let count = snapshot.inline.as_ref().map_or(0, |m| m.frames.len());
    if count == 0 {
        return Vec::new();
    }
    let undef = stage.constant(Value::UNDEFINED.to_bits());
    (0..count)
        .map(|_| {
            let var = stage.builder.declare_var(types::I64);
            stage.builder.def_var(var, undef);
            var
        })
        .collect()
}

fn init_loop_poll_vars(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    context: ir::Value,
) -> (Option<Variable>, Option<Variable>) {
    if !snapshot.has_loops() {
        return (None, None);
    }
    if snapshot.is_body() {
        let chunk_var = stage.builder.declare_var(types::I32);
        let chunk = stage.i32_constant(POLL_CHUNK);
        stage.builder.def_var(chunk_var, chunk);
        return (Some(chunk_var), None);
    }
    let (c, r) = init_budget_vars(stage, context);
    (Some(c), Some(r))
}

fn entry_this_and_captures(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    this_param: ir::Value,
    captures_param: ir::Value,
    registers: Option<ir::Value>,
    entry_miss: ir::Block,
) -> (ir::Value, Option<ir::Value>) {
    if snapshot.is_body() {
        if snapshot.uses_this {
            let valid = stage.ne_imm(this_param, Value::DELETED.to_bits());
            let _ = stage.guard(valid, entry_miss);
        }
        let capture_word = snapshot.uses_captures.then_some(captures_param);
        (this_param, capture_word)
    } else {
        let regs = registers.expect("OSR loop entry has registers pointer");
        (this_param, load_capture_word(stage, snapshot, regs))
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

fn load_realm_vm(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    context: ir::Value,
    entry_miss: ir::Block,
) -> Option<ir::Value> {
    if snapshot.is_body() {
        let Some(payload) = stage.payload else {
            let zero = stage.constant(0);
            let miss = stage.eq_imm(zero, 1_u64);
            let _ = stage.guard(miss, entry_miss);
            return None;
        };
        let vm_off = offset_of!(crate::compiled::JsStepDispatch, head.vm) as i32;
        return Some(stage.load_u64(Region::Dispatch.readonly(), payload, vm_off));
    }
    let vm_off = offset_of!(CallContext, head.vm) as i32;
    Some(stage.load_u64(Region::Dispatch.readonly(), context, vm_off))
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
    let Some(vm) = load_realm_vm(stage, snapshot, context, entry_miss) else {
        return;
    };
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
    mode: &EntryMode,
    entry_miss: ir::Block,
) -> Vec<Variable> {
    let mut vars = Vec::with_capacity(usize::from(snapshot.register_count));
    for idx in 0..snapshot.register_count {
        let reg = Register::from_raw(idx);
        let rep = plan.rep(reg);
        let var = stage.builder.declare_var(rep.clif_type());
        let (word, already_unboxed) = match mode {
            EntryMode::Registers(registers) if snapshot.is_live_at(snapshot.header, idx) => {
                let offset = i32::from(idx) * (VALUE_WORD_BYTES as i32);
                (Some(stage.load_u64(Region::Frame.mutable(), *registers, offset)), false)
            }
            EntryMode::FastParams { args, .. } => (
                snapshot
                    .param_regs
                    .iter()
                    .position(|&r| r == idx)
                    .map(|pos| args[pos]),
                true,
            ),
            _ => (None, false),
        };
        if let Some(val) = word {
            if already_unboxed {
                stage.builder.def_var(var, val);
            } else if let Some(unboxed) = unbox_entry_value(stage, val, rep, entry_miss) {
                stage.builder.def_var(var, unboxed);
            }
        } else if matches!(mode, EntryMode::FastParams { .. }) && snapshot.is_live_at(snapshot.header, idx)
            || plan.modified_regs.contains(usize::from(idx))
        {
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
