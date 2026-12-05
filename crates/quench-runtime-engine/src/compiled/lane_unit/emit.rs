//! The unit's lowering (`Emitter`) and the constructors that plan and emit a unit.

use super::*;

/// The unit's instructions, origins and frames as a plan lays them out.
struct Emitter {
    unit: Unit,
}

impl Emitter {
    /// Emits `plan` at the unit's end. The caller's (`frame` `None`) keeps its registers and
    /// its own `Return`s; an inlined callee's are renamed to its `base`, its `this` is
    /// `receiver`, and its completions move to `result` and jump to `continuation`.
    #[allow(clippy::too_many_arguments)]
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
        for (pc, (instruction, calls)) in plan.code.iter().copied().zip(&plan.calls).enumerate() {
            self.emit_pc(
                plan,
                frame,
                pc,
                (instruction, calls.as_slice()),
                &flat,
                (base, receiver, result, continuation),
            )?;
        }
        Some(())
    }

    /// Emits the instruction at `pc` of `plan`: a call with its inlined alternatives, else the
    /// instruction itself (kept in the caller, renamed into an inlined frame).
    fn emit_pc(
        &mut self,
        plan: &Plan,
        frame: Option<usize>,
        pc: usize,
        (instruction, calls): (WideInstruction, &[InlinedPlan]),
        flat: &[u32],
        (base, receiver, result, continuation): (Register, Register, Register, u32),
    ) -> Option<()> {
        let origin = origin_of(frame, pc as u32);
        let target_of = |target: u32| flat.get(target as usize).copied();
        if !calls.is_empty() {
            return self.emit_call(
                plan,
                frame,
                pc,
                instruction,
                calls,
                origin,
                base,
                flat,
                result,
                continuation,
            );
        }
        if frame.is_none() {
            return self.emit_caller_instruction(instruction, origin, &target_of);
        }
        let register = |register: Register| base + register;
        self.emit_inlined(
            instruction,
            origin,
            &register,
            receiver,
            result,
            continuation,
            &target_of,
        )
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

    /// Emits the call at `pc` (`instruction`) with its inlined `calls` alternatives, then the
    /// call's own instruction where it keeps one.
    fn emit_call(
        &mut self,
        plan: &Plan,
        frame: Option<usize>,
        pc: usize,
        instruction: WideInstruction,
        calls: &[InlinedPlan],
        origin: Origin,
        base: Register,
        flat: &[u32],
        result: Register,
        continuation: u32,
    ) -> Option<()> {
        // A returning call's callee completes what makes the call: an inlined callee
        // completes the call that inlined it, so its result and continuation pass
        // through; the caller uses its original final Return so SourcePc recovery
        // can never execute an already-completed Call again.
        let completion = Self::call_completion(
            plan,
            pc,
            instruction,
            base,
            flat,
            result,
            continuation,
            frame.is_none(),
        )?;
        self.push_call_alternatives(
            plan,
            frame,
            pc,
            instruction,
            calls,
            origin,
            base,
            completion,
        )
    }

    /// Pushes the inlined `calls` of the call at `pc`, each completing to `completion` (its
    /// result register and continuation), then the call's own instruction where it keeps one.
    fn push_call_alternatives(
        &mut self,
        plan: &Plan,
        frame: Option<usize>,
        pc: usize,
        instruction: WideInstruction,
        calls: &[InlinedPlan],
        origin: Origin,
        base: Register,
        (call_result, call_continuation): (Register, u32),
    ) -> Option<()> {
        let keeps = plan.keeps_call(pc, frame.is_none());
        for (alternative, call) in calls.iter().enumerate() {
            let more = alternative + 1 < calls.len() + usize::from(keeps);
            self.push_inlined_alternative(
                plan,
                frame,
                pc,
                instruction,
                origin,
                base,
                call,
                more,
                call_result,
                call_continuation,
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
        plan: &Plan,
        frame: Option<usize>,
        pc: usize,
        instruction: WideInstruction,
        origin: Origin,
        base: Register,
        call: &InlinedPlan,
        more: bool,
        call_result: Register,
        call_continuation: u32,
    ) -> Option<()> {
        let index = self.unit.frames.len();
        let marker = self.push_marker(origin);
        let callee_base = Register::try_from(call.base).ok()?;
        let next = more.then(|| marker + 1 + call.plan.length(false) as usize);
        let frame_record = Self::inlined_call_record(
            plan,
            frame,
            pc,
            instruction,
            call,
            base,
            call_result,
            callee_base,
            next,
        );
        self.unit.frames.push(frame_record);
        self.emit(
            &call.plan,
            Some(index),
            callee_base,
            frame_record.receiver,
            call_result,
            call_continuation,
        )
    }

    /// Pushes the marker of an inlined alternative and returns its unit PC: the call's guards
    /// and bindings (`Lowering::inline_call`); a callee other than this frame's goes to the next
    /// alternative, and past the last leaves at the call itself, before any of its effects.
    fn push_marker(&mut self, origin: Origin) -> usize {
        let marker = self.unit.instructions.len();
        self.unit.markers.push(marker);
        self.unit
            .instructions
            .push(super::super::meaning_compiled::nop_record());
        self.unit.origins.push(origin);
        marker
    }

    /// The frame record of the inlined alternative `call` of the call at `pc`: its unit starts
    /// at `callee_base`, and its completions move to `call_result`.
    fn inlined_call_record(
        plan: &Plan,
        frame: Option<usize>,
        pc: usize,
        instruction: WideInstruction,
        call: &InlinedPlan,
        base: Register,
        call_result: Register,
        callee_base: Register,
        next: Option<usize>,
    ) -> InlinedCall {
        let returns = instruction.returns_from_frame();
        let register = |register: Register| base + register;
        InlinedCall {
            recovery: call.recovery,
            parent: frame,
            call: pc as u32,
            target: call.target,
            callee_register: register(instruction.register_b()),
            callee_entry_word: None,
            receiver: register(instruction.register_c()),
            window: register(ImmediateLayout::call_window_base(instruction.imm())),
            arguments: ImmediateLayout::argument_count(instruction.imm()),
            result: (!returns).then_some(call_result),
            base: callee_base,
            registers: call.registers,
            alternative: next,
            function_call: plan.through_call[pc]
                .map(|(native, through)| (register(native), through)),
        }
    }

    /// The register and continuation the completions of the call at `pc` move to: the caller's
    /// own `result` and `continuation` for an inlined callee that returns, else the call's result
    /// register and the next instruction.
    fn call_completion(
        plan: &Plan,
        pc: usize,
        instruction: WideInstruction,
        base: Register,
        flat: &[u32],
        result: Register,
        continuation: u32,
        root: bool,
    ) -> Option<(Register, u32)> {
        let register = |register: Register| base + register;
        let returns = instruction.returns_from_frame();
        Some(match (returns, root) {
            (true, false) => (result, continuation),
            (true, true) => {
                let terminal = terminal_return(&plan.code)?;
                (register(plan.code[terminal].register_a()), flat[terminal])
            }
            (false, _) => (register(instruction.result_register()), flat[pc + 1]),
        })
    }
    /// An inlined callee's instruction as its caller's unit holds it (`unfold::into`): registers renamed to the
    /// callee's `base`, its `this` read from `receiver`, and its completions moved to `result` and jumped to
    /// `continuation`. An exit-only operation and a nested field lookup keep the operands the lowering reads in place
    /// (`lane_kept`).
    #[allow(clippy::too_many_arguments)]
    // HAND-WRITTEN [op Return]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    fn emit_inlined(
        &mut self,
        instruction: WideInstruction,
        origin: Origin,
        register: &dyn Fn(Register) -> Register,
        receiver: Register,
        result: Register,
        continuation: u32,
        target_of: &dyn Fn(u32) -> Option<u32>,
    ) -> Option<()> {
        use quench_runtime::bytecode::unfold;
        let frame = unfold::Frame {
            register,
            this: receiver,
            result,
            continuation,
            target: target_of,
            completion: unfold::Completion::Always,
        };
        self.push_inlined(instruction, origin, register, &frame)
    }

    /// Pushes the parts of an inlined callee's `instruction` in `frame`: the lane's kept operands
    /// (`lane_kept`) or the parts `unfold::into` splits it into.
    fn push_inlined(
        &mut self,
        instruction: WideInstruction,
        origin: Origin,
        register: &dyn Fn(Register) -> Register,
        frame: &quench_runtime::bytecode::unfold::Frame<'_>,
    ) -> Option<()> {
        use quench_runtime::bytecode::unfold;
        let parts = match lane_kept(instruction, register) {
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
        for part in parts {
            self.unit.instructions.push(part);
            self.unit.origins.push(origin);
        }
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
        _ if is_exit_or_unreceivered_load(instruction) => WideInstruction::new(
            instruction.op(),
            register(instruction.a()),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        ),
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

/// Whether `instruction` is a throw or a `LoadName` without a receiver: an exit-only operation the lowering leaves at.
fn is_exit_or_unreceivered_load(instruction: WideInstruction) -> bool {
    Operation::<u64, ()>::is_throw(instruction)
        || matches!(
            Operation::<u64, ()>::decode_load_name(instruction, ()),
            Some(Operation::LoadName { receiver: None, .. })
        )
}

/// The kept field read of a `site_field_read` instruction: a returning lookup renames only its
/// result, any other keeps the lookup record with its flags.
fn kept_field_read(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    returning: bool,
) -> WideInstruction {
    if returning {
        return WideInstruction::new(
            instruction.op(),
            register(instruction.result_register()),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        );
    }
    let flags = instruction.result_flags();
    super::super::meaning_compiled::get_field_record(
        flags | register(instruction.result_register()),
        instruction.b(),
        instruction.c(),
        instruction.imm(),
    )
}

/// `function` (`function_id`) with each call `targets` names (by function and PC), whose
/// callee `body` gives and qualifies, spliced in transitively under the default inlining
/// budget. A unit with no inlined call is the function itself.
pub(crate) fn unit<'f>(
    program: &quench_runtime::ResidualProgram,
    function_id: u32,
    function: &Function,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &dyn Fn(u32) -> Option<&'f Function>,
) -> Option<Unit> {
    with_budget(
        program,
        function_id,
        function,
        MAX_UNIT_INLINED_INSTRUCTIONS,
        targets,
        body,
    )
}

/// Plan the same unit under a smaller inlining budget after code-size rejection.
pub(crate) fn with_budget<'f>(
    program: &quench_runtime::ResidualProgram,
    function_id: u32,
    function: &Function,
    budget: usize,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    body: &dyn Fn(u32) -> Option<&'f Function>,
) -> Option<Unit> {
    with_trips(
        program,
        function_id,
        function,
        (
            budget,
            super::super::tier_policy::STATIC_ROWS
                .lane_body
                .max_inlined_instructions,
        ),
        targets,
        &|_, _| None,
        body,
    )
}

/// `with_budget` weighing each call site by the loop trip counts `trips` gives (by function
/// and loop header; `None` where the loop has not run), which `weights` spends the budget by.
#[allow(clippy::too_many_arguments)]
pub(crate) fn with_trips<'f>(
    program: &quench_runtime::ResidualProgram,
    function_id: u32,
    function: &Function,
    (budget, max_inlined): (usize, usize),
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
    trips: &dyn Fn(u32, u32) -> Option<u64>,
    body: &dyn Fn(u32) -> Option<&'f Function>,
) -> Option<Unit> {
    let caller_registers = function.registers;
    let mut planner = Planner {
        program,
        targets: &|function, pc| {
            targets(function, pc)
                .into_iter()
                .filter(|target| target.function != function_id)
                .collect()
        },
        body,
        registers: u32::from(caller_registers),
        budget,
        max_inlined,
        trips,
        weight: 1,
        path: Vec::new(),
        choice: weights::Choice::default(),
    };
    let plan = planner.plan_weighted(function_id, function, budget);
    let registers = u16::try_from(planner.registers).ok()?;
    let mut emitter = unit_emitter(&plan, caller_registers, registers);
    emitter.emit(&plan, None, 0, 0, 0, 0)?;
    Some(emitter.unit)
}

/// An emitter over an empty unit of the caller's `caller_registers` and `registers`, sized for `plan`'s code.
fn unit_emitter(plan: &Plan, caller_registers: u16, registers: u16) -> Emitter {
    Emitter {
        unit: Unit {
            instructions: Vec::with_capacity(plan.length(true) as usize),
            origins: Vec::with_capacity(plan.length(true) as usize),
            frames: Vec::new(),
            markers: Vec::new(),
            caller_registers,
            registers,
            end: plan.code.len() as u32,
        },
    }
}
