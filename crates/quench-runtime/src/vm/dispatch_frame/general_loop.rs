//! The general dispatch loop's state and the entry phases of its iterations: resuming, the
//! native and lane entries, parameter-initialization stops and unwinding.

use super::*;

/// The mutable state of one general loop run: what it executes, where, and what it carries
/// from one instruction to the next.
pub(super) struct GeneralLoop<'a> {
    /// The loop's entry program, borrowed for the whole run.
    pub(super) entry_program: &'a ResidualProgram,
    /// The callers suspended by in-loop frame pushes, innermost last.
    pub(super) pending_calls: &'a mut Vec<PendingGeneralCall>,
    /// The executing program and the residual keeping it alive.
    pub(super) executing: ExecutingProgram,
    /// The residual being executed: the entry program, or the one `executing` retains after a
    /// cross-program call or tail call. Re-derived (`adopt_executing`) only where that switch
    /// happens.
    pub(super) residual: *const ResidualProgram,
    /// The active frame.
    pub(super) frame: usize,
    /// The PC the active frame dispatches next.
    pub(super) pc: usize,
    pub(super) cursor: GeneralCodeCursor,
    /// The active frame's published PC. Frames are boxed, so the slot stays put while that
    /// frame is active; every frame change re-derives it.
    pub(super) published_pc: *mut usize,
    /// The completion a call the lane made returned from the frame it left in, taken once
    /// per lane exit (`LaneCompletion::Returned`) and returned at that instruction.
    pub(super) returned_in_lane: Option<Value>,
    /// A lane exit resumes at its record, which the general path executes, or raises there
    /// the error of the call the lane made, as after the loop's own lane run.
    pub(super) resumes_lane_exit: bool,
    /// The last step followed a lane run a due collection stopped, or a lane exit
    /// (`Vm::enters_in_lane`).
    pub(super) after_lane_exit: bool,
    /// The transition the entry frame's linked native body already made
    /// (`GeneralResume::Native`), consumed by the first iteration.
    #[cfg_attr(not(feature = "native-execution"), allow(dead_code))]
    pub(super) entered: Option<crate::vm::engine_types::JsNativeStep>,
    /// Whether the frames the loop enters may run the lane.
    pub(super) fast_lane: bool,
    pub(super) allow_inline_calls: bool,
    /// The PC at which a parameter-initialization run stops.
    pub(super) stop_pc: Option<usize>,
}

/// Where a phase of the general loop leaves its iteration.
pub(super) enum Flow {
    /// The iteration goes on to its next phase.
    Proceed,
    /// The iteration ends; the loop dispatches the active frame's next PC.
    Next,
    /// The loop ends with this outcome.
    Done(FrameOutcome),
}

/// What an iteration starts from.
struct IterationEntry {
    /// The step a linked native body already made, whose result the iteration completes.
    native_step: Option<crate::vm::engine_types::JsNativeStep>,
    /// The iteration resumes a lane exit at its record.
    resumed: bool,
    /// The step before followed a lane run a due collection stopped, or a lane exit.
    after_lane_exit: bool,
}

impl IterationEntry {
    /// Whether the iteration enters its PC afresh: neither at a lane exit's record nor past a
    /// native body's step.
    #[inline]
    fn fresh(&self) -> bool {
        !self.resumed && self.native_step.is_none()
    }
}

impl<'a> GeneralLoop<'a> {
    /// The residual being executed.
    #[inline]
    pub(super) fn residual(&self) -> &'a ResidualProgram {
        // SAFETY: `residual` points at `entry_program`, borrowed for the whole call, or at the
        // residual `executing` keeps alive until it is replaced, and it is re-derived at that
        // replacement.
        unsafe { &*self.residual }
    }

    /// Re-derives the executing residual after `executing` changed.
    #[inline]
    pub(super) fn adopt_executing(&mut self) {
        self.residual = self.executing.residual(self.entry_program);
    }

    /// Starts an iteration: takes the lane-exit facts and the step a native body already made.
    #[inline]
    fn begin_iteration(&mut self) -> IterationEntry {
        let after_lane_exit = std::mem::replace(&mut self.after_lane_exit, self.resumes_lane_exit);
        let resumed = std::mem::take(&mut self.resumes_lane_exit);
        // A supported native function still returns through the ordinary
        // Return instruction, preserving the dispatch loop's frame and
        // constructor unwind path. Guard misses leave pc at zero.
        #[cfg(feature = "native-execution")]
        let native_step = self.entered.take().inspect(|step| self.pc = step.next_pc);
        #[cfg(not(feature = "native-execution"))]
        let native_step = None;
        IterationEntry {
            native_step,
            resumed,
            after_lane_exit,
        }
    }
}

impl Vm {
    /// The program a general loop starts executing, the error a lane exit raises at its record,
    /// and the step a linked native body already made at the entry frame.
    #[allow(clippy::type_complexity)]
    pub(super) fn resumed_program(
        &self,
        frame: usize,
        resume: Option<GeneralResume>,
    ) -> (
        ExecutingProgram,
        Option<Option<JsError>>,
        Option<crate::vm::engine_types::JsNativeStep>,
    ) {
        let entry = ExecutingProgram {
            id: self.call_stack.frames[frame].program,
            retained: None,
        };
        match resume {
            Some(GeneralResume::Lane(LaneExit { executing, raised })) => {
                (executing, Some(raised), None)
            }
            #[cfg(feature = "native-execution")]
            Some(GeneralResume::Native(step)) => (entry, None, Some(step)),
            None => (entry, None, None),
        }
    }

    /// The guest-frame accounting of a Wasm entry. The initial Wasm activation is allocated
    /// before the dispatch loop and has no caller guard; accounting it here makes root and
    /// reentrant Wasm entries obey the same frame-payload limit as Wasm calls the loop pushes.
    pub(super) fn wasm_entry_frame_guard(
        &self,
        p: &ResidualProgram,
        frame: usize,
    ) -> Result<Option<crate::stack::GuestCallGuard>, JsError> {
        if p.kind != crate::bytecode::ProgramKind::Wasm {
            return Ok(None);
        }
        let function = p.function(self.call_stack.frames[frame].function as usize);
        let frame_storage_bytes = (usize::from(function.locals) + usize::from(function.registers))
            .saturating_mul(std::mem::size_of::<Value>());
        crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .map(Some)
            .map_err(|crate::stack::StackExhausted| Self::wasm_call_stack_exhausted())
    }

    /// Whether the frames a loop enters may run the lane. Parameter-initialization stops observe
    /// every PC, so they run the general path only. An execution-only build enters the lane for a
    /// program with a loaded AOT image, whose bodies are the only code it has
    /// (`Vm::may_run_in_lane`).
    fn frame_entry_lane<const STOPS: bool>(
        &self,
        entry_program: &ResidualProgram,
        program: ProgramId,
        stop_pc: Option<usize>,
    ) -> bool {
        !STOPS
            && stop_pc.is_none()
            && (Self::FRAME_ENTRY_LANE_RUNS
                || self
                    .program_state
                    .programs
                    .ahead_images(program, entry_program)
                    .is_some())
    }

    /// The state a general loop starts in at `frame`'s PC, executing `executing`.
    pub(super) fn general_loop_state<'a, const STOPS: bool>(
        &mut self,
        entry_program: &'a ResidualProgram,
        frame: usize,
        stop_pc: Option<usize>,
        allow_inline_calls: bool,
        pending_calls: &'a mut Vec<PendingGeneralCall>,
        executing: ExecutingProgram,
    ) -> GeneralLoop<'a> {
        let fast_lane = self.frame_entry_lane::<STOPS>(entry_program, executing.id, stop_pc);
        let residual: *const ResidualProgram = executing.residual(entry_program);
        let cursor = self.general_cursor(
            executing.id,
            executing.residual(entry_program),
            self.call_stack.frames[frame].function,
            fast_lane,
        );
        GeneralLoop {
            entry_program,
            pending_calls,
            executing,
            residual,
            frame,
            pc: self.call_stack.frames[frame].pc,
            cursor,
            published_pc: &mut self.call_stack.frames[frame].pc,
            returned_in_lane: None,
            resumes_lane_exit: false,
            after_lane_exit: false,
            entered: None,
            fast_lane,
            allow_inline_calls,
            stop_pc,
        }
    }

    /// Enters the loop's first frame: its register file, the handler of an initial error, and
    /// the error or record a lane exit resumes with.
    pub(super) fn begin_general_loop(
        &mut self,
        s: &mut GeneralLoop<'_>,
        initial_error: Option<JsError>,
        raised: Option<Option<JsError>>,
    ) -> Result<(), JsError> {
        self.call_stack.active_registers = self.call_stack.frames[s.frame].registers.as_mut_ptr();
        if let Some(error) = initial_error {
            let function = self.call_stack.frames[s.frame].function as usize;
            s.pc = self.exception_handler_target(
                s.entry_program,
                s.frame,
                function,
                s.pc.saturating_sub(1) as u32,
                error,
            )?;
        }
        match raised {
            Some(Some(error)) => self.raise_at_record(s, error),
            Some(None) => {
                s.resumes_lane_exit = true;
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// One iteration of the general loop: its entry phases, then the instruction's step.
    #[inline]
    pub(super) fn general_iteration<const STOPS: bool>(
        &mut self,
        s: &mut GeneralLoop<'_>,
    ) -> Result<Flow, JsError> {
        let p = s.residual();
        // Check the stable entry state. A native tail-call result may already
        // have replaced this frame; its old cursor still identifies the call
        // until the TailCall transition adopts the replacement.
        debug_assert_eq!(s.cursor.program, self.call_stack.frames[s.frame].program);
        debug_assert_eq!(s.cursor.function, self.call_stack.frames[s.frame].function);
        if let Err(error) = self.check_execution_interrupt() {
            return self.interrupted_general_loop(s, error);
        }
        let entry = s.begin_iteration();
        match self.enter_record::<STOPS>(s, p, &entry)? {
            Flow::Proceed => {}
            flow => return Ok(flow),
        }
        if let Some(outcome) =
            self.parameter_initialization_stop::<STOPS>(s, entry.native_step.as_ref())
        {
            return Ok(Flow::Done(outcome));
        }
        self.execute_instruction(s, entry.native_step)
    }

    /// The iteration's entry into its record: refuses one nothing may run, enters the JS tier
    /// at a frame entry, or runs the lane from it.
    #[inline]
    fn enter_record<const STOPS: bool>(
        &mut self,
        s: &mut GeneralLoop<'_>,
        p: &ResidualProgram,
        entry: &IterationEntry,
    ) -> Result<Flow, JsError> {
        if self.refuses_record::<STOPS>(s, p, entry) {
            return Err(self.native_execution_rejected(p, s.frame, s.pc));
        }
        if crate::vm::tier_policy::tiers_enter(STOPS)
            && entry.fresh()
            && s.pc == 0
            && let Some(return_pc) = self.js_tier_frame_entry(p, s.frame)
        {
            s.pc = return_pc;
            return Ok(Flow::Next);
        }
        if entry.fresh() && Self::enters_in_lane(s.cursor.lane, s.pc, entry.after_lane_exit) {
            return self.general_lane_run(s, p);
        }
        Ok(Flow::Proceed)
    }

    /// Whether nothing may run the iteration's record. An execution-only build runs a record
    /// only where the lane may run its program: a linked image's body takes the record, or the
    /// record it left steps and the lane takes the next one (`Vm::may_run_in_lane`). Without
    /// such an image nothing may run it.
    #[inline]
    fn refuses_record<const STOPS: bool>(
        &self,
        s: &GeneralLoop<'_>,
        p: &ResidualProgram,
        entry: &IterationEntry,
    ) -> bool {
        entry.native_step.is_none()
            && !self.may_run_in_lane(s.executing.id, p)
            && !(STOPS && s.stop_pc == Some(s.pc))
            && !(!entry.resumed && Self::enters_in_lane(s.cursor.lane, s.pc, entry.after_lane_exit))
    }

    /// Runs the active frame in the lane from the loop's PC, then follows the frame the lane
    /// left in: raising there the error of a call it made, or suspending at its own `await`.
    #[inline]
    fn general_lane_run(
        &mut self,
        s: &mut GeneralLoop<'_>,
        p: &ResidualProgram,
    ) -> Result<Flow, JsError> {
        s.pc = self.run_fast_lane(
            p,
            s.cursor.program,
            s.cursor.lane,
            &mut s.frame,
            s.pc,
            s.pending_calls,
            &mut s.executing,
            s.allow_inline_calls,
        );
        s.returned_in_lane = self.lanes.lane_completion.take_returned();
        crate::clock::note_lane_run();
        s.after_lane_exit = self.core.heap.should_collect();
        // The lane may leave in a frame of another program, its activations' calls
        // having set the loop's executing program aside as the loop's pushes do.
        s.adopt_executing();
        self.follow_lane_exit(s);
        // A call the lane made in place failed: it throws at its instruction, as the
        // general path's call would have.
        if let Some(error) = self.lanes.lane_completion.take_raised() {
            self.raise_at_record(s, error)?;
            return Ok(Flow::Next);
        }
        Ok(self.lane_await_stop(s).map_or(Flow::Proceed, Flow::Done))
    }

    /// A run that stopped at the `await` of the loop's own frame, whose `Await` step would end
    /// the loop with it, suspends it here where the awaited value's conversion observes
    /// nothing (`stop_awaits_in_lane`).
    #[inline]
    fn lane_await_stop(&mut self, s: &GeneralLoop<'_>) -> Option<FrameOutcome> {
        if !s.pending_calls.is_empty() {
            return None;
        }
        self.stop_awaits_in_lane(
            s.residual(),
            s.frame,
            Some(s.cursor.instruction(s.pc)),
            s.pc,
        )
    }

    /// Follows the activation a lane run left in: lane calls and returns can leave a different
    /// activation, or a new one in the same frame slot, whose view diagnostics observe and
    /// whose PC slot and register file the loop uses from here.
    #[inline]
    fn follow_lane_exit(&mut self, s: &mut GeneralLoop<'_>) {
        if self.call_stack.frames[s.frame].function != s.cursor.function
            || s.executing.id != s.cursor.program
        {
            s.cursor = self.frame_cursor(s);
        }
        s.published_pc = &mut self.call_stack.frames[s.frame].pc;
        self.call_stack.active_registers = self.call_stack.frames[s.frame].registers.as_mut_ptr();
    }

    /// The end of a parameter-initialization run at its stop PC, not past a native step that
    /// left there.
    #[inline]
    fn parameter_initialization_stop<const STOPS: bool>(
        &mut self,
        s: &GeneralLoop<'_>,
        native_step: Option<&crate::vm::engine_types::JsNativeStep>,
    ) -> Option<FrameOutcome> {
        if !(STOPS
            && s.stop_pc == Some(s.pc)
            && native_step.is_none_or(|step| step.instruction_pc == s.pc))
        {
            return None;
        }
        self.park_frame(s);
        Some(FrameOutcome::ParameterInitializationComplete)
    }

    /// Leaves the active frame at the loop's PC, as the PC it resumes at.
    #[inline]
    pub(super) fn park_frame(&mut self, s: &GeneralLoop<'_>) {
        self.call_stack.frames[s.frame].pc = s.pc;
        self.call_stack.frames[s.frame].pc_is_resume = true;
    }

    /// The cursor of the active frame's function in the executing program.
    #[inline]
    pub(super) fn frame_cursor(&self, s: &GeneralLoop<'_>) -> GeneralCodeCursor {
        self.general_cursor(
            s.executing.id,
            s.residual(),
            self.call_stack.frames[s.frame].function,
            s.fast_lane,
        )
    }

    /// Makes the active frame's code current: its PC, cursor, published PC slot and register
    /// file.
    #[inline]
    pub(super) fn enter_frame_code(&mut self, s: &mut GeneralLoop<'_>) {
        s.pc = self.call_stack.frames[s.frame].pc;
        s.cursor = self.frame_cursor(s);
        s.published_pc = &mut self.call_stack.frames[s.frame].pc;
        self.call_stack.active_registers = self.call_stack.frames[s.frame].registers.as_mut_ptr();
    }

    /// Throws `error` at the loop's PC, the record it resumes at, as a call made there would.
    fn raise_at_record(&mut self, s: &mut GeneralLoop<'_>, error: JsError) -> Result<(), JsError> {
        let throwing_pc = s.pc as u32;
        s.pc += 1;
        self.unwind_loop_at(s, throwing_pc, error)
    }

    /// An error thrown at `throwing_pc` of the running frame: the loop resumes at the handler
    /// `unwind_general_loop` finds, popping in-loop activations without one. The unwind names
    /// the loop's entry program: it names the program of each frame that executes no retained
    /// one, which the executing residual does not once a pending call of another program
    /// unwinds.
    pub(super) fn unwind_loop_at(
        &mut self,
        s: &mut GeneralLoop<'_>,
        throwing_pc: u32,
        error: JsError,
    ) -> Result<(), JsError> {
        let unwound = self.unwind_general_loop(
            s.entry_program,
            s.frame,
            s.pc,
            throwing_pc,
            error,
            s.pending_calls,
            &mut s.cursor,
            &mut s.executing,
            s.fast_lane,
        );
        s.adopt_executing();
        (s.frame, s.pc) = unwound?;
        s.published_pc = &mut self.call_stack.frames[s.frame].pc;
        Ok(())
    }

    /// Ends the loop on a host termination: it unwinds every in-loop activation, which no
    /// guest handler can catch.
    #[cold]
    #[inline(never)]
    fn interrupted_general_loop(
        &mut self,
        s: &mut GeneralLoop<'_>,
        error: JsError,
    ) -> Result<Flow, JsError> {
        self.unwind_general_loop(
            s.entry_program,
            s.frame,
            s.pc,
            s.pc as u32,
            error,
            s.pending_calls,
            &mut s.cursor,
            &mut s.executing,
            s.fast_lane,
        )
        .map(|_| unreachable!("host termination cannot select a guest handler"))
    }
}
