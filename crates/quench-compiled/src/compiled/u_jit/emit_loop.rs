//! Staged `Emit` lowering for `Depth::Full` `u-jit` loop regions.

mod edges;
mod entry;

use std::sync::Arc;

use quench_emit::Builder;
use quench_emit::call_signature::word_signature;
use quench_emit::codegen::ir;
use quench_emit::codegen::ir::types;
use quench_emit::codegen::isa::TargetIsa;
use quench_emit::jit_backend::{builder as jit_builder, compile_function, target_isa};
use quench_runtime::bytecode::Register;
use quench_runtime::staged::{DecodeContext, Operation, Step, emit_stage_rules, step};

use crate::compiled::object_slots::Emit;
use crate::compiled::{EmitProof, NativeCompileRejection};

use self::edges::{emit_math_site, resolve_branch, resolve_edge};
pub(super) use self::entry::EntryState;
use self::entry::load_entry_state;
use super::UjitLowered;
use super::exit::ExitEmitter;
use super::frame::{LoopControl, UjitFrame};
use super::input::{LoopSnapshot, lookup_sorted};
use super::plan::{LoopPlan, RegRep};

const REGION_PARAMS: usize = 4;
const REGION_RETURNS: usize = 2;
const ENTRY_PARAM_CONTEXT: usize = 0;
const ENTRY_PARAM_THIS: usize = 1;
const ENTRY_PARAM_CAPTURES: usize = 2;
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
        fast_offset: None,
    }
}

fn lower_with_isa(
    snapshot: LoopSnapshot,
    plan: &LoopPlan,
    isa: Arc<dyn TargetIsa>,
) -> UjitLowered {
    if snapshot.can_fast_entry() {
        return lower_dual_entry(snapshot, plan, isa);
    }
    let sig = word_signature(isa.default_call_conv(), REGION_PARAMS, REGION_RETURNS, types::I64);
    let mut func = ir::Function::with_name_signature(ir::UserFuncName::default(), sig);
    let exits = build_function(&mut func, &*isa, &snapshot, plan, false);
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
        fast_offset: None,
    }
}

fn lower_dual_entry(
    snapshot: LoopSnapshot,
    plan: &LoopPlan,
    isa: Arc<dyn TargetIsa>,
) -> UjitLowered {
    let all_tagged = plan.param_reps.iter().all(|&r| r == RegRep::Tagged)
        && plan.return_rep == RegRep::Tagged;
    let sig = super::calls::emit::fast_signature(&*isa, &plan.param_reps, plan.return_rep);
    let mut fast_func = ir::Function::with_name_signature(ir::UserFuncName::default(), sig);
    let exits = build_function(&mut fast_func, &*isa, &snapshot, plan, true);
    let clif = snapshot.dump_clif.then(|| fast_func.display().to_string());
    let linked = super::calls::emit::compile_wrapper(&*isa, &snapshot, plan).and_then(|wrapper| {
        let fast = super::calls::emit::compile_with_relocs(fast_func, &*isa, snapshot.max_code_bytes)?;
        super::calls::emit::link_dual_entry(wrapper, fast, snapshot.max_code_bytes)
    });
    let (code, fast_offset) = match linked {
        Ok((bytes, offset)) => (Ok(bytes), all_tagged.then_some(offset)),
        Err(err) => (Err(err), None),
    };
    UjitLowered {
        stable: snapshot.stable,
        roots: snapshot.roots,
        clif,
        exits,
        code,
        fast_offset,
    }
}

fn build_function(
    func: &mut ir::Function,
    isa: &dyn TargetIsa,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    is_fast: bool,
) -> usize {
    jit_builder::build(func, isa, |builder, params| {
        let entry_miss = builder.create_block();
        let entry_head = (
            params[ENTRY_PARAM_CONTEXT],
            params[ENTRY_PARAM_THIS],
            params[ENTRY_PARAM_CAPTURES],
        );
        let mode = if is_fast {
            let size = u32::from(snapshot.register_count).max(1) * 8;
            let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                size,
                3,
            ));
            let has_self = snapshot.direct_calls.iter().any(|(_, c)| {
                matches!(c.target, super::calls::DirectCallTarget::SelfRecursive { .. })
            });
            let self_func = has_self.then(|| {
                let sig =
                    super::calls::emit::fast_signature(isa, &plan.param_reps, plan.return_rep);
                let sig_ref = builder.import_signature(sig);
                builder.import_user_function(super::calls::emit::self_user_name(), sig_ref)
            });
            entry::EntryMode::FastParams {
                args: params[ENTRY_PARAM_REGISTERS..].to_vec(),
                spill_slot: slot,
                self_func,
            }
        } else {
            entry::EntryMode::Registers(params[ENTRY_PARAM_REGISTERS])
        };
        let entry = load_entry_state(builder, snapshot, plan, entry_head, mode, entry_miss);
        let loop_blocks = create_loop_blocks(builder, plan, snapshot.instructions.len());
        if let Some(header_block) = loop_blocks[0] {
            emit_stage_rules::goto(builder, header_block, &[]);
        }
        let mut exits = ExitEmitter {
            snapshot,
            plan,
            context: entry.context,
            this_word: entry.this_word,
            capture_word: entry.capture_word,
            registers: entry.registers,
            spill_slot: entry.spill_slot,
            payload: entry.payload,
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
        root_this_word: entry.this_word,
        capture_word: entry.capture_word,
        current_pc: snapshot.header,
        current_off: 0,
        current_miss: entry_miss,
        current_element_base: None,
        current_tagged_exact: false,
        override_plan: None,
        block_views: Vec::new(),
        block_typed_views: Vec::new(),
        block_shapes: Vec::new(),
        block_layouts: Vec::new(),
    }
}

fn sync_frame_this(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    off: usize,
) {
    let Some(inline) = &frame.snapshot.inline else {
        return;
    };
    use crate::compiled::lane_unit::Origin;
    frame.this_word = match inline.origin(off) {
        Origin::Caller(_) => entry.this_word,
        Origin::Inlined { frame: f, .. } => stage.builder.use_var(entry.inlined_this[f]),
    };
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
    sync_frame_this(stage, frame, entry, off);
    if !snapshot.admitted.contains(off) {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    }
    if let Some(guard) = snapshot.inline.as_ref().and_then(|m| m.marker(off)) {
        return super::inline::emit_marker_guard(stage, frame, entry, guard, miss);
    }
    if let Some(&math_site) = lookup_sorted(&snapshot.math_calls, pc) {
        return emit_math_site(stage, frame, math_site, miss);
    }
    if let Some(call_site) = lookup_sorted(&snapshot.direct_calls, off) {
        return super::calls::emit::emit_direct_call(stage, frame, entry, call_site, miss);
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
    let Some((op, returns_result)) = super::input::decode_ujit_op(
        insn,
        ctx,
        (|| EmitProof::Allocation, EmitProof::GlobalRead),
    ) else {
        emit_stage_rules::goto(stage.builder, miss, &[]);
        return true;
    };
    if let Some(ret) = snapshot.inline.as_ref().and_then(|m| m.inlined_return(off))
        && let Operation::Return { source } = op
    {
        super::inline::emit_inlined_return(stage, frame, entry, loop_blocks, ret, source);
        return true;
    }
    if let Operation::Return { source } = op
        && frame.exits.spill_slot.is_some()
    {
        return finish_returning_value(stage, frame, entry, loop_blocks, (off, pc, source));
    }
    if let Operation::GetField { destination, .. } = op
        && let Some(&super::input::GlobalSnap::Constant(val)) = lookup_sorted(&snapshot.globals, pc)
    {
        let (word, rep) = quench_runtime::staged::Frame::constant(
            frame,
            stage,
            quench_runtime::staged::Constant::untyped(val),
        );
        frame.write_var(stage, destination, word, rep);
        return false;
    }
    let post_write = post_write_dest(&op);
    frame.current_element_base = element_base_of(&op);
    frame.current_tagged_exact = frame.plan.exact_mode
        && matches!(
            op,
            Operation::Number(quench_runtime::staged::NumberOperation::Arithmetic(a))
                if frame.plan.rep(a.destination) == RegRep::Tagged
        );
    if let Some(terminated) = super::fast_ops::try_emit_fast_op(stage, frame, &op, miss) {
        frame.current_tagged_exact = false;
        frame.current_element_base = None;
        if terminated {
            return true;
        }
        if returns_result {
            return finish_returning_value(
                stage,
                frame,
                entry,
                loop_blocks,
                (off, pc, insn.result_register()),
            );
        }
        return false;
    }
    let outcome = step(stage, frame, op);
    frame.current_tagged_exact = false;
    frame.current_element_base = None;
    let returning = returns_result.then(|| (off, insn.result_register()));
    handle_step_outcome(
        stage,
        frame,
        entry,
        loop_blocks,
        (pc, insn.jump_target(), post_write, returning),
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
    (pc, taken_pc, post_write, returning): (u32, u32, Option<Register>, Option<(usize, Register)>),
    outcome: Step<ir::Value, LoopControl>,
) -> bool {
    match outcome {
        Step::Value(word) => {
            if let Some(dest) = post_write {
                frame.write_var(stage, dest, word, RegRep::Tagged);
            }
            if let Some((off, reg)) = returning {
                return finish_returning_value(stage, frame, entry, loop_blocks, (off, pc, reg));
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

fn finish_returning_value(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    loop_blocks: &[Option<ir::Block>],
    (off, pc, reg): (usize, u32, Register),
) -> bool {
    if let Some(ret) = frame.snapshot.inline.as_ref().and_then(|m| m.inlined_return(off)) {
        super::inline::emit_inlined_return(stage, frame, entry, loop_blocks, ret, reg);
        return true;
    }
    let Some(payload) = entry.payload else {
        emit_stage_rules::goto(stage.builder, frame.current_miss, &[]);
        return true;
    };
    let raw = frame.read_var(stage, reg);
    let ret_val = if frame.exits.spill_slot.is_some() {
        super::frame::convert_for_write(
            stage,
            raw,
            frame.plan.rep(reg),
            frame.plan.return_rep,
            frame.current_miss,
        )
        .unwrap_or_else(|| super::exit::default_dummy_for_rep(stage.builder, frame.plan.return_rep))
    } else {
        super::exit::box_register(stage, frame.plan.rep(reg), raw)
    };
    frame.exits.emit_return(stage, payload, pc, ret_val);
    true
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
