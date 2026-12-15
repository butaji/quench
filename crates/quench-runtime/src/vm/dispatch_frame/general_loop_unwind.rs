//! Interpreter frames: general loop unwind.

use super::*;
use std::ops::ControlFlow;

impl Vm {
    /// Share the ordinary loop across direct entry and lane exits. Parameter initialization
    /// retains its separately specialized stopping loop.
    #[inline(never)]
    pub(super) fn run_general_loop_without_stop(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        initial_error: Option<JsError>,
        allow_inline_calls: bool,
        pending_calls: &mut Vec<PendingGeneralCall>,
        resume: Option<GeneralResume>,
    ) -> Result<FrameOutcome, JsError> {
        self.run_general_loop::<false>(
            entry_program,
            frame,
            None,
            initial_error,
            allow_inline_calls,
            pending_calls,
            resume,
        )
    }

    /// The error for a Wasm call whose stack-frame storage exceeds the guest stack limit.
    #[cold]
    #[inline(never)]
    pub(super) fn wasm_call_stack_exhausted() -> JsError {
        JsError::wasm_trap_error(crate::WasmTrap::CallStackExhausted)
    }

    /// Records a rejected native execution and builds the error for guest code at `pc` that native tiers may not run.
    /// Cold: the message is formatted only on this refusal path.
    #[cold]
    #[inline(never)]
    pub(super) fn native_execution_rejected(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        pc: usize,
    ) -> JsError {
        self.record_native_execution_rejection();
        JsError::validation(format!(
            "native guest code required: {} function {} at {}",
            p.source_name, self.frames[frame].function, pc,
        ))
    }

    /// Records a rejected native execution and builds the error for a dispatch step that needs
    /// the interpreter in a build without dynamic execution.
    #[cold]
    #[inline(never)]
    pub(super) fn interpreter_unavailable(&mut self) -> JsError {
        self.record_native_execution_rejection();
        JsError::validation(
            "native guest code required: interpreter dispatch is unavailable".into(),
        )
    }

    /// The error for a callee whose residual program the VM no longer holds.
    #[cold]
    #[inline(never)]
    pub(super) fn missing_callee_program() -> JsError {
        JsError::validation("missing callee program".into())
    }

    /// The error for a tail call whose residual program the VM no longer holds.
    #[cold]
    #[inline(never)]
    pub(super) fn missing_tail_call_program() -> JsError {
        JsError::validation("missing tail-call program".into())
    }

    /// Finds the handler for `error` thrown at `throwing_pc`, popping in-loop activations
    /// that have none; returns the frame and PC to resume at, or the error no frame handles.
    /// Out of line and cold, so the dispatch loop keeps registers for its hot paths.
    #[cold]
    #[inline(never)]
    pub(super) fn unwind_general_loop(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        pc: usize,
        throwing_pc: u32,
        error: JsError,
        pending_calls: &mut Vec<PendingGeneralCall>,
        cursor: &mut GeneralCodeCursor,
        executing: &mut ExecutingProgram,
        fast_lane: bool,
    ) -> Result<(usize, usize), JsError> {
        if error.is_coroutine_yield() {
            return Err(self.capture_coroutine_yield(
                entry_program, frame, pc, throwing_pc, pending_calls, executing, error,
            ));
        }
        self.unwind_error_loop(
            entry_program, (frame, pc, throwing_pc, error), pending_calls, cursor, executing, fast_lane,
        )
    }

    fn unwind_error_loop(
        &mut self,
        entry_program: &ResidualProgram,
        mut state: (usize, usize, u32, JsError),
        pending_calls: &mut Vec<PendingGeneralCall>,
        cursor: &mut GeneralCodeCursor,
        executing: &mut ExecutingProgram,
        fast_lane: bool,
    ) -> Result<(usize, usize), JsError> {
        loop {
            match self.unwind_step(entry_program, pending_calls, cursor, executing, fast_lane, state)? {
                ControlFlow::Break(resumed) => return Ok(resumed),
                ControlFlow::Continue(next) => state = next,
            }
        }
    }

    /// One step of `unwind_general_loop` for the error `error` thrown at `throwing_pc` in frame `frame`
    /// (resuming at `pc`): the handler's frame and target, or the abandoned frame's unwinding
    /// (`unwind_unhandled_frame`).
    fn unwind_step(
        &mut self,
        entry_program: &ResidualProgram,
        pending_calls: &mut Vec<PendingGeneralCall>,
        cursor: &mut GeneralCodeCursor,
        executing: &mut ExecutingProgram,
        fast_lane: bool,
        (frame, pc, throwing_pc, error): (usize, usize, u32, JsError),
    ) -> Result<ControlFlow<(usize, usize), (usize, usize, u32, JsError)>, JsError> {
        // The clone keeps the residual alive for the step, past any switch of `executing`.
        let retained = executing.retained.clone();
        let p = retained.as_deref().unwrap_or(entry_program);
        let unhandled = match self.exception_handler_target(
            p,
            frame,
            self.frames[frame].function as usize,
            throwing_pc,
            error,
        ) {
            Ok(target) => return Ok(ControlFlow::Break((frame, target))),
            Err(unhandled) => unhandled,
        };
        self.frames[frame].pc = pc;
        self.frames[frame].pc_is_resume = true;
        self.unwind_unhandled_frame(
            entry_program,
            frame,
            pending_calls,
            unhandled,
            executing,
            cursor,
            fast_lane,
        )
    }

    /// Abandons the frame `frame` that `unhandled` escaped, with its pending call: its caller resumes as the
    /// call records it, and the abandoned call's completion settles. `Break` where the settled promise lets the
    /// caller resume at `(frame, pc)`; `Continue` gives the caller's frame, throwing pc and the error to unwind on.
    #[allow(clippy::too_many_arguments)]
    fn unwind_unhandled_frame(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        pending_calls: &mut Vec<PendingGeneralCall>,
        unhandled: JsError,
        executing: &mut ExecutingProgram,
        cursor: &mut GeneralCodeCursor,
        fast_lane: bool,
    ) -> Result<ControlFlow<(usize, usize), (usize, usize, u32, JsError)>, JsError> {
        let (callee, mut pending, unhandled) =
            Self::pop_abandoned_call(pending_calls, frame, unhandled)?;
        let error = self.abandon_failed_frame(callee, unhandled);
        let (frame, pc, throwing_pc) =
            self.resume_abandoned_caller(entry_program, &mut pending, executing, cursor, fast_lane);
        // An async callee's or in-place request's abrupt completion settles its
        // promise, which the call yields; the caller resumes after the call.
        Ok(
            match self.settle_abandoned_pending(
                entry_program,
                executing,
                frame,
                pending.destination,
                &mut pending.completion,
                error,
            ) {
                Ok(()) => ControlFlow::Break((frame, pc)),
                Err(next) => ControlFlow::Continue((frame, pc, throwing_pc, next)),
            },
        )
    }

    /// The pending call that the frame `frame` returns to, popped: `Err(unhandled)` when there is none.
    fn pop_abandoned_call(
        pending_calls: &mut Vec<PendingGeneralCall>,
        frame: usize,
        unhandled: JsError,
    ) -> Result<(FrameHandle<Live>, CallRecord, JsError), JsError> {
        let Some(popped) = pending_calls.pop() else {
            return Err(unhandled);
        };
        let (callee, pending) = popped.split();
        debug_assert_eq!(frame, callee.index());
        Ok((callee, pending, unhandled))
    }

    /// Pops and pools the frame that `unhandled` escaped, deactivated with that error, which it returns.
    fn abandon_failed_frame(&mut self, callee: FrameHandle<Live>, unhandled: JsError) -> JsError {
        callee.retire();
        let result = Err(unhandled);
        let mut failed_frame = self.frames.pop().unwrap();
        self.deactivate_frame(&mut failed_frame, &result);
        self.pool_frame(failed_frame);
        match result {
            Err(error) => error,
            Ok(_) => unreachable!(),
        }
    }

    /// Resumes the caller of an abandoned frame: its frame, its resume pc, and the pc of the call it made.
    /// The abandoned call's guard is released.
    fn resume_abandoned_caller(
        &mut self,
        entry_program: &ResidualProgram,
        pending: &mut CallRecord,
        executing: &mut ExecutingProgram,
        cursor: &mut GeneralCodeCursor,
        fast_lane: bool,
    ) -> (usize, usize, u32) {
        let frame = pending.caller;
        let pc = self.frames[frame].pc;
        self.restore_caller_program(entry_program, frame, pending, executing, cursor, fast_lane);
        self.active.registers = self.frames[frame].registers.as_mut_ptr();
        drop(pending.call_guard.take());
        (frame, pc, pending.call_pc)
    }

    /// Restores the caller of an abandoned frame as its pending call records it: the program the caller
    /// runs in, and its cursor (a cold caller's cursor is rebuilt from its function).
    fn restore_caller_program(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        pending: &mut CallRecord,
        executing: &mut ExecutingProgram,
        cursor: &mut GeneralCodeCursor,
        fast_lane: bool,
    ) {
        if let Some(saved) = pending.caller_program.take() {
            executing.id = saved.id;
            executing.retained = saved.retained;
            self.set_active_program(saved.id);
        } else if self.frames[frame].program != executing.id {
            let caller_program = self.frames[frame].program;
            executing.id = caller_program;
            executing.retained = self.programs.get(caller_program);
            self.set_active_program(caller_program);
        }
        *cursor = pending.caller_cursor.take().unwrap_or_else(|| {
            self.general_cursor(
                executing.id,
                executing.residual(entry_program),
                self.frames[frame].function,
                fast_lane,
            )
        });
    }

    /// Abandons the generator and array steps an abandoned call's completion still holds.
    fn abandon_pending_completion(&mut self, completion: &mut CallCompletion) {
        // A generator whose activation became a frame finishes with its throw.
        if let Some(resume) = completion.take_generator() {
            self.abandon_materialized_generator_step(resume);
        }
        if let Some(step) = completion.take_array_step() {
            self.abandon_array_step(*step);
        }
    }

    /// Settles an abandoned call's `error` through its completion: a trap leaving an exported function
    /// becomes a `RuntimeError` in JavaScript, and an async completion settles its promise. `Ok` when the
    /// promise took the completion, else the error to propagate.
    fn settle_abandoned_pending(
        &mut self,
        entry_program: &ResidualProgram,
        executing: &ExecutingProgram,
        frame: usize,
        destination: Register,
        completion: &mut CallCompletion,
        error: JsError,
    ) -> Result<(), JsError> {
        self.abandon_pending_completion(completion);
        // A trap leaving an exported function's frame reaches its JavaScript
        // caller as a `RuntimeError`, as the native call's (`call_wasm_exported_function`).
        let error = if matches!(completion, CallCompletion::WasmExport(_)) {
            self.trap_raised_in_javascript(executing.residual(entry_program), error)
        } else {
            error
        };
        self.settle_abandoned_call(
            executing.residual(entry_program),
            (frame, destination),
            completion,
            error,
        )
    }

    pub(super) fn exception_handler_target(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
        function: usize,
        throwing_pc: u32,
        error: JsError,
    ) -> Result<usize, JsError> {
        if error.is_execution_terminated() {
            return Err(error);
        }
        let error = self.name_non_callable_callee(program, frame, function, throwing_pc, error);
        let wasm = program.kind == crate::bytecode::ProgramKind::Wasm;
        // Wasm catches Wasm exceptions and JavaScript ones (`catch_all`, or
        // `WebAssembly.JSTag`), never a trap or a link failure.
        if wasm && error.wasm_exception().is_none() && !error.is_javascript_exception() {
            return Err(error);
        }
        let handler = program.function(function).handler_at(throwing_pc);
        let Some(handler) = handler else {
            let mut error = error;
            error.capture_source_location(program, function as u32, throwing_pc);
            return Err(error);
        };
        let home = super::super::handler_entry::HandlerHome::Frame(frame);
        self.unwind_handler_scopes(home, handler);
        if let Some(slot) = handler.slot {
            let value = self.thrown_value_for(program, error);
            self.bind_thrown_value(program, home, slot, value)?;
        }
        Ok(handler.target as usize)
    }

    /// The `with` objects of the scopes on `env`'s chain, outermost scope first. Only reached once a
    /// `with` statement has been entered (`captured_with_objects_for_function`), and a `with` scope is
    /// rare, so the walk and its copies stay off the hot path.
    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn captured_with_objects(&self, mut env: Value) -> Vec<Value> {
        let mut layers = Vec::new();
        while let Some(crate::heap::EnvironmentRecord { parent, scope, .. }) =
            self.heap.environment(env)
        {
            let with_objects = self.heap.scope_view(*scope).with_objects();
            if !with_objects.is_empty() {
                layers.push(with_objects.to_vec());
            }
            env = *parent;
            if env.is_null() {
                break;
            }
        }
        layers.reverse();
        layers.into_iter().flatten().collect()
    }

    /// The `with` objects an activation inherits from `env`, or `None` where it inherits no `with`
    /// scope, so the common activation builds no list.
    #[inline(always)]
    pub(in crate::vm) fn captured_with_objects_for_function(
        &self,
        env: Value,
        inherited_with_scope: bool,
        program_kind: crate::bytecode::ProgramKind,
    ) -> Option<Vec<Value>> {
        if !self.scope.with_entered
            || !inherited_with_scope && program_kind != crate::bytecode::ProgramKind::Eval
        {
            return None;
        }
        Some(self.captured_with_objects(env))
    }

    /// The contiguous argument registers of a call window.
    #[inline(always)]
    pub(in crate::vm) fn register_window(
        &self,
        f: usize,
        window: crate::bytecode::RegisterWindow,
    ) -> &[Value] {
        debug_assert!(std::ptr::eq(
            self.active.registers,
            self.frames[f].registers.as_ptr()
        ));
        debug_assert!(
            usize::from(window.base) + usize::from(window.count) <= self.frames[f].registers.len()
        );
        // SAFETY: as for `read`: the window lies in frame `f`'s register file, which
        // `active_registers` names.
        unsafe {
            std::slice::from_raw_parts(
                self.active.registers.add(usize::from(window.base)),
                usize::from(window.count),
            )
        }
    }

    /// An operand's value when reading it can run no guest code and cannot throw: a register
    /// or a constant. Field and local operands go through `resolve_operand`.
    #[inline(always)]
    pub(super) fn inert_operand(
        &self,
        frame: usize,
        operand: crate::bytecode::Operand,
    ) -> Option<Value> {
        match operand.decode() {
            Some(crate::bytecode::OperandRef::Register(register)) => {
                Some(self.read(frame, register))
            }
            Some(crate::bytecode::OperandRef::Constant(index)) => {
                self.active_constant(usize::from(index))
            }
            _ => None,
        }
    }

    #[inline(always)]
    pub fn read(&self, f: usize, r: u16) -> Value {
        debug_assert!(std::ptr::eq(
            self.active.registers,
            self.frames[f].registers.as_ptr()
        ));
        debug_assert!(usize::from(r) < self.frames[f].registers.len());
        // SAFETY: register access happens only while dispatching frame `f`, whose register file
        // `active_registers` names (see `run_general_loop`); compiler-issued registers are below
        // the verified register count the file was sized to.
        unsafe { *self.active.registers.add(usize::from(r)) }
    }

    #[inline(always)]
    pub fn write(&mut self, f: usize, r: u16, v: Value) {
        debug_assert!(std::ptr::eq(
            self.active.registers,
            self.frames[f].registers.as_ptr()
        ));
        debug_assert!(usize::from(r) < self.frames[f].registers.len());
        // SAFETY: same active-frame invariant as `read`; mutation stays here.
        unsafe { *self.active.registers.add(usize::from(r)) = v };
    }

    #[inline(always)]
    /// Reads a local whose slot was checked by residual validation.
    ///
    /// # Safety
    /// `frame` must identify an active frame, and `slot` must be less than the
    /// active function's local count. Frame initialization sizes locals to that
    /// count.
    pub unsafe fn read_validated_local(&self, frame: usize, slot: usize) -> Value {
        // SAFETY: the caller establishes that the frame is active and validation
        // established `slot < Function.locals`; invocation setup sizes this frame
        // to that function's local count.
        unsafe { *self.frames.get_unchecked(frame).locals.get_unchecked(slot) }
    }

    #[inline(always)]
    /// Writes a local whose slot was checked by residual validation.
    ///
    /// # Safety
    /// As `read_validated_local`.
    pub(in crate::vm) unsafe fn write_validated_local(
        &mut self,
        frame: usize,
        slot: usize,
        value: Value,
    ) {
        // SAFETY: as `read_validated_local`.
        unsafe {
            *self
                .frames
                .get_unchecked_mut(frame)
                .locals
                .get_unchecked_mut(slot) = value;
        }
    }
}
