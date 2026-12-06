//! The JS tier's VM methods: the tier's run modes and enrolment, the pushed-call completions, and the JS frame entries into compiled code.

use super::*;

#[quench_macros::ext(CompiledJsTierVm)]
impl Vm {
    pub(crate) fn set_execution_mode(&mut self, mode: ExecutionMode) {
        self.lanes.execution_mode = mode;
        self.lanes.lane_tiers_run = None;
        #[cfg(feature = "jit")]
        crate::regexp_native::enable(
            mode.runs_native(),
            (
                self.program_state.programs.tiers().regexp_stitch_runs(),
                self.program_state.programs.tiers().regexp_native_runs,
            ),
        );
        self.set_narrow_runs(!mode.runs_native());
    }

    /// Lets hot functions reach lane bodies by the tier gate (`Runtime` runs for speed).
    pub(crate) fn enable_lane_methods(&mut self) {
        self.program_state.programs.enable_js_lane_methods();
    }

    /// Whether the process enrolled the lane-body tier (a mode selection, not realm state).
    #[cfg(test)]
    pub(crate) fn methods_enrolled_in_lane(&self) -> bool {
        self.program_state.programs.js_jit_lane_methods_enabled()
    }

    pub(crate) fn native_execution_rejections(&self) -> u64 {
        self.lanes.native_execution_rejections
    }

    pub(crate) fn record_native_execution_rejection(&mut self) {
        self.lanes.native_execution_rejections =
            self.lanes.native_execution_rejections.saturating_add(1);
    }

    pub(crate) fn execution_mode(&self) -> ExecutionMode {
        self.lanes.execution_mode
    }

    /// A compiled tier's poll page is usable only when the shared entry can
    /// resume the protected-page fault back into the interpreter.
    pub(crate) fn compiled_poll_page(&self) -> Option<(usize, usize)> {
        native_poll_page(&self.lanes.execution_interrupt)
    }

    /// Whether the entry paths claim `function`: a numeric candidate that pays for a native
    /// entry, or a body a lane body may take.
    pub(crate) fn js_tier_may_claim(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
    ) -> bool {
        // A function of a program with a loaded AOT image is claimed at its first entry, whatever its size and mode: its
        // image body is compiled already, so there is no compile to amortize, and an execution-only build has nothing else
        // to run it with.
        if self.images_run_in_lane()
            && self
                .program_state
                .programs
                .ahead_images(id, program)
                .is_some()
        {
            return true;
        }
        if !self.claim_unit_compiles(program) {
            return false;
        }
        let Some(facts) = self.program_state.programs.js_entry_facts(id, function) else {
            return false;
        };
        let state = self.program_state.programs.js_tier(id, function);
        // Lane bodies claim only bodies that can amortize an entry (`amortizes_entry`): a claim
        // costs a short call-free one its leaf calls. A function the numeric tier cannot take
        // is still theirs to claim.
        let lane_claims = self.lane_body_claims(program, function);
        if quench_runtime::vm::tier_machine::js_tier_state(state.as_ref())
            == quench_runtime::vm::tier_machine::TierState::Declined
        {
            return lane_claims;
        }
        // Inlining may erase a short body's calls; a call-free candidate still has
        // to pay for native entry under the same cost policy.
        let candidate = facts.candidate && self.candidate_body_claims(program, function);
        candidate || lane_claims
    }

    /// Whether the Cranelift unit admission compiles a claim of a `program` function: the function
    /// tiers claim, and so do lane bodies, which `--b-jit` stitches from stencils (`UnitKind::Claim`).
    fn claim_unit_compiles(&mut self, program: &ResidualProgram) -> bool {
        admission::specialize(admission::UnitRequest {
            kind: admission::UnitKind::Claim,
            facts: admission::UnitFacts {
                base_lane_allowed: self.program_state.programs.js_jit_lane_methods_enabled()
                    && self.tier_may_run(&[crate::compiled::admission::Tier::Base]),
                wasm_program: program.kind == quench_runtime::bytecode::ProgramKind::Wasm,
                ..Default::default()
            },
        })
        .compiled()
        .is_some()
    }

    /// Whether lane bodies claim `function`: only a body that can amortize an entry
    /// (`body_may_amortize_in_lane`).
    fn lane_body_claims(&mut self, program: &ResidualProgram, function: u32) -> bool {
        self.program_state.programs.js_jit_lane_methods_enabled()
            && program.function_get(function as usize).is_some_and(|body| {
                body_may_amortize_in_lane(self.program_state.programs.tiers(), body)
            })
    }

    /// Whether a candidate `function` pays for its native entry: a leaf (`leaf_body`) that does not
    /// amortize a claim is not claimed, since the claim gives up its leaf calls for an activation and
    /// nothing in the body pays for that. Such a body keeps its leaf form, as it does in an
    /// interpreter-only run (the decision is made once, at its target shape).
    fn candidate_body_claims(&mut self, program: &ResidualProgram, function: u32) -> bool {
        program.function_get(function as usize).is_some_and(|body| {
            pays_native_entry(body)
                && (body_may_amortize_in_lane(self.program_state.programs.tiers(), body)
                    || crate::dispatch_fast::call_body_forms::leaf_body(body, program, |atom| {
                        self.is_private_name(atom)
                    })
                    .is_none())
        })
    }

    /// The JavaScript tier at the entry of a frameless lane activation of `function`, as
    /// `js_tier_frame_entry` is at a frame's: with the native result, the PC of the
    /// instruction the activation continues at, its register and the value to write there;
    /// else `None`, and the activation runs from its entry. `parameters` are the
    /// activation's parameter registers.
    pub(crate) fn js_tier_activation_entry(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        #[cfg(feature = "jit")]
        {
            self.js_tier_activation_entry_compiled(program, id, function, parameters)
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, id, function, parameters);
            None
        }
    }

    /// An execution-only build (no `jit`) compiles no function at an activation's entry.
    #[cfg(feature = "jit")]
    pub(super) fn js_tier_activation_entry_compiled(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        // A compiled body that reads only its parameters runs as a direct call does
        // (`js_jit_compiled_call`); the activation completes at its `Return` with the result.
        if let Some(value) = self.js_jit_compiled_call(program, (id, function), false, parameters) {
            let body = program.function_get(function as usize)?;
            let last_pc = body.code.len().checked_sub(1)?;
            let terminal = body.code.get(last_pc)?.as_wide();
            if meaning_compiled::is_return(terminal) {
                return Some((last_pc, terminal.register_a(), value));
            }
        }
        let entry = TierEntry {
            program: id,
            function,
            parameters: parameters.iter().copied().collect(),
            facts: self.program_state.programs.js_entry_facts(id, function)?,
        };
        let entered = self.js_jit_at_entry(program, &entry);
        if entered.is_none() {
            self.program_state
                .programs
                .record_js_jit_fallback_entry(id, function);
        }
        entered
    }

    /// The callee's depth-0 capture under the same environment binding as the lane.
    pub(crate) fn environment_capture(&mut self, env: Value, slot: u16) -> Option<Value> {
        // A frameless activation's function has no environment of its own
        // (`load_capture_walk_miss`).
        let (slots, root) = self.walked_capture_slots(env, false, 0)?;
        // SAFETY: as `Vm::walked_capture_slots`; nothing collects before the read.
        self.owned_capture(unsafe { &*slots }, root, slot)
    }

    /// Runs the body a native caller's call pushed (`push_in_loop_call`) to its completion on
    /// the native stack, so the caller continues past the call natively instead of stopping
    /// for the loop to run the callee and entering again after it; a `call`'s returning from
    /// the caller's frame returns its value. A callee of another program, or one past the
    /// native stack budget, stays the loop's push.
    #[cfg(feature = "native-execution")]
    pub(super) fn complete_pushed_call(
        &mut self,
        program: &ResidualProgram,
        caller: usize,
        call: WideInstruction,
        step: Result<quench_runtime::vm::StepResult, JsError>,
    ) -> Result<quench_runtime::vm::StepResult, JsError> {
        // A construction yields its receiver unless the body returns an object, as the loop's
        // return of a pushed constructor does (`CallCompletion::Constructor`).
        let (destination, call_guard, constructed) = match pushed_frame_parts(step) {
            Ok(parts) => parts,
            Err(step) => return step,
        };
        let callee = self.call_stack.frames.len() - 1;
        let stack = (self.call_stack.frames[callee].program
            == self.call_stack.frames[caller].program)
            .then(quench_runtime::stack::StackGuard::enter_optional)
            .flatten();
        let Some(_stack) = stack else {
            return Ok(push_frame_step(destination, call_guard, constructed));
        };
        let result = self.run_pushed_body(program, callee);
        // A construction yields the activation's own receiver, which a derived constructor's
        // `super()` binds in the body.
        let outcome = self.complete_user_frame(result, constructed.is_some());
        drop(call_guard);
        self.finish_pushed_call(caller, destination, call, outcome?)
    }

    /// Runs the pushed body in `callee`: a linked body that returns completes the call without a
    /// loop; any other transition it made is the loop's to continue, as its own entry of the
    /// body would.
    #[cfg(feature = "native-execution")]
    pub(super) fn run_pushed_body(
        &mut self,
        program: &ResidualProgram,
        callee: usize,
    ) -> Result<quench_runtime::vm::FrameOutcome, JsError> {
        let caller_registers = self.call_stack.active_registers;
        self.call_stack.active_registers = self.call_stack.frames[callee].registers.as_mut_ptr();
        let result = self.run_frame_general(program, callee);
        self.call_stack.active_registers = caller_registers;
        result
    }

    /// The completed body's value as the pushing call's result: a construction yields the
    /// body's object or else its receiver; a `call` returning from the caller's frame returns
    /// it, any other writes the call's destination register.
    #[cfg(feature = "native-execution")]
    pub(super) fn finish_pushed_call(
        &mut self,
        caller: usize,
        destination: Register,
        call: WideInstruction,
        outcome: quench_runtime::vm::FrameOutcome,
    ) -> Result<quench_runtime::vm::StepResult, JsError> {
        let outcome = match outcome {
            quench_runtime::vm::FrameOutcome::ConstructComplete { value, this } => {
                quench_runtime::vm::FrameOutcome::Complete(Value::from_bits(
                    quench_runtime::staged::call_construct::concrete_construct_value(
                        value.to_bits(),
                        this.to_bits(),
                        self.is_object_like(value),
                    ),
                ))
            }
            outcome => outcome,
        };
        match outcome {
            quench_runtime::vm::FrameOutcome::Complete(value) if call.returns_from_frame() => {
                Ok(quench_runtime::vm::StepResult::Return(value))
            }
            quench_runtime::vm::FrameOutcome::Complete(value) => {
                self.call_stack.frames[caller].registers[usize::from(destination)] = value;
                Ok(quench_runtime::vm::StepResult::Continue)
            }
            _ => Err(JsError::validation(
                "an in-loop body completed without its value".into(),
            )),
        }
    }

    /// The JavaScript tier at the entry of `frame`, an initialized frame at PC zero, made
    /// wherever a frame is entered: the general loop, and the lane's in-place frame calls
    /// (`frame_call_in_lane`). With the native result written to its return register, the PC
    /// of the `Return` that completes the frame; else `None`, the entry counted as an
    /// interpreter fallback, and the untouched frame runs from its entry.
    pub(crate) fn js_tier_frame_entry(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
    ) -> Option<usize> {
        #[cfg(feature = "jit")]
        {
            self.js_tier_frame_entry_compiled(program, frame)
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, frame);
            None
        }
    }

    /// An execution-only build (no `jit`) compiles no function at an entry.
    #[cfg(feature = "jit")]
    pub(super) fn js_tier_frame_entry_compiled(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
    ) -> Option<usize> {
        if !self.lanes.execution_mode.compiles() {
            return None;
        }
        if std::mem::take(&mut self.call_stack.frames[frame].js_jit_skip_entry_once) {
            return None;
        }
        let function = self.call_stack.frames[frame].function;
        let program_id = self.call_stack.frames[frame].program;
        // Most entries are of functions no tier path can take.
        let facts = self
            .program_state
            .programs
            .js_entry_facts(program_id, function)?;
        let at_entry = self.call_stack.frames[frame].pc == 0;
        if !facts.candidate && at_entry {
            self.program_state.programs.observe_unclaimed_entry(
                program,
                program_id,
                function,
                &self.call_stack.frames[frame].registers,
            );
        }
        let compiled_entry = (facts.candidate && at_entry)
            .then(|| self.candidate_frame_entry(program, frame, facts))
            .flatten()
            .and_then(|entry| self.js_jit_at_entry(program, &entry));
        if let Some((return_pc, return_register, value)) = compiled_entry {
            // The frame's own register file: a lane frame call reaches here before
            // `active_registers` names the frame (`enter_script_frame_in_lane`).
            self.call_stack.frames[frame].registers[usize::from(return_register)] = value;
            return Some(return_pc);
        }
        self.record_frame_interpreter_entry(program, frame, program_id, function);
        None
    }

    /// The entry of the frame `frame` at its first instruction, with its parameter registers and the
    /// facts of its function.
    #[cfg(feature = "jit")]
    fn candidate_frame_entry(
        &self,
        program: &ResidualProgram,
        frame: usize,
        facts: Rc<crate::js_compiled::JsEntryFacts>,
    ) -> Option<TierEntry> {
        let record = self.call_stack.frames.get(frame)?;
        let params = program.function_get(record.function as usize)?.params;
        Some(TierEntry {
            program: record.program,
            function: record.function,
            parameters: record
                .registers
                .iter()
                .copied()
                .take(usize::from(params))
                .collect(),
            facts,
        })
    }

    /// Counts an entry of `function` that the interpreter runs, and starts the frame's interpreter
    /// timer where diagnostics are on.
    #[cfg(feature = "jit")]
    fn record_frame_interpreter_entry(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
        program_id: ProgramId,
        function: u32,
    ) {
        self.program_state
            .programs
            .record_js_jit_fallback_entry(program_id, function);
        if program.kind != quench_runtime::bytecode::ProgramKind::Wasm
            && self.program_state.programs.js_jit_diagnostics_enabled()
            && self.call_stack.frames[frame]
                .js_jit_interpreter_started
                .is_none()
        {
            self.call_stack.frames[frame].js_jit_interpreter_started =
                Some(std::time::Instant::now());
        }
    }
}

/// The destination, guard and construction receiver of a pushed frame; any other step is handed
/// back unchanged.
#[cfg(feature = "native-execution")]
fn pushed_frame_parts(
    step: Result<quench_runtime::vm::StepResult, JsError>,
) -> Result<
    (
        Register,
        quench_runtime::stack::GuestCallGuard,
        Option<Value>,
    ),
    Result<quench_runtime::vm::StepResult, JsError>,
> {
    use quench_runtime::vm::{CallCompletion, StepResult};
    match step {
        Ok(StepResult::PushFrame {
            destination,
            call_guard,
            completion: CallCompletion::Value,
        }) => Ok((destination, call_guard, None)),
        Ok(StepResult::PushFrame {
            destination,
            call_guard,
            completion: CallCompletion::Constructor(this),
        }) => Ok((destination, call_guard, Some(this))),
        step => Err(step),
    }
}

/// The push of a frame the loop runs itself, with the destination, guard and completion it was pushed with.
#[cfg(feature = "native-execution")]
fn push_frame_step(
    destination: Register,
    call_guard: quench_runtime::stack::GuestCallGuard,
    constructed: Option<Value>,
) -> quench_runtime::vm::StepResult {
    quench_runtime::vm::StepResult::PushFrame {
        destination,
        call_guard,
        completion: constructed.map_or(
            quench_runtime::vm::CallCompletion::Value,
            quench_runtime::vm::CallCompletion::Constructor,
        ),
    }
}
