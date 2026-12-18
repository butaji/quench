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
    pub registers: ir::Value,
    pub chunk_var: Variable,
    pub remaining_var: Variable,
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
            emit_entry_miss_body(builder, self.entry_miss);
            count += 1;
        }
        for (pc, blk) in reached {
            builder.set_cold_block(blk);
            builder.switch_to_block(blk);
            self.emit_exit_body(builder, pc);
            count += 1;
        }
        count
    }

    fn store_backedges(&self, builder: &mut Builder<'_>) {
        let remaining = builder.use_var(self.remaining_var);
        let chunk = builder.use_var(self.chunk_var);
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
        for reg in 0..usize::from(self.snapshot.register_count) {
            if !self.plan.modified_regs.contains(reg) || !self.snapshot.is_live_at(pc, reg as u16) {
                continue;
            }
            let val = stage.builder.use_var(self.vars[reg]);
            let boxed = box_register(&mut stage, self.plan.reps[reg], val);
            let offset = (reg as i32) * VALUE_WORD_BYTES as i32;
            stage.store_u64(Region::Frame.mutable(), self.registers, offset, boxed);
        }
        let status =
            emit_stage_rules::constant(stage.machine(), Lane::I64, i64::from(NATIVE_JS_STOPPED));
        let word = emit_stage_rules::constant(
            stage.machine(),
            Lane::I64,
            LaneExit::At(pc as usize).word() as i64,
        );
        emit_stage_rules::leave(stage.machine(), &[status, word]);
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

fn emit_entry_miss_body(builder: &mut Builder<'_>, entry_miss: ir::Block) {
    builder.set_cold_block(entry_miss);
    builder.switch_to_block(entry_miss);
    let status = emit_stage_rules::constant(builder, Lane::I64, i64::from(NATIVE_JS_STOPPED));
    let word = emit_stage_rules::constant(builder, Lane::I64, LaneExit::Entry.word() as i64);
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
