//! Interpreter frames: lane exit frames.

use super::*;

impl Vm {
    /// The lane view a call of function `id` of the active program `p` enters at its first
    /// instruction from a native (a promise job, a host callback), as a lane call of it would
    /// activate it (`Vm::resolve_script_call_target`): derived once its deferred runs complete
    /// (`ProgramStore::call_may_derive_in_lane`); null where the general loop runs it.
    pub(in crate::vm) fn entered_lane_view(
        &self,
        p: &ResidualProgram,
        id: u32,
    ) -> *const crate::vm::engine_types::LaneView {
        let program = self.active.program;
        let runs_in_lane =
            Self::FRAME_ENTRY_LANE_RUNS || self.programs.ahead_images(program, p).is_some();
        if !runs_in_lane
            || !self.call.coroutines.active.is_empty()
            || p.kind == crate::bytecode::ProgramKind::Wasm
            || !self.admits_in_lane(program, p)
            || !self
                .programs
                .call_may_derive_in_lane(program, id, false, false)
        {
            return std::ptr::null();
        }
        self.view_any_in_lane(program, id)
            .unwrap_or(std::ptr::null())
    }

    pub fn run_frame_general(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
    ) -> Result<FrameOutcome, JsError> {
        self.run_frame_general_until::<false>(p, frame, None, None, None)
    }

    /// Runs the general loop. `STOPS` monomorphizes the parameter-initialization variant, the
    /// only caller with a `stop_pc`, so ordinary dispatch carries no per-instruction stop test.
    pub(in crate::vm) fn run_frame_general_until<const STOPS: bool>(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        stop_pc: Option<usize>,
        initial_error: Option<JsError>,
        resume: Option<GeneralResume>,
    ) -> Result<FrameOutcome, JsError> {
        debug_assert!(STOPS || stop_pc.is_none());
        let frame_program = self.frames[frame].program;
        let allow_inline_calls = stop_pc.is_none() && initial_error.is_none();
        self.run_in_program_scope(frame_program, |vm, pending_calls| {
            if STOPS {
                vm.run_general_loop::<true>(
                    p,
                    frame,
                    stop_pc,
                    initial_error,
                    allow_inline_calls,
                    pending_calls,
                    resume,
                )
            } else {
                vm.run_general_loop_without_stop(
                    p,
                    frame,
                    initial_error,
                    allow_inline_calls,
                    pending_calls,
                    resume,
                )
            }
        })
    }

    /// Runs a coroutine frame with previously restored pending caller frames and an optional
    /// tail/direct return value from resuming a yielding call.
    pub(in crate::vm) fn run_coroutine_loop(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        restored_pending: Vec<PendingGeneralCall>,
        initial_return: Option<Value>,
    ) -> Result<FrameOutcome, JsError> {
        let frame_program = self.frames[frame].program;
        self.run_in_program_scope(frame_program, |vm, pending_calls| {
            pending_calls.extend(restored_pending);
            vm.run_coroutine_general_loop(entry_program, frame, pending_calls, initial_return)
        })
    }

    /// Runs `body` with `program` active and a pooled pending-call stack, then restores the caller's
    /// program, realm global and register file (a nested loop leaves the caller's register file active
    /// again) and returns the pending-call stack to the pool.
    fn run_in_program_scope(
        &mut self,
        program: crate::vm::ProgramId,
        body: impl FnOnce(&mut Self, &mut Vec<PendingGeneralCall>) -> Result<FrameOutcome, JsError>,
    ) -> Result<FrameOutcome, JsError> {
        let previous_program = self.replace_active_program(program);
        let previous_global = self.realm.globals;
        let caller_registers = self.active.registers;
        let mut pending_calls = self.reuse.call_stacks.pop().unwrap_or_default();
        let outcome = body(self, &mut pending_calls);
        pending_calls.clear();
        self.reuse.call_stacks.push(pending_calls);
        self.active.registers = caller_registers;
        self.restore_active_program(previous_program);
        self.switch_realm_global(previous_global);
        outcome
    }

    /// Finish the frames a lane run left at frame `frame`'s PC (`LaneStop`), the calls pending
    /// above the loop's entry frame in `pending_calls`: the general loop runs from there as it
    /// runs after its own lane run, until the entry frame returns.
    pub fn run_frames_after_lane_exit(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        pending_calls: &mut Vec<PendingGeneralCall>,
        exit: LaneStop,
    ) -> Result<FrameOutcome, JsError> {
        let previous_global = self.realm.globals;
        let caller_registers = self.active.registers;
        let outcome = self.run_general_loop_without_stop(
            entry_program,
            frame,
            None,
            true,
            pending_calls,
            Some(GeneralResume::Lane(exit)),
        );
        self.active.registers = caller_registers;
        self.switch_realm_global(previous_global);
        outcome
    }

    /// Whether the general loop enters `view` at `pc`: where a lane run pays, or at the first instruction of
    /// the callee a due collection's lane stop left to it (`after_lane_exit`), as a native's call would.
    pub(super) fn enters_in_lane(
        view: *const crate::vm::engine_types::LaneView,
        pc: usize,
        after_lane_exit: bool,
    ) -> bool {
        // SAFETY: `view` is the lane view the general loop enters, live for the entry.
        unsafe {
            Self::runs_in_lane(view, pc)
                || after_lane_exit && pc == 0 && Self::runs_call_in_lane(view)
        }
    }

    /// Runs frame `frame` from `pc` in the lane of `cursor`'s view, which runs that
    /// instruction. The frame's own return, a generator's plain `yield` and an async
    /// function's observation-free `await` the lane stops at become the frame's outcome as
    /// the general loop's steps make them; any other stop (another instruction, a pending
    /// call, a raised error, another frame or program) resumes the general loop where the
    /// lane left (`run_frames_after_lane_exit`).
    pub(in crate::vm) fn run_frame_from_lane(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        cursor: &GeneralCodeCursor,
        pc: usize,
    ) -> Result<FrameOutcome, JsError> {
        self.run_in_program_scope(cursor.program, |vm, pending_calls| {
            vm.run_lane_frame(p, frame, cursor, pc, pending_calls)
        })
    }

    /// Runs the lane of `cursor`'s function from `pc` in `frame`, with its pending calls in `pending_calls`,
    /// then returns the outcome of the frame (`run_frame_from_lane`, which sets up the program).
    fn run_lane_frame(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        cursor: &GeneralCodeCursor,
        pc: usize,
        pending_calls: &mut Vec<PendingGeneralCall>,
    ) -> Result<FrameOutcome, JsError> {
        let _stack = self.enter_stack()?;
        // As the loop checks before each step; a termination selects no guest handler.
        self.check_execution_interrupt()?;
        self.active.registers = self.frames[frame].registers.as_mut_ptr();
        let mut executing = ExecutingProgram {
            id: cursor.program,
            retained: None,
        };
        let mut running = frame;
        // SAFETY: the cursor's lane view outlives the lane run (`run_fast_lane`).
        let pc = unsafe {
            self.run_fast_lane(
                p,
                cursor.program,
                cursor.lane,
                &mut running,
                pc,
                pending_calls,
                &mut executing,
                true,
            )
        };
        self.publish_placements();
        self.finish_lane_run(p, frame, cursor, pc, running, executing, pending_calls)
    }

    /// The outcome of the lane run that stopped at `pc` in frame `running`, with `executing` the program it
    /// ran in: the stop's own outcome where the general loop's step there would end the run, with the frame
    /// `frame` the only one run and no call pending (`stop_outcome_in_lane`), else the general loop finishes
    /// the frames the lane left.
    fn finish_lane_run(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        cursor: &GeneralCodeCursor,
        pc: usize,
        running: usize,
        executing: ExecutingProgram,
        pending_calls: &mut Vec<PendingGeneralCall>,
    ) -> Result<FrameOutcome, JsError> {
        let body = p.function(cursor.function as usize);
        let stops_here = running == frame
            && pending_calls.is_empty()
            && executing.id == cursor.program
            && !self.lane.completion.is_raised()
            && pc < body.code.len();
        if stops_here
            && let Some(outcome) = self.stop_outcome_in_lane(
                p,
                frame,
                cursor.instruction(pc),
                pc,
                body.kind.is_async(),
            )
        {
            return Ok(outcome);
        }
        self.frames[running].pc = pc;
        let raised = self.lane.completion.take_raised();
        self.run_frames_after_lane_exit(p, running, pending_calls, LaneStop { executing, raised })
    }

    /// The outcome of frame `frame`, whose lane run stopped in it at `instruction` at `pc`
    /// with no call pending, where the general loop's step there would end its run: the
    /// frame's return, or the completion a call it made returned from it (`Vm::returned_in_lane`),
    /// a generator's plain `yield`, or an async function's observation-free `await`
    /// (`stop_awaits_in_lane`). `None` leaves the instruction to the general loop.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn stop_outcome_in_lane(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        instruction: WideInstruction,
        pc: usize,
        asynchronous: bool,
    ) -> Option<FrameOutcome> {
        let returned = match self.lane.completion.take_returned() {
            Some(value) => Some(value),
            None => crate::staged::meaning_facts::returned_register(
                crate::staged::Operation::<u64, ()>::of(instruction).as_ref(),
            )
            .map(|source| self.read(frame, source)),
        };
        if let Some(value) = returned {
            self.frames[frame].pc = pc;
            self.frames[frame].pc_is_resume = true;
            return Some(FrameOutcome::Complete(value));
        }
        let Some((source, destination)) = crate::staged::meaning_facts::yield_parts(
            crate::staged::meaning::performed(instruction).as_ref(),
        ) else {
            return asynchronous
                .then(|| self.stop_awaits_in_lane(p, frame, Some(instruction), pc))
                .flatten();
        };
        self.yield_outcome_in_lane(p, frame, source, destination, pc, asynchronous)
    }

    /// The suspension of frame `frame`, whose lane run stopped at its plain `yield` at `pc`, reading the yielded
    /// value from `source` into `destination`: the value, which an async generator's `yield` resolves to a promise.
    /// Where that resolution would run guest code, `None` leaves the stop to the general loop.
    fn yield_outcome_in_lane(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        source: crate::bytecode::Register,
        destination: crate::bytecode::Register,
        pc: usize,
        asynchronous: bool,
    ) -> Option<FrameOutcome> {
        let value = self.read(frame, source);
        // An async generator's `yield` resolves a promise for the value, as the general step
        // does (`promise_for_value`), where that observes nothing.
        let value = if asynchronous {
            self.intrinsic_promise_resolve(p, value)?
        } else {
            value
        };
        self.frames[frame].pc = pc + 1;
        self.frames[frame].pc_is_resume = true;
        Some(FrameOutcome::Suspend(
            Suspended::Yield {
                value,
                destination,
                delegated_result: None,
            },
            None,
        ))
    }

    /// The suspension of an async frame `frame` whose lane run stopped at its `Await` record
    /// `instruction` at `pc`, made as the general loop's `Await` makes it, where the awaited
    /// value's conversion observes nothing: a non-object as it is, or an object
    /// `intrinsic_promise_resolve` converts without running guest code. `None` leaves any other
    /// stop, or a conversion that could throw into the frame's handlers, to the general loop.
    pub(in crate::vm) fn stop_awaits_in_lane(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        instruction: Option<WideInstruction>,
        pc: usize,
    ) -> Option<FrameOutcome> {
        let instruction = instruction?;
        let awaited = crate::staged::meaning_facts::awaited_register(
            crate::staged::meaning::performed(instruction).as_ref(),
        )?;
        self.await_value_in_lane(p, frame, awaited, instruction.result_register(), pc)
            .map(|value| {
                FrameOutcome::Suspend(
                    Suspended::Await {
                        value,
                        destination: instruction.result_register(),
                    },
                    None,
                )
            })
    }

    /// `stop_awaits_in_lane` of the `Await` at `pc` that reads register `awaited` and resumes into
    /// `destination`: the value the suspension awaits, with the frame set to resume after it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn await_value_in_lane(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        awaited: Register,
        destination: Register,
        pc: usize,
    ) -> Option<Value> {
        let _ = destination;
        let awaited = self.read(frame, awaited);
        let value = if self.is_object_like(awaited) {
            self.intrinsic_promise_resolve(p, awaited)?
        } else {
            awaited
        };
        self.frames[frame].pc = pc + 1;
        self.frames[frame].pc_is_resume = true;
        Some(value)
    }
}
