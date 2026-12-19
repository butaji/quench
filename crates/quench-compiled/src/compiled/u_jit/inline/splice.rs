//! Flattened unit splicing and register/jump rewriting for `u-jit` multi-level inlining.

use std::rc::Rc;

use quench_runtime::bytecode::{Function, Register, ResidualProgram, WideInstruction};
use quench_runtime::compile::liveness::RegisterSet;
use quench_runtime::staged::forms::{Arguments, Callee, Receiver};
use quench_runtime::staged::meaning::return_instruction;
use quench_runtime::value::Value;
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::{CallRecovery, CallTarget, CalleeBinding, InlinedCall};

use crate::compiled::NativeFieldLoad;
use crate::compiled::lane_unit::Origin;
use crate::compiled::region_facts::parameter_register;

use super::plan::{PlanCtx, PlannedCall, ResolvedTarget, non_call_len, rename_preserving_this};
use super::{
    CallSiteGuard, GuardKind, INLINED_RECEIVER_THIS, INLINED_RECEIVER_UNDEFINED, InlineMeta,
    InlinedReceiver, InlinedReturn, InlinedSpan, InlinedUnit,
};

#[derive(Clone, Copy)]
struct FrameContext {
    function_id: u32,
    frame: Option<usize>,
    base: Register,
    result: Option<Register>,
    return_pc: Option<u32>,
    continuation: usize,
}

struct InlineBuilder<'a> {
    plan_ctx: PlanCtx<'a>,
    caller_registers: u16,
    next_reg: u16,
    instructions: Vec<WideInstruction>,
    origins: Vec<Origin>,
    origin_map: Vec<(u32, u32)>,
    frames: Vec<InlinedCall>,
    frame_live: Vec<Box<[Option<RegisterSet>]>>,
    markers: Vec<(usize, CallSiteGuard)>,
    returns: Vec<(usize, InlinedReturn)>,
    spans: Vec<InlinedSpan>,
    deps_loads: Vec<Rc<NativeFieldLoad>>,
    holders: Vec<u32>,
    chains: Vec<quench_runtime::code_dependencies::PrototypeChain>,
    roots: Vec<Value>,
}

pub(super) fn build_unit(
    vm: &Vm,
    program: &ResidualProgram,
    function_id: u32,
    body: &Function,
    constants: &[Value],
) -> InlinedUnit {
    let root_code: Vec<WideInstruction> = body.instructions().collect();
    let plan_ctx = PlanCtx { vm, program, constants };
    let root_plan = plan_ctx.plan_root(function_id, &root_code, body.registers);
    let mut builder = InlineBuilder {
        plan_ctx,
        caller_registers: body.registers,
        next_reg: body.registers,
        instructions: Vec::with_capacity(root_code.len()),
        origins: Vec::with_capacity(root_code.len()),
        origin_map: Vec::with_capacity(root_code.len()),
        frames: Vec::new(),
        frame_live: Vec::new(),
        markers: Vec::new(),
        returns: Vec::new(),
        spans: Vec::new(),
        deps_loads: Vec::new(),
        holders: Vec::new(),
        chains: Vec::new(),
        roots: Vec::new(),
    };
    let root_ctx = FrameContext {
        function_id,
        frame: None,
        base: Register::from_raw(0),
        result: None,
        return_pc: None,
        continuation: 0,
    };
    builder.emit_function(root_ctx, &root_code, root_plan);
    let meta = (!builder.frames.is_empty()).then(|| InlineMeta {
        frames: builder.frames.into_boxed_slice(),
        origins: builder.origins.into_boxed_slice(),
        caller_len: root_code.len() as u32,
        caller_registers: builder.caller_registers,
        caller_live: snapshot_masks(program, function_id, root_code.len()),
        frame_live: builder.frame_live.into_boxed_slice(),
        markers: builder.markers.into_boxed_slice(),
        returns: builder.returns.into_boxed_slice(),
    });
    InlinedUnit {
        instructions: builder.instructions,
        origin_map: builder.origin_map,
        unit_registers: builder.next_reg,
        caller_registers: builder.caller_registers,
        spans: builder.spans,
        meta,
        deps_loads: builder.deps_loads,
        holders: builder.holders,
        chains: builder.chains,
        roots: builder.roots,
    }
}

impl<'a> InlineBuilder<'a> {
    fn emit_function(
        &mut self,
        ctx: FrameContext,
        code: &[WideInstruction],
        mut plan: Vec<Option<PlannedCall>>,
    ) {
        let is_callee = ctx.frame.is_some();
        let unit_pcs = compute_unit_pcs(self.instructions.len(), code, &plan, is_callee);
        let cont_off = if is_callee { ctx.continuation } else { unit_pcs[code.len()] };
        let target_of = |pc: u32| unit_pcs.get(pc as usize).copied();
        for (pc, &raw) in code.iter().enumerate() {
            let origin = origin_for(ctx.frame, pc as u32);
            if let Some(planned) = plan[pc].take() {
                let next_unit_pc = unit_pcs[pc + 1];
                self.splice_call(ctx, (pc as u32, raw, origin), planned, next_unit_pc);
                debug_assert_eq!(self.instructions.len(), next_unit_pc);
                continue;
            }
            self.emit_instruction(ctx, (raw, pc as u32, origin), cont_off, &target_of);
        }
        self.spans.push(InlinedSpan {
            function_id: ctx.function_id,
            caller_len: code.len(),
        });
    }

    fn splice_call(
        &mut self,
        ctx: FrameContext,
        (pc, raw, origin): (u32, WideInstruction, Origin),
        mut planned: PlannedCall,
        next_unit_pc: usize,
    ) {
        let site = self.plan_ctx.decode_call(raw).expect("planned call decodes");
        let callee = self
            .plan_ctx
            .program
            .function(planned.target.function_id as usize);
        let callee_base = Register::from_raw(self.next_reg);
        let frame_idx = self.frames.len();
        let marker_off = self.instructions.len();
        bind_identity_reg(&mut planned.target.guard, site.callee, ctx.base);
        let (recv_src, recv_record_reg) = map_receiver(ctx.base, site.receiver);
        let args = map_args(self.plan_ctx.program, callee, ctx.base, callee_base, site.arguments);
        let (result, return_pc, continuation) = if site.returns {
            (ctx.result, ctx.return_pc.or(ctx.frame.is_none().then_some(pc)), ctx.continuation)
        } else {
            (Some(ctx.base.offset(site.result.raw())), None, next_unit_pc)
        };
        self.next_reg += callee.registers;
        self.push_frame_record(ctx, callee, (pc, callee_base, recv_record_reg), &planned.target, site);
        self.record_target_deps(&planned.target);
        self.push_word(nop_insn(), origin, (ctx.function_id, pc));
        self.markers.push((marker_off, CallSiteGuard {
            frame: frame_idx,
            guard: planned.target.guard,
            receiver: recv_src,
            args,
        }));
        let child_ctx = FrameContext {
            function_id: planned.target.function_id,
            frame: Some(frame_idx),
            base: callee_base,
            result,
            return_pc,
            continuation,
        };
        self.emit_function(child_ctx, &planned.callee_code, planned.child_plan);
    }

    fn push_frame_record(
        &mut self,
        ctx: FrameContext,
        callee: &Function,
        (pc, callee_base, recv_record_reg): (u32, Register, Register),
        target: &ResolvedTarget,
        site: quench_runtime::staged::forms::Invocation,
    ) {
        let (window, arg_count) =
            map_recovery_window(self.plan_ctx.program, ctx.base, site.arguments);
        self.frames.push(InlinedCall {
            recovery: CallRecovery::Materialize,
            parent: ctx.frame,
            call: pc,
            target: CallTarget {
                callee: CalleeBinding::Identity(target.callee_val),
                function: target.function_id,
            },
            callee_register: Register::from_raw(0),
            callee_entry_word: None,
            receiver: recv_record_reg,
            window,
            arguments: arg_count,
            result: (!site.returns).then(|| ctx.base.offset(site.result.raw())),
            base: callee_base,
            registers: callee.registers,
            alternative: None,
            function_call: None,
        });
        let masks = snapshot_masks(self.plan_ctx.program, target.function_id, callee.code.len());
        self.frame_live.push(masks);
    }

    fn emit_instruction(
        &mut self,
        ctx: FrameContext,
        (raw, orig_pc, origin): (WideInstruction, u32, Origin),
        cont_off: usize,
        target_of: &dyn Fn(u32) -> Option<usize>,
    ) {
        let jump_target = |pc: u32| target_of(pc).map(|u| u as u32);
        if ctx.frame.is_none() {
            let rewritten = retarget_caller_instruction(raw, &jump_target);
            self.push_word(rewritten, origin, (ctx.function_id, orig_pc));
            return;
        }
        let rename = |r: Register| ctx.base.offset(r.raw());
        if !raw.op().is_return() && raw.split_return().1 {
            let plain = raw.split_return().0;
            let rewritten = rename_preserving_this(plain, &rename, &jump_target)
                .expect("verified callee plain instruction renames");
            self.push_word(rewritten, origin, (ctx.function_id, orig_pc));
            let ret_off = self.instructions.len();
            let ret_insn = return_instruction(rename(raw.result_register()));
            self.push_word(ret_insn, origin, (ctx.function_id, orig_pc));
            self.returns.push((ret_off, InlinedReturn {
                result: ctx.result,
                return_pc: ctx.return_pc,
                continuation: cont_off,
            }));
            return;
        }
        let off = self.instructions.len();
        let rewritten = rename_preserving_this(raw, &rename, &jump_target)
            .expect("verified callee instruction renames");
        if raw.op().is_return() {
            self.returns.push((off, InlinedReturn {
                result: ctx.result,
                return_pc: ctx.return_pc,
                continuation: cont_off,
            }));
        }
        self.push_word(rewritten, origin, (ctx.function_id, orig_pc));
    }

    fn push_word(&mut self, insn: WideInstruction, origin: Origin, map: (u32, u32)) {
        self.instructions.push(insn);
        self.origins.push(origin);
        self.origin_map.push(map);
    }

    fn record_target_deps(&mut self, target: &ResolvedTarget) {
        if let Some(load) = &target.load {
            self.deps_loads.push(load.clone());
        }
        if let Some(holder) = target.holder {
            self.holders.push(holder);
        }
        self.chains.extend_from_slice(&target.chains);
        self.roots.push(target.callee_val);
    }
}

fn compute_unit_pcs(
    start: usize,
    code: &[WideInstruction],
    plan: &[Option<PlannedCall>],
    is_callee: bool,
) -> Vec<usize> {
    let mut pcs = Vec::with_capacity(code.len() + 1);
    let mut cursor = start;
    for (&raw, slot) in code.iter().zip(plan) {
        pcs.push(cursor);
        cursor += match slot {
            Some(c) => c.expanded_len,
            None if is_callee => non_call_len(raw),
            None => 1,
        };
    }
    pcs.push(cursor);
    pcs
}

fn bind_identity_reg(guard: &mut GuardKind, callee: Callee, base: Register) {
    if let (GuardKind::Identity { callee_reg, .. }, Callee::Register(reg)) = (guard, callee) {
        *callee_reg = base.offset(reg.raw());
    }
}

fn snapshot_masks(
    program: &ResidualProgram,
    function_id: u32,
    len: usize,
) -> Box<[Option<RegisterSet>]> {
    let live = program.shared_register_root_masks(function_id);
    (0..len).map(|pc| live.and_then(|m| m.get(pc))).collect()
}

fn map_receiver(base: Register, receiver: Receiver) -> (InlinedReceiver, Register) {
    match receiver {
        Receiver::Register(r) => {
            let reg = base.offset(r.raw());
            (InlinedReceiver::Reg(reg), reg)
        }
        Receiver::This { .. } => (
            InlinedReceiver::ParentThis,
            Register::from_raw(INLINED_RECEIVER_THIS),
        ),
        _ => (
            InlinedReceiver::Undefined,
            Register::from_raw(INLINED_RECEIVER_UNDEFINED),
        ),
    }
}

fn map_args(
    program: &ResidualProgram,
    callee: &Function,
    parent_base: Register,
    callee_base: Register,
    args: Arguments,
) -> Box<[(Register, Option<Register>)]> {
    let passed: Vec<Register> = args.registers(&program.method_arguments).collect();
    (0..usize::from(callee.params))
        .filter_map(|idx| {
            let dest = parameter_register(callee, idx)?;
            let src = passed.get(idx).map(|r| parent_base.offset(r.raw()));
            Some((callee_base.offset(dest.raw()), src))
        })
        .collect()
}

fn map_recovery_window(
    program: &ResidualProgram,
    parent_base: Register,
    args: Arguments,
) -> (Register, u16) {
    match args {
        Arguments::Window { first, count } => (parent_base.offset(first.raw()), count),
        Arguments::List(list) => {
            let regs = list.registers(&program.method_arguments);
            if let Some(&first) = regs.first()
                && regs.iter().enumerate().all(|(i, r)| r.raw() == first.raw() + i as u16)
            {
                (parent_base.offset(first.raw()), regs.len() as u16)
            } else {
                (parent_base, 0)
            }
        }
    }
}

fn origin_for(frame: Option<usize>, pc: u32) -> Origin {
    match frame {
        None => Origin::Caller(pc),
        Some(frame) => Origin::Inlined { frame, pc },
    }
}

fn retarget_caller_instruction(
    raw: WideInstruction,
    target_of: &dyn Fn(u32) -> Option<u32>,
) -> WideInstruction {
    if raw.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::JumpTarget
        && let Some(target) = target_of(raw.imm())
    {
        WideInstruction::new(raw.op(), raw.a(), raw.b(), raw.c(), target)
    } else {
        raw
    }
}

fn nop_insn() -> WideInstruction {
    crate::compiled::meaning_compiled::nop_record()
}
