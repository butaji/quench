//! Cold entry-miss and lazy per-PC side-exit stubs for `u-jit` loop regions.

use super::input::LoopSnapshot;
use super::plan::{LoopPlan, RegRep};
use super::Emit;
use crate::compiled::LaneExit;
use crate::compiled::exit_protocol::LaneExitOps2;
use quench_edge::{Held, Pinned};
use quench_emit::codegen::flowgraph::ControlFlowGraph;
use quench_emit::{Builder, Variable, codegen::ir};
use quench_runtime::Value;
use quench_runtime::staged::frame::VALUE_WORD_BYTES;
use quench_runtime::staged::helpers::call_outcome::NATIVE_JS_STOPPED;
use quench_runtime::staged::machine::{Binary, Lane};
use quench_runtime::staged::region::Region;
use quench_runtime::staged::{Float64, Stage, emit_stage_rules, value};
use quench_runtime::vm::engine_types::CallContext;
use std::mem::offset_of;

pub struct ExitEmitter<'a> {
    pub snapshot: &'a LoopSnapshot,
    pub plan: &'a LoopPlan,
    pub context: ir::Value,
    pub this_word: ir::Value,
    pub capture_word: Option<ir::Value>,
    pub registers: Option<ir::Value>,
    pub spill_slot: Option<ir::StackSlot>,
    pub payload: Option<ir::Value>,
    pub chunk_var: Option<Variable>,
    pub remaining_var: Option<Variable>,
    pub vars: &'a [Variable],
    pub entry_miss: ir::Block,
    pub exits: Vec<(u32, ir::Block)>,
}

impl<'a> ExitEmitter<'a> {
    pub fn block_for(&mut self, builder: &mut Builder<'_>, pc: u32) -> ir::Block {
        match self.exits.binary_search_by_key(&pc, |(p, _)| *p) {
            Ok(idx) => self.exits[idx].1,
            Err(idx) => {
                let blk = builder.create_block();
                self.exits.insert(idx, (pc, blk));
                blk
            }
        }
    }

    pub fn finish_exits(&self, builder: &mut Builder<'_>) -> usize {
        let (has_entry_miss, reached) = {
            let cfg = ControlFlowGraph::with_function(builder.func());
            let entry_used = cfg.pred_iter(self.entry_miss).next().is_some();
            let reached: Vec<(u32, ir::Block)> = self
                .exits
                .iter()
                .copied()
                .filter(|&(_, blk)| cfg.pred_iter(blk).next().is_some())
                .collect();
            (entry_used, reached)
        };
        let mut count = 0;
        if has_entry_miss {
            let ret_rep = self.spill_slot.map_or(RegRep::Tagged, |_| self.plan.return_rep);
            emit_entry_miss_body(builder, self.entry_miss, ret_rep);
            count += 1;
        }
        if let Some(slot) = self.spill_slot {
            self.finish_fast_exits(builder, slot, &reached);
            return count + reached.len();
        }
        for (pc, blk) in reached {
            builder.set_cold_block(blk);
            builder.switch_to_block(blk);
            self.emit_exit_body(builder, pc);
            count += 1;
        }
        count
    }

    fn finish_fast_exits(&self, builder: &mut Builder<'_>, slot: ir::StackSlot, reached: &[(u32, ir::Block)]) {
        use quench_emit::codegen::ir::types;
        let mut root_tramp: Option<ir::Block> = None;
        let mut inl_tramps: Vec<(usize, ir::Block)> = Vec::new();
        for &(unit_pc, blk) in reached {
            let inl = self.snapshot.inline.as_ref().and_then(|inline| {
                match inline.origin(unit_pc as usize) {
                    crate::compiled::lane_unit::Origin::Inlined { frame, pc } => Some((frame, pc)),
                    crate::compiled::lane_unit::Origin::Caller(_) => None,
                }
            });
            let (tramp, arg_pc) = if let Some((frame, inl_pc)) = inl {
                let tramp = match inl_tramps.iter().find(|&&(f, _)| f == frame) {
                    Some(&(_, t)) => t,
                    None => {
                        let t = builder.create_block();
                        builder.append_block_param(t, types::I64);
                        inl_tramps.push((frame, t));
                        t
                    }
                };
                (tramp, inl_pc)
            } else {
                let caller_pc = self.snapshot.inline.as_ref().map_or(unit_pc, |inline| {
                    match inline.origin(unit_pc as usize) {
                        crate::compiled::lane_unit::Origin::Caller(pc) => pc,
                        crate::compiled::lane_unit::Origin::Inlined { .. } => unit_pc,
                    }
                });
                let tramp = *root_tramp.get_or_insert_with(|| {
                    let t = builder.create_block();
                    builder.append_block_param(t, types::I64);
                    t
                });
                (tramp, caller_pc)
            };
            builder.set_cold_block(blk);
            builder.switch_to_block(blk);
            let pc_val = emit_stage_rules::constant(builder, Lane::I64, i64::from(arg_pc));
            emit_stage_rules::goto(builder, tramp, &[pc_val]);
        }
        if let Some(tramp) = root_tramp {
            builder.set_cold_block(tramp);
            builder.switch_to_block(tramp);
            let pc_param = builder.block_params(tramp)[0];
            self.emit_shared_fast_root_deopt(builder, slot, pc_param);
        }
        for (frame, tramp) in inl_tramps {
            builder.set_cold_block(tramp);
            builder.switch_to_block(tramp);
            let pc_param = builder.block_params(tramp)[0];
            self.emit_shared_fast_inlined_deopt(builder, slot, frame, pc_param);
        }
    }

    fn emit_shared_fast_root_deopt(&self, builder: &mut Builder<'_>, slot: ir::StackSlot, pc_param: ir::Value) {
        self.store_backedges(builder);
        let mut stage = Emit { builder, property_values: None, gate: None, payload: None, counts_clear_proven: false };
        let fn_id = match self.snapshot.unit_kind {
            super::input::UnitKind::Body { function_id, .. } => function_id,
            super::input::UnitKind::Loop => 0,
        };
        let caller_regs = self.snapshot.caller_register_count();
        let slot_addr = spill_root_to_slot(&mut stage, self.snapshot, self.plan, self.vars, slot, caller_regs);
        let cap_word = self.capture_word.unwrap_or_else(|| stage.constant(0));
        let fn_hi = stage.constant(u64::from(fn_id) << 32);
        let fn_and_pc = stage.or(fn_hi, pc_param);
        let reg_count = stage.constant(u64::from(caller_regs));
        let _ = quench_runtime::staged::emitted_words::call_leaf(
            stage.builder,
            crate::compiled::slow_paths::EngineSlowPath::UjitPushDeoptFrame,
            &[fn_and_pc, self.this_word, cap_word, slot_addr, reg_count],
        );
        leave_unwind(&mut stage, self.plan.return_rep);
    }

    fn emit_shared_fast_inlined_deopt(
        &self,
        builder: &mut Builder<'_>,
        slot: ir::StackSlot,
        frame: usize,
        inl_pc_param: ir::Value,
    ) {
        self.store_backedges(builder);
        let mut stage = Emit { builder, property_values: None, gate: None, payload: None, counts_clear_proven: false };
        let inline = self.snapshot.inline.as_ref().expect("inlined exit has inline meta");
        let fn_id = match self.snapshot.unit_kind {
            super::input::UnitKind::Body { function_id, .. } => function_id,
            super::input::UnitKind::Loop => 0,
        };
        let caller_regs = inline.caller_registers;
        let scratch_len = self.snapshot.register_count.saturating_sub(caller_regs);
        let slot_addr = spill_root_to_slot(&mut stage, self.snapshot, self.plan, self.vars, slot, caller_regs);
        let undef = stage.constant(Value::UNDEFINED.to_bits());
        for s in 0..scratch_len {
            let off = (i32::from(caller_regs) + i32::from(s)) * VALUE_WORD_BYTES as i32;
            stage.store_u64(Region::Frame.mutable(), slot_addr, off, undef);
        }
        let chain = active_frame_chain(&inline.frames, frame);
        for &f_idx in &chain {
            let f = inline.frames[f_idx];
            for r in 0..usize::from(f.registers) {
                let u_reg = f.base.index() + r;
                if self.plan.modified_regs.contains(u_reg) {
                    let val = stage.builder.use_var(self.vars[u_reg]);
                    let boxed = box_register(&mut stage, self.plan.reps[u_reg], val);
                    let off = (u_reg as i32) * VALUE_WORD_BYTES as i32;
                    stage.store_u64(Region::Frame.mutable(), slot_addr, off, boxed);
                }
            }
        }
        let scratch_off = i32::from(caller_regs) * VALUE_WORD_BYTES as i32;
        let scratch_addr = stage.add_imm(slot_addr, scratch_off as u64);
        let cap_word = self.capture_word.unwrap_or_else(|| stage.constant(0));
        let fn_and_frame = stage.constant((u64::from(fn_id) << 32) | frame as u64);
        let shifted_pc = emit_stage_rules::binary_imm(stage.builder, Binary::ShiftLeft, inl_pc_param, 32);
        let low_counts = stage.constant((u64::from(caller_regs) << 16) | u64::from(scratch_len));
        let packed = stage.or(shifted_pc, low_counts);
        let _ = quench_runtime::staged::emitted_words::call_leaf(
            stage.builder,
            crate::compiled::slow_paths::EngineSlowPath::UjitPushInlinedDeoptFrame,
            &[fn_and_frame, packed, self.this_word, cap_word, slot_addr, scratch_addr],
        );
        leave_unwind(&mut stage, self.plan.return_rep);
    }

    fn store_backedges(&self, builder: &mut Builder<'_>) {
        let (Some(chunk_var), Some(remaining_var)) = (self.chunk_var, self.remaining_var) else {
            return;
        };
        let remaining = builder.use_var(remaining_var);
        let chunk = builder.use_var(chunk_var);
        let budget = emit_stage_rules::binary(builder, Binary::Add, remaining, chunk);
        let backedges_offset = offset_of!(CallContext, head.backedges) as i32;
        let flags = builder.region_flags(Region::Dispatch.mutable(), backedges_offset);
        emit_stage_rules::store(
            builder,
            Lane::I32,
            flags,
            (budget, false),
            self.context,
            backedges_offset,
        );
    }

    fn emit_exit_body(&self, builder: &mut Builder<'_>, pc: u32) {
        self.store_backedges(builder);
        let mut stage = Emit {
            builder,
            property_values: None,
            gate: None,
            payload: None,
            counts_clear_proven: false,
        };
        let registers = self.registers.expect("non-fast_entry exit has registers pointer");
        if let Some(inline) = &self.snapshot.inline {
            let word = self.emit_inline_exit(&mut stage, registers, inline, pc);
            leave_stopped(&mut stage, word);
            return;
        }
        for reg in 0..usize::from(self.snapshot.register_count) {
            if !self.plan.modified_regs.contains(reg) || !self.snapshot.is_live_at(pc, reg as u16) {
                continue;
            }
            let val = stage.builder.use_var(self.vars[reg]);
            let boxed = box_register(&mut stage, self.plan.reps[reg], val);
            let offset = (reg as i32) * VALUE_WORD_BYTES as i32;
            stage.store_u64(Region::Frame.mutable(), registers, offset, boxed);
        }
        leave_stopped(&mut stage, LaneExit::At(pc as usize).word());
    }

    fn emit_inline_exit(
        &self,
        stage: &mut Emit<'_, '_>,
        registers: ir::Value,
        inline: &super::inline::InlineMeta,
        unit_pc: u32,
    ) -> u64 {
        use crate::compiled::lane_unit::Origin;
        match inline.origin(unit_pc as usize) {
            Origin::Caller(caller_pc) => {
                self.spill_root_regs(stage, registers, inline, caller_pc);
                LaneExit::At(caller_pc as usize).word()
            }
            Origin::Inlined { frame, pc: inl_pc } => {
                let chain = active_frame_chain(&inline.frames, frame);
                let outermost_call = inline.frames[*chain.last().expect("non-empty chain")].call;
                self.spill_root_regs(stage, registers, inline, outermost_call);
                self.spill_inlined_chain(stage, inline, &chain, inl_pc);
                LaneExit::Inlined { frame, pc: inl_pc }.word()
            }
        }
    }

    fn spill_root_regs(
        &self,
        stage: &mut Emit<'_, '_>,
        registers: ir::Value,
        inline: &super::inline::InlineMeta,
        caller_pc: u32,
    ) {
        let mask = inline.caller_live.get(caller_pc as usize).copied().flatten();
        for reg in 0..usize::from(inline.caller_registers) {
            if !self.plan.modified_regs.contains(reg) || !mask_allows(mask, reg) {
                continue;
            }
            let val = stage.builder.use_var(self.vars[reg]);
            let boxed = box_register(stage, self.plan.reps[reg], val);
            let offset = (reg as i32) * VALUE_WORD_BYTES as i32;
            stage.store_u64(Region::Frame.mutable(), registers, offset, boxed);
        }
    }

    fn spill_inlined_chain(
        &self,
        stage: &mut Emit<'_, '_>,
        inline: &super::inline::InlineMeta,
        chain: &[usize],
        inl_pc: u32,
    ) {
        let Some(payload) = self.payload else {
            return;
        };
        let scratch_off = offset_of!(crate::compiled::JsStepDispatch, inlined) as i32;
        let scratch = stage.load_u64(Region::Dispatch.mutable(), payload, scratch_off);
        let undef = stage.constant(Value::UNDEFINED.to_bits());
        for (depth, &f_idx) in chain.iter().enumerate() {
            let at_f = if depth == 0 { inl_pc } else { inline.frames[chain[depth - 1]].call };
            let f = inline.frames[f_idx];
            let mask = inline
                .frame_live
                .get(f_idx)
                .and_then(|s| s.get(at_f as usize))
                .copied()
                .flatten();
            for r in 0..usize::from(f.registers) {
                if !mask_allows(mask, r) {
                    continue;
                }
                let u_reg = f.base.index() + r;
                let slot = u_reg - usize::from(inline.caller_registers);
                let boxed = if self.plan.modified_regs.contains(u_reg) {
                    let val = stage.builder.use_var(self.vars[u_reg]);
                    box_register(stage, self.plan.reps[u_reg], val)
                } else {
                    undef
                };
                let offset = (slot as i32) * VALUE_WORD_BYTES as i32;
                stage.store_u64(Region::Frame.mutable(), scratch, offset, boxed);
            }
        }
    }

    pub(super) fn emit_return(
        &self,
        stage: &mut Emit<'_, '_>,
        payload: ir::Value,
        pc: u32,
        value: ir::Value,
    ) {
        self.store_backedges(stage.builder);
        let pc_off = offset_of!(crate::compiled::JsStepDispatch, head.returned_pc) as i32;
        let pc_val = stage.constant(u64::from(pc));
        stage.store_u64(Region::Dispatch.mutable(), payload, pc_off, pc_val);
        let status = emit_stage_rules::constant(
            stage.machine(),
            Lane::I64,
            i64::from(crate::compiled::LANE_BODY_RETURNED),
        );
        emit_stage_rules::leave(stage.machine(), &[status, value]);
    }
}

fn leave_stopped(stage: &mut Emit<'_, '_>, exit_word: u64) {
    let status =
        emit_stage_rules::constant(stage.machine(), Lane::I64, i64::from(NATIVE_JS_STOPPED));
    let word = emit_stage_rules::constant(stage.machine(), Lane::I64, exit_word as i64);
    emit_stage_rules::leave(stage.machine(), &[status, word]);
}

pub(super) fn leave_unwind(stage: &mut Emit<'_, '_>, ret_rep: RegRep) {
    let status = emit_stage_rules::constant(
        stage.machine(),
        Lane::I64,
        i64::from(super::deopt::UJIT_UNWIND_DEOPT),
    );
    let dummy = default_dummy_for_rep(stage.builder, ret_rep);
    emit_stage_rules::leave(stage.machine(), &[status, dummy]);
}

pub(super) fn default_dummy_for_rep(builder: &mut Builder<'_>, rep: RegRep) -> ir::Value {
    match rep {
        RegRep::Int32 => emit_stage_rules::constant(builder, Lane::I32, 0),
        RegRep::Bool => emit_stage_rules::constant(builder, Lane::I8, 0),
        RegRep::Float64 { .. } => {
            let zero = emit_stage_rules::constant(builder, Lane::I64, 0);
            emit_stage_rules::f64_from_bits(builder, zero)
        }
        RegRep::Tagged => emit_stage_rules::constant(builder, Lane::I64, 0),
    }
}

pub(super) fn spill_root_to_slot(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    vars: &[Variable],
    slot: ir::StackSlot,
    caller_regs: u16,
) -> ir::Value {
    let slot_addr = quench_runtime::staged::emitted_words::slot_address(stage.builder, slot, 0);
    let undef = stage.constant(Value::UNDEFINED.to_bits());
    for reg in 0..usize::from(caller_regs) {
        let should_spill = plan.modified_regs.contains(reg)
            || snapshot.param_regs.contains(&(reg as u16));
        let boxed = if should_spill {
            let val = stage.builder.use_var(vars[reg]);
            box_register(stage, plan.reps[reg], val)
        } else {
            undef
        };
        let off = (reg as i32) * VALUE_WORD_BYTES as i32;
        stage.store_u64(Region::Frame.mutable(), slot_addr, off, boxed);
    }
    slot_addr
}

fn active_frame_chain(
    frames: &[quench_runtime::vm::engine_types::InlinedCall],
    inner: usize,
) -> Vec<usize> {
    let mut chain = vec![inner];
    while let Some(parent) = frames[*chain.last().expect("chain non-empty")].parent {
        chain.push(parent);
    }
    chain
}

fn mask_allows(mask: Option<quench_runtime::compile::liveness::RegisterSet>, reg: usize) -> bool {
    if reg >= usize::from(quench_runtime::compile::liveness::ROOT_MAP_REGISTERS) {
        return true;
    }
    mask.is_none_or(|set| quench_runtime::compile::liveness::register_in(set, reg))
}

fn emit_entry_miss_body(builder: &mut Builder<'_>, entry_miss: ir::Block, ret_rep: RegRep) {
    builder.set_cold_block(entry_miss);
    builder.switch_to_block(entry_miss);
    let status = emit_stage_rules::constant(builder, Lane::I64, i64::from(NATIVE_JS_STOPPED));
    let word = if ret_rep == RegRep::Tagged {
        emit_stage_rules::constant(builder, Lane::I64, LaneExit::Entry.word() as i64)
    } else {
        default_dummy_for_rep(builder, ret_rep)
    };
    emit_stage_rules::leave(builder, &[status, word]);
}

pub fn box_register(stage: &mut Emit<'_, '_>, rep: RegRep, val: ir::Value) -> ir::Value {
    match rep {
        RegRep::Int32 => {
            let extended = stage.uextend32(val);
            value::int_word(stage, extended)
        }
        RegRep::Bool => {
            let truth = stage.constant(Value::TRUE.to_bits());
            let falsity = stage.constant(Value::FALSE.to_bits());
            stage.select(val, truth, falsity)
        }
        RegRep::Float64 { lua_float: false } => {
            stage.box_number(Float64::by_fact(Held::pinned(val, Pinned::float64())))
        }
        RegRep::Float64 { lua_float: true } => {
            stage.box_float(Float64::by_fact(Held::pinned(val, Pinned::float64())))
        }
        RegRep::Tagged => val,
    }
}
