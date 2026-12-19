//! Codegen for direct/self-recursive `fast_entry` calls, cold unwinds, and `BodyEntry` wrapper.

use std::mem::offset_of;

use quench_emit::Builder;
use quench_emit::call_signature::word_signature;
use quench_emit::codegen::RelocTarget;
use quench_emit::codegen::binemit::Reloc;
use quench_emit::codegen::ir::{self, types};
use quench_emit::codegen::isa::TargetIsa;
use quench_emit::jit_backend::{builder as jit_builder, compile_function};
use quench_runtime::Value;
use quench_runtime::bytecode::{Atom, FieldBase, FieldLookup, Register};
use quench_runtime::staged::frame::VALUE_WORD_BYTES;
use quench_runtime::staged::helpers::call_outcome::LANE_BODY_RETURNED;
use quench_runtime::staged::machine::{Lane, Relation};
use quench_runtime::staged::region::Region;
use quench_runtime::staged::{
    Operation, Stage, Step, emit_stage_rules, emitted_words, step, wasm_instance_rules,
    wasm_table_rules,
};
use quench_runtime::vm::engine_types::{CallContext, EntryCell};

use super::super::emit_loop::EntryState;
use super::super::exit::{box_register, spill_root_to_slot};
use super::super::frame::{PlanOverride, UjitFrame};
use super::{DirectCallGuard, DirectCallReceiver, DirectCallSite, DirectCallTarget};
use crate::compiled::NativeCompileRejection;
use crate::compiled::object_slots::Emit;
use crate::compiled::slow_paths::{EngineEntry, EngineSlowPath};
use crate::compiled::u_jit::deopt::UJIT_UNWIND_DEOPT;
use crate::compiled::u_jit::input::LoopSnapshot;

const FAST_FIXED_PARAMS: usize = 3;
const RETURN_PAIR: usize = 2;
const SELF_EXTERNAL_NAME: u32 = 0;

/// Recorded direct call relocation to patch once `wrapper` and `fast_entry` are concatenated.
pub struct DirectReloc {
    pub offset: usize,
    pub kind: Reloc,
    pub addend: i64,
}

/// Builds the colocated `UserExternalName` used for `wrapper -> fast_entry` and self-recursion.
pub fn self_user_name() -> ir::UserExternalName {
    ir::UserExternalName::new(0, SELF_EXTERNAL_NAME)
}

/// Signature of a `fast_entry` function taking typed guest arguments and returning `(status, ret)`.
pub fn fast_signature(
    isa: &dyn TargetIsa,
    param_reps: &[super::super::plan::RegRep],
    return_rep: super::super::plan::RegRep,
) -> ir::Signature {
    let mut sig = ir::Signature::new(isa.default_call_conv());
    for _ in 0..FAST_FIXED_PARAMS {
        sig.params.push(ir::AbiParam::new(types::I64));
    }
    for &rep in param_reps {
        sig.params.push(ir::AbiParam::new(rep.clif_type()));
    }
    sig.returns.push(ir::AbiParam::new(types::I64));
    sig.returns.push(ir::AbiParam::new(return_rep.clif_type()));
    sig
}

/// Compiles a `BodyEntry` wrapper calling `fast_entry` at `UserExternalName(0, 0)`.
pub fn compile_wrapper(
    isa: &dyn TargetIsa,
    snapshot: &LoopSnapshot,
    plan: &super::super::plan::LoopPlan,
) -> Result<(Vec<u8>, Vec<DirectReloc>), NativeCompileRejection> {
    let wrapper_sig = word_signature(isa.default_call_conv(), 4, RETURN_PAIR, types::I64);
    let mut func = ir::Function::with_name_signature(ir::UserFuncName::default(), wrapper_sig);
    let fast_sig_data = fast_signature(isa, &plan.param_reps, plan.return_rep);
    jit_builder::build(&mut func, isa, |builder, params| {
        build_wrapper_body(builder, snapshot, plan, fast_sig_data, params);
    });
    compile_with_relocs(func, isa, snapshot.max_code_bytes)
}

fn build_wrapper_body(
    builder: &mut Builder<'_>,
    snapshot: &LoopSnapshot,
    plan: &super::super::plan::LoopPlan,
    fast_sig_data: ir::Signature,
    params: &[ir::Value],
) {
    use super::super::frame::convert_for_write;
    use super::super::plan::RegRep;
    let (context, this_val, captures, registers) = (params[0], params[1], params[2], params[3]);
    let miss_blk = builder.create_block();
    let mut args = Vec::with_capacity(FAST_FIXED_PARAMS + snapshot.param_regs.len());
    args.extend_from_slice(&[context, this_val, captures]);
    {
        let mut stage = Emit {
            builder,
            property_values: None,
            gate: None,
            payload: None,
            counts_clear_proven: false,
        };
        for (i, &reg) in snapshot.param_regs.iter().enumerate() {
            let off = (i32::from(reg)) * (VALUE_WORD_BYTES as i32);
            let flags = stage.builder.region_flags(Region::Frame.readonly(), off);
            let tagged = emit_stage_rules::load(stage.builder, Lane::I64, flags, registers, off);
            let target = plan.param_reps.get(i).copied().unwrap_or(RegRep::Tagged);
            let unboxed = convert_for_write(&mut stage, tagged, RegRep::Tagged, target, miss_blk)
                .unwrap_or(tagged);
            args.push(unboxed);
        }
    }
    let fast_sig = builder.import_signature(fast_sig_data);
    let fast_ref = builder.import_user_function(self_user_name(), fast_sig);
    let results = wasm_instance_rules::call_function(builder, fast_ref, &args);
    let (status, raw_ret) = (results[0], results[1]);
    let ok_blk = builder.create_block();
    let unwind_blk = builder.create_block();
    let is_unwind = emit_stage_rules::compare_imm(
        builder,
        Relation::Equal,
        status,
        i64::from(UJIT_UNWIND_DEOPT),
    );
    emitted_words::branch_if(builder, is_unwind, (unwind_blk, &[]), (ok_blk, &[]));
    builder.switch_to_block(ok_blk);
    let boxed_ret = if plan.return_rep == RegRep::Tagged {
        raw_ret
    } else {
        let mut stage = Emit {
            builder,
            property_values: None,
            gate: None,
            payload: None,
            counts_clear_proven: false,
        };
        box_register(&mut stage, plan.return_rep, raw_ret)
    };
    emit_stage_rules::leave(builder, &[status, boxed_ret]);
    builder.set_cold_block(unwind_blk);
    builder.switch_to_block(unwind_blk);
    emit_wrapper_unwind(builder, registers, snapshot.caller_register_count());
    builder.set_cold_block(miss_blk);
    builder.switch_to_block(miss_blk);
    let miss_status = emit_stage_rules::constant(
        builder,
        Lane::I64,
        i64::from(quench_runtime::staged::helpers::call_outcome::NATIVE_JS_STOPPED),
    );
    let miss_word = {
        use crate::compiled::exit_protocol::LaneExitOps2;
        emit_stage_rules::constant(
            builder,
            Lane::I64,
            crate::compiled::LaneExit::Entry.word() as i64,
        )
    };
    emit_stage_rules::leave(builder, &[miss_status, miss_word]);
}

fn emit_wrapper_unwind(builder: &mut Builder<'_>, registers: ir::Value, caller_regs: u16) {
    let count = emit_stage_rules::constant(builder, Lane::I64, i64::from(caller_regs));
    let exit_word = emitted_words::call_leaf(
        builder,
        EngineSlowPath::UjitFinishRootUnwind,
        &[registers, count],
    );
    let stopped = emit_stage_rules::constant(
        builder,
        Lane::I64,
        i64::from(quench_runtime::staged::helpers::call_outcome::NATIVE_JS_STOPPED),
    );
    emit_stage_rules::leave(builder, &[stopped, exit_word]);
}

/// Compiles `func` and extracts all user-function direct call relocations.
pub fn compile_with_relocs(
    func: ir::Function,
    isa: &dyn TargetIsa,
    max_code_bytes: usize,
) -> Result<(Vec<u8>, Vec<DirectReloc>), NativeCompileRejection> {
    compile_function(func, isa, Some(max_code_bytes), |compiled, _| {
        let mut relocs = Vec::new();
        for reloc in compiled.buffer.relocs() {
            if matches!(reloc.target, RelocTarget::ExternalName(ir::ExternalName::User(_))) {
                if !matches!(reloc.kind, Reloc::X86CallPCRel4 | Reloc::Arm64Call) {
                    return Err(NativeCompileRejection::Cranelift);
                }
                relocs.push(DirectReloc {
                    offset: reloc.offset as usize,
                    kind: reloc.kind,
                    addend: reloc.addend,
                });
            }
        }
        Ok((compiled.code_buffer().to_vec(), relocs))
    })
}

/// Concatenates `wrapper` (at 0) and `fast` (16-byte aligned at `fast_offset`) and patches calls.
pub fn link_dual_entry(
    wrapper: (Vec<u8>, Vec<DirectReloc>),
    fast: (Vec<u8>, Vec<DirectReloc>),
    max_code_bytes: usize,
) -> Result<(Vec<u8>, usize), NativeCompileRejection> {
    let (wrapper_bytes, wrapper_relocs) = wrapper;
    let (fast_bytes, fast_relocs) = fast;
    let fast_offset = (wrapper_bytes.len() + 15) & !15;
    let total = fast_offset + fast_bytes.len();
    if total > max_code_bytes {
        return Err(NativeCompileRejection::CodeSizeBudget);
    }
    let mut combined = Vec::with_capacity(total);
    combined.extend_from_slice(&wrapper_bytes);
    combined.resize(fast_offset, 0);
    combined.extend_from_slice(&fast_bytes);
    for reloc in &wrapper_relocs {
        patch_call_reloc(&mut combined, 0, reloc, fast_offset)?;
    }
    for reloc in &fast_relocs {
        patch_call_reloc(&mut combined, fast_offset, reloc, fast_offset)?;
    }
    Ok((combined, fast_offset))
}

fn patch_call_reloc(
    bytes: &mut [u8],
    body: usize,
    reloc: &DirectReloc,
    callee: usize,
) -> Result<(), NativeCompileRejection> {
    let site = body + reloc.offset;
    let displacement = callee as i64 - site as i64 + reloc.addend;
    match reloc.kind {
        Reloc::X86CallPCRel4 => {
            let field = i32::try_from(displacement).map_err(|_| NativeCompileRejection::Cranelift)?;
            bytes
                .get_mut(site..site + size_of::<i32>())
                .ok_or(NativeCompileRejection::Cranelift)?
                .copy_from_slice(&field.to_le_bytes());
        }
        Reloc::Arm64Call => {
            const IMMEDIATE_BITS: u32 = 26;
            const WORD_SHIFT: u32 = 2;
            let words = displacement >> WORD_SHIFT;
            let range = 1i64 << (IMMEDIATE_BITS - 1);
            if displacement & ((1 << WORD_SHIFT) - 1) != 0 || !(-range..range).contains(&words) {
                return Err(NativeCompileRejection::Cranelift);
            }
            let field = bytes
                .get_mut(site..site + size_of::<u32>())
                .ok_or(NativeCompileRejection::Cranelift)?;
            let mask = (1u32 << IMMEDIATE_BITS) - 1;
            let inst = u32::from_le_bytes(field.as_ref().try_into().map_err(|_| NativeCompileRejection::Cranelift)?);
            field.copy_from_slice(&((inst & !mask) | (words as u32 & mask)).to_le_bytes());
        }
        _ => return Err(NativeCompileRejection::Cranelift),
    }
    Ok(())
}

/// Emits the entry stack-limit check for `fast_entry` before any work or recursion.
pub fn emit_stack_limit_guard(
    stage: &mut Emit<'_, '_>,
    context: ir::Value,
    spill_slot: ir::StackSlot,
    entry_miss: ir::Block,
) {
    let limit_off = offset_of!(CallContext, head.stack_limit) as i32;
    let limit = stage.load_u64(Region::Dispatch.readonly(), context, limit_off);
    let sp = emitted_words::slot_address(stage.builder, spill_slot, 0);
    let ok = emit_stage_rules::compare(stage.builder, Relation::UnsignedGreater, sp, limit);
    let _ = stage.guard(ok, entry_miss);
}

/// Emits an admitted direct or self-recursive `fast_entry` call at `site`.
pub fn emit_direct_call(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    entry: &EntryState,
    site: &DirectCallSite,
    miss: ir::Block,
) -> bool {
    if !emit_callee_guard(stage, frame, site, miss) {
        return true;
    }
    let call_args = build_call_args(stage, frame, entry, site);
    let Some((status, ret_word)) = emit_call_inst(stage, entry, site, &call_args, miss) else {
        return true;
    };
    let ok_blk = stage.builder.create_block();
    let not_ok = stage.builder.create_block();
    let is_ret = stage.eq_imm(status, u64::from(LANE_BODY_RETURNED));
    emitted_words::branch_if(stage.builder, is_ret, (ok_blk, &[]), (not_ok, &[]));
    emit_call_cold_exit(stage, frame, entry, site, (status, not_ok, miss));
    stage.builder.switch_to_block(ok_blk);
    frame.reset_block_caches(frame.current_pc);
    if site.returns {
        let Some(payload) = entry.payload else {
            emit_stage_rules::goto(stage.builder, miss, &[]);
            return true;
        };
        let out_word = if frame.exits.spill_slot.is_some()
            && !matches!(site.target, DirectCallTarget::SelfRecursive { .. })
        {
            super::super::frame::convert_for_write(
                stage,
                ret_word,
                super::super::plan::RegRep::Tagged,
                frame.plan.return_rep,
                miss,
            )
            .unwrap_or(ret_word)
        } else {
            ret_word
        };
        frame.exits.emit_return(stage, payload, site.caller_pc, out_word);
        return true;
    }
    let res_rep = match site.target {
        DirectCallTarget::SelfRecursive { .. } => frame.plan.return_rep,
        DirectCallTarget::CrossFunction { .. } => super::super::plan::RegRep::Tagged,
    };
    frame.write_var(stage, site.result, ret_word, res_rep);
    false
}

fn emit_callee_guard(
    stage: &mut Emit<'_, '_>,
    frame: &mut UjitFrame<'_, '_>,
    site: &DirectCallSite,
    miss: ir::Block,
) -> bool {
    match &site.guard {
        DirectCallGuard::Known => {}
        DirectCallGuard::Identity { reg, expected_callee } => {
            let val = stage.builder.use_var(frame.vars[reg.index()]);
            let boxed = box_register(stage, frame.plan.rep(*reg), val);
            let same = stage.eq_imm(boxed, *expected_callee);
            if stage.guard(same, miss).is_none() {
                return false;
            }
        }
        DirectCallGuard::MethodInherited { receiver, expected_callee, .. }
        | DirectCallGuard::MethodOwn { receiver, expected_callee, .. } => {
            let base = receiver.map_or(FieldBase::THIS, FieldBase::register);
            let op = Operation::GetField {
                destination: Register::from_raw(0),
                base,
                lookup: FieldLookup::Atom { atom: Atom::from_raw(0), base, cache_site: 0 },
            };
            frame.override_plan = Some(PlanOverride::DirectCall(site.unit_off));
            let outcome = step(stage, frame, op);
            frame.override_plan = None;
            let Step::Value(loaded) = outcome else {
                return false;
            };
            let same = stage.eq_imm(loaded, *expected_callee);
            if stage.guard(same, miss).is_none() {
                return false;
            }
        }
    }
    true
}

fn build_call_args(
    stage: &mut Emit<'_, '_>,
    frame: &UjitFrame<'_, '_>,
    entry: &EntryState,
    site: &DirectCallSite,
) -> Vec<ir::Value> {
    let is_self = matches!(site.target, DirectCallTarget::SelfRecursive { .. });
    let mut args = Vec::with_capacity(FAST_FIXED_PARAMS + site.args.len());
    args.push(entry.context);
    let this_arg = match site.receiver {
        DirectCallReceiver::Undefined => stage.constant(Value::UNDEFINED.to_bits()),
        DirectCallReceiver::Global(bits) => stage.constant(bits),
        DirectCallReceiver::This => frame.this_word,
        DirectCallReceiver::Register(reg) => {
            let val = stage.builder.use_var(frame.vars[reg.index()]);
            box_register(stage, frame.plan.rep(reg), val)
        }
    };
    args.push(this_arg);
    let cap_arg = match site.target {
        DirectCallTarget::SelfRecursive { capture_word, .. }
        | DirectCallTarget::CrossFunction { capture_word, .. } => stage.constant(capture_word),
    };
    args.push(cap_arg);
    for (i, &arg_reg) in site.args.iter().enumerate() {
        let val = stage.builder.use_var(frame.vars[arg_reg.index()]);
        if is_self {
            let target_rep = frame
                .plan
                .param_reps
                .get(i)
                .copied()
                .unwrap_or(super::super::plan::RegRep::Tagged);
            let dummy_miss = frame.current_miss;
            let conv = super::super::frame::convert_for_write(
                stage,
                val,
                frame.plan.rep(arg_reg),
                target_rep,
                dummy_miss,
            )
            .unwrap_or(val);
            args.push(conv);
        } else {
            args.push(box_register(stage, frame.plan.rep(arg_reg), val));
        }
    }
    args
}

fn emit_call_inst(
    stage: &mut Emit<'_, '_>,
    entry: &EntryState,
    site: &DirectCallSite,
    call_args: &[ir::Value],
    miss: ir::Block,
) -> Option<(ir::Value, ir::Value)> {
    match site.target {
        DirectCallTarget::SelfRecursive { .. } => {
            let self_ref = entry.self_func.expect("self-recursive body compiles with self_func");
            let results = wasm_instance_rules::call_function(stage.builder, self_ref, call_args);
            Some((results[0], results[1]))
        }
        DirectCallTarget::CrossFunction { params, entry_cell, .. } => {
            let cc = stage.builder.func().signature.call_conv;
            let sig = word_signature(cc, FAST_FIXED_PARAMS + usize::from(params), RETURN_PAIR, types::I64);
            let sig_ref = stage.builder.import_signature(sig);
            let cell_ptr = stage.constant(entry_cell as u64);
            let entry_off = offset_of!(EntryCell, proven_entry) as i32;
            let raw_target = stage.load_u64(Region::Dispatch.mutable(), cell_ptr, entry_off);
            let non_zero = stage.ne_imm(raw_target, 0u64);
            stage.guard(non_zero, miss)?;
            let flags = stage.builder.region_flags(Region::Dispatch.mutable(), entry_off);
            let target = emitted_words::entry_target(
                stage.builder,
                EngineEntry::CompiledEntry,
                flags,
                cell_ptr,
                entry_off,
            );
            let results = wasm_table_rules::call_signature(stage.builder, sig_ref, target, call_args);
            Some((results[0], results[1]))
        }
    }
}

fn emit_call_cold_exit(
    stage: &mut Emit<'_, '_>,
    frame: &UjitFrame<'_, '_>,
    entry: &EntryState,
    site: &DirectCallSite,
    (status, not_ok, miss): (ir::Value, ir::Block, ir::Block),
) {
    let unwind_blk = stage.builder.create_block();
    stage.builder.set_cold_block(not_ok);
    stage.builder.switch_to_block(not_ok);
    let is_unwind = stage.eq_imm(status, u64::from(UJIT_UNWIND_DEOPT));
    emitted_words::branch_if(stage.builder, is_unwind, (unwind_blk, &[]), (miss, &[]));
    stage.builder.set_cold_block(unwind_blk);
    stage.builder.switch_to_block(unwind_blk);
    let slot = frame.exits.spill_slot.expect("direct calls only run in fast_entry");
    let caller_regs = frame.snapshot.caller_register_count();
    let slot_addr =
        spill_root_to_slot(stage, frame.snapshot, frame.plan, frame.vars, slot, caller_regs);
    let fn_id = match frame.snapshot.unit_kind {
        super::super::input::UnitKind::Body { function_id, .. } => function_id,
        super::super::input::UnitKind::Loop => 0,
    };
    let fn_and_pc = stage.constant((u64::from(fn_id) << 32) | u64::from(site.caller_pc));
    let cap_word = entry.capture_word.unwrap_or_else(|| stage.constant(0));
    let child_bits = stage.constant(site.callee_bits);
    let reg_count = stage.constant(u64::from(caller_regs));
    let _ = emitted_words::call_leaf(
        stage.builder,
        EngineSlowPath::UjitAttachCaller,
        &[fn_and_pc, entry.this_word, cap_word, child_bits, slot_addr, reg_count],
    );
    super::super::exit::leave_unwind(stage, frame.plan.return_rep);
}
