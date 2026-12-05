//! The unit's lowering (`Emitter`); the constructors that plan and emit a unit live in `constructors`.

use super::*;

#[path = "emit/constructors.rs"]
mod constructors;
pub(crate) use constructors::unit;

/// The unit's instructions, origins and frames as a plan lays them out.
struct Emitter {
    unit: Unit,
}

/// A plan placed in the unit: the plan, the inlined frame it lowers into (`None` for the caller),
/// the callee's `base` and `receiver` registers, the `result` register and `continuation` its
/// completions move to, and the unit PC of each of its instructions (`flat`, and past its last).
#[derive(Clone, Copy)]
struct Placement<'a> {
    plan: &'a Plan,
    frame: Option<usize>,
    base: Register,
    receiver: Register,
    result: Register,
    continuation: u32,
    flat: &'a [u32],
}

impl Placement<'_> {
    /// The caller register that the plan's register `register` is renamed to.
    fn rename(self, register: Register) -> Register {
        self.base + register
    }

    /// The unit PC a jump to the plan's instruction `target` lands on.
    fn unit_pc(self, target: u32) -> Option<u32> {
        self.flat.get(target as usize).copied()
    }
}

impl Emitter {
    /// Emits `plan` at the unit's end. The caller's (`frame` `None`) keeps its registers and
    /// its own `Return`s; an inlined callee's are renamed to its `base`, its `this` is
    /// `receiver`, and its completions move to `result` and jump to `continuation`.
    fn emit(
        &mut self,
        plan: &Plan,
        frame: Option<usize>,
        base: Register,
        receiver: Register,
        result: Register,
        continuation: u32,
    ) -> Option<()> {
        // Unit PCs of each instruction of the function, and past its last.
        let flat = self.flat_pcs(plan, frame.is_none());
        let placement = Placement {
            plan,
            frame,
            base,
            receiver,
            result,
            continuation,
            flat: &flat,
        };
        for (pc, (instruction, calls)) in plan.code.iter().copied().zip(&plan.calls).enumerate() {
            self.emit_instruction(placement, pc, instruction, calls)?;
        }
        Some(())
    }

    /// Emits the instruction at `pc` of `placement`'s plan: a call with its inlined alternatives,
    /// a caller instruction in the root, or an inlined callee's instruction.
    fn emit_instruction(
        &mut self,
        placement: Placement<'_>,
        pc: usize,
        instruction: WideInstruction,
        calls: &[InlinedPlan],
    ) -> Option<()> {
        let origin = origin_of(placement.frame, pc as u32);
        if !calls.is_empty() {
            return self.emit_call(placement, pc, instruction, calls, origin);
        }
        if placement.frame.is_none() {
            let target_of = |target: u32| placement.unit_pc(target);
            return self.emit_caller_instruction(instruction, origin, &target_of);
        }
        self.emit_inlined(instruction, origin, placement)
    }

    fn emit_caller_instruction(
        &mut self,
        instruction: WideInstruction,
        origin: Origin,
        target_of: &dyn Fn(u32) -> Option<u32>,
    ) -> Option<()> {
        // A caller instruction keeps its registers; a jump goes to its target's unit PC.
        let retargeted = if instruction.op().immediate_role()
            == quench_runtime::bytecode::ImmediateRole::JumpTarget
        {
            WideInstruction::new(
                instruction.op(),
                instruction.a(),
                instruction.b(),
                instruction.c(),
                target_of(instruction.imm())?,
            )
        } else {
            instruction
        };
        self.unit.instructions.push(retargeted);
        self.unit.origins.push(origin);
        Some(())
    }

    /// The unit PC of each instruction of `plan`, and of the position past its last.
    fn flat_pcs(&self, plan: &Plan, root: bool) -> Vec<u32> {
        let mut flat = Vec::with_capacity(plan.code.len() + 1);
        let mut at = self.unit.instructions.len() as u32;
        for length in plan.lengths(root) {
            flat.push(at);
            at += length;
        }
        flat.push(at);
        flat
    }

    /// Pushes `instructions`, each with `origin`, at the unit's end.
    fn push_all(
        &mut self,
        instructions: impl IntoIterator<Item = WideInstruction>,
        origin: Origin,
    ) {
        for instruction in instructions {
            self.unit.instructions.push(instruction);
            self.unit.origins.push(origin);
        }
    }

    /// Emits the call at `pc` (`instruction`) with its inlined `calls` alternatives, then the
    /// call's own instruction where it keeps one.
    fn emit_call(
        &mut self,
        placement: Placement<'_>,
        pc: usize,
        instruction: WideInstruction,
        calls: &[InlinedPlan],
        origin: Origin,
    ) -> Option<()> {
        // A returning call's callee completes what makes the call: an inlined callee
        // completes the call that inlined it, so its result and continuation pass
        // through; the caller uses its original final Return so SourcePc recovery
        // can never execute an already-completed Call again.
        let completion = Self::call_completion(placement, pc, instruction)?;
        let keeps = placement.plan.keeps_call(pc, placement.frame.is_none());
        for (alternative, call) in calls.iter().enumerate() {
            let more = alternative + 1 < calls.len() + usize::from(keeps);
            self.push_inlined_alternative(
                placement,
                pc,
                instruction,
                origin,
                call,
                more,
                completion,
            )?;
        }
        self.unit.instructions.extend(keeps.then_some(instruction));
        self.unit.origins.extend(keeps.then_some(origin));
        Some(())
    }

    /// Pushes the inlined alternative `call` of the call at `pc`: its frame record, its marker and
    /// its unit, emitted from `call.plan`. `more` says a later alternative follows it.
    fn push_inlined_alternative(
        &mut self,
        placement: Placement<'_>,
        pc: usize,
        instruction: WideInstruction,
        origin: Origin,
        call: &InlinedPlan,
        more: bool,
        completion: (Register, u32),
    ) -> Option<()> {
        let (call_result, call_continuation) = completion;
        let index = self.unit.frames.len();
        let marker = self.unit.instructions.len();
        self.unit.markers.push(marker);
        let callee_base = Register::try_from(call.base).ok()?;
        let next = more.then(|| marker + 1 + call.plan.length(false) as usize);
        let frame_record = Self::inlined_call_record(
            placement,
            pc,
            instruction,
            call,
            callee_base,
            call_result,
            next,
        );
        self.unit.frames.push(frame_record);
        self.push_marker(origin);
        self.emit(
            &call.plan,
            Some(index),
            callee_base,
            frame_record.receiver,
            call_result,
            call_continuation,
        )?;
        Some(())
    }

    /// Pushes the marker that opens an inlined alternative: the call's guards and bindings
    /// (`Lowering::inline_call`). A callee other than this frame's goes to the next alternative,
    /// and past the last leaves at the call itself, before any of its effects.
    fn push_marker(&mut self, origin: Origin) {
        self.unit
            .instructions
            .push(super::super::meaning_compiled::nop_record());
        self.unit.origins.push(origin);
    }

    /// The frame record of the inlined alternative `call` of the call at `pc`: its unit starts
    /// at `callee_base`, and its completions move to `call_result`.
    fn inlined_call_record(
        placement: Placement<'_>,
        pc: usize,
        instruction: WideInstruction,
        call: &InlinedPlan,
        callee_base: Register,
        call_result: Register,
        next: Option<usize>,
    ) -> InlinedCall {
        let returns = instruction.returns_from_frame();
        InlinedCall {
            recovery: call.recovery,
            parent: placement.frame,
            call: pc as u32,
            target: call.target,
            callee_register: placement.rename(instruction.register_b()),
            callee_entry_word: None,
            receiver: placement.rename(instruction.register_c()),
            window: placement.rename(ImmediateLayout::call_window_base(instruction.imm())),
            arguments: ImmediateLayout::argument_count(instruction.imm()),
            result: (!returns).then_some(call_result),
            base: callee_base,
            registers: call.registers,
            alternative: next,
            function_call: placement.plan.through_call[pc]
                .map(|(native, through)| (placement.rename(native), through)),
        }
    }

    /// The register and continuation the completions of the call at `pc` move to: the caller's
    /// own `result` and `continuation` for an inlined callee that returns, else the call's result
    /// register and the next instruction.
    fn call_completion(
        placement: Placement<'_>,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<(Register, u32)> {
        let returns = instruction.returns_from_frame();
        Some(match (returns, placement.frame.is_none()) {
            (true, false) => (placement.result, placement.continuation),
            (true, true) => {
                let terminal = terminal_return(&placement.plan.code)?;
                (
                    placement.rename(placement.plan.code[terminal].register_a()),
                    placement.flat[terminal],
                )
            }
            (false, _) => (
                placement.rename(instruction.result_register()),
                placement.flat[pc + 1],
            ),
        })
    }
    /// An inlined callee's instruction as its caller's unit holds it (`unfold::into`): registers renamed to the
    /// callee's `base`, its `this` read from `receiver`, and its completions moved to `result` and jumped to
    /// `continuation`. An exit-only operation and a nested field lookup keep the operands the lowering reads in place
    /// (`lane_kept`).
    // HAND-WRITTEN [op Return]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    fn emit_inlined(
        &mut self,
        instruction: WideInstruction,
        origin: Origin,
        placement: Placement<'_>,
    ) -> Option<()> {
        use quench_runtime::bytecode::unfold;
        let register = |register: Register| placement.rename(register);
        let target_of = |target: u32| placement.unit_pc(target);
        let frame = unfold::Frame {
            register: &register,
            this: placement.receiver,
            result: placement.result,
            continuation: placement.continuation,
            target: &target_of,
            completion: unfold::Completion::Always,
        };
        self.push_unfolded(instruction, origin, &frame)
    }

    /// Pushes the caller instructions an inlined callee's `instruction` becomes in `frame`, each
    /// with `origin`: its kept form (`lane_kept`) where the lowering keeps the operands, else the
    /// general unfolding (`unfold::into`).
    fn push_unfolded(
        &mut self,
        instruction: WideInstruction,
        origin: Origin,
        frame: &quench_runtime::bytecode::unfold::Frame<'_>,
    ) -> Option<()> {
        use quench_runtime::bytecode::unfold;
        let parts = match lane_kept(instruction, frame.register) {
            // A returning nested lookup computes into its own register, then completes as its `Return` would.
            Some(kept) if super::super::osr_loop::inlined_returning(instruction) => {
                let mut parts = smallvec::smallvec![kept];
                parts.extend(unfold::into(
                    WideInstruction::new(
                        quench_runtime::bytecode::Op::Return,
                        instruction.result_register(),
                        0,
                        0,
                        0,
                    ),
                    frame,
                )?);
                parts
            }
            Some(kept) => smallvec::smallvec![kept],
            None => unfold::into(instruction, frame)?,
        };
        self.push_all(parts, origin);
        Some(())
    }
}

/// Where the instruction at `pc` of a plan's code sits: in the caller, or in the inlined frame `frame`.
fn origin_of(frame: Option<usize>, pc: u32) -> Origin {
    match frame {
        None => Origin::Caller(pc),
        Some(frame) => Origin::Inlined { frame, pc },
    }
}

/// An inlined callee's instruction the lowering runs with its own operands where the general rename does not take them:
/// an exit-only operation (`inlinable`), whose registers rename for the analyses as the lowering leaves at it and
/// recovery runs the callee's own instruction, a construction, and a nested field lookup, whose site keeps its base
/// (`site_field_read`) so only its result renames; none for an instruction that returns its result but such a lookup.
// HAND-WRITTEN [Operation LoadName; lane handler]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn lane_kept(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
) -> Option<WideInstruction> {
    // Any other instruction that returns its result splits as `unfold::into` splits it.
    let returning = super::super::osr_loop::inlined_returning(instruction);
    Some(match () {
        _ if returning && !site_field_read(instruction) => return None,
        _ if Operation::<u64, ()>::is_throw(instruction)
            || matches!(
                Operation::<u64, ()>::decode_load_name(instruction, ()),
                Some(Operation::LoadName { receiver: None, .. })
            ) =>
        {
            kept_exit(instruction, register)
        }
        _ if super::super::meaning_compiled::is_construct(instruction) => {
            super::super::meaning_compiled::construct_record(
                register(instruction.a()),
                register(instruction.b()),
                register(instruction.c()),
                instruction.imm(),
            )
        }
        _ if site_field_read(instruction) => kept_field_read(instruction, register, returning),
        _ => return None,
    })
}

/// An exit-only operation's kept form: its operands stay in place, with only its `a` register
/// renamed, so the lowering leaves at it.
fn kept_exit(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
) -> WideInstruction {
    WideInstruction::new(
        instruction.op(),
        register(instruction.a()),
        instruction.b(),
        instruction.c(),
        instruction.imm(),
    )
}

/// A nested field lookup's kept form: a returning lookup keeps its base and renames only its
/// result; any other lookup keeps its flags and becomes a `get_field` record of its own.
fn kept_field_read(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    returning: bool,
) -> WideInstruction {
    if returning {
        WideInstruction::new(
            instruction.op(),
            register(instruction.result_register()),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        )
    } else {
        let flags = instruction.result_flags();
        super::super::meaning_compiled::get_field_record(
            flags | register(instruction.result_register()),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        )
    }
}
