//! The general loop's step completions: returns through in-loop callers, frame pushes,
//! recovered frames, tail calls and suspensions.

use super::*;
use crate::vm::generator::MaterializedStop;

/// Takes the value a completion step settled to, or records its error as the call's, thrown
/// at `call_pc`.
fn settle_into(
    settled: Result<Value, JsError>,
    value: &mut Value,
    call_pc: u32,
    error: &mut Option<(u32, JsError)>,
) {
    match settled {
        Ok(settled) => *value = settled,
        Err(failure) => *error = Some((call_pc, failure)),
    }
}

impl Vm {
    /// Goes on from the step result of `ins` at `instruction_pc`.
    #[inline]
    pub(super) fn complete_step(
        &mut self,
        s: &mut GeneralLoop<'_>,
        ins: WideInstruction,
        instruction_pc: usize,
        step: Result<StepResult, JsError>,
    ) -> Result<Flow, JsError> {
        // The frame a generator's activation became yields (or an in-place request's awaits)
        // to its caller, as its return completes the call (`materialized_stop`).
        let (step, yielded) = self.materialized_stop(s.pending_calls.last(), s.frame, s.pc, step);
        match step {
            Ok(StepResult::Return(value)) => self.return_through_pending_calls(s, value, yielded),
            Ok(StepResult::Continue) => Ok(Flow::Proceed),
            Ok(StepResult::PushFrame {
                destination,
                call_guard,
                completion,
            }) => {
                let call = PendingGeneralCall {
                    callee: self.innermost_live(),
                    record: CallRecord {
                        caller: s.frame,
                        caller_cursor: Some(s.cursor),
                        call_pc: instruction_pc as u32,
                        destination,
                        completion,
                        returns: ins.returns_from_frame(),
                        call_guard: Some(call_guard),
                        caller_program: None,
                    },
                };
                self.enter_pushed_callee(s, call)
            }
            Ok(StepResult::ResumeFrames(recovered)) => self.adopt_recovered_calls(s, *recovered),
            Ok(StepResult::TailCall) => self.adopt_tail_call(s),
            Ok(StepResult::Suspend(suspended)) => self.suspend_step(s, suspended),
            Err(error) => self
                .unwind_loop_at(s, instruction_pc as u32, error)
                .map(|()| Flow::Proceed),
        }
    }

    /// A suspension point of the active frame: an `await` suspends into an in-place caller or
    /// ends the loop (`suspend_await`); a `yield` ends the loop.
    #[inline]
    fn suspend_step(
        &mut self,
        s: &mut GeneralLoop<'_>,
        suspended: Suspended,
    ) -> Result<Flow, JsError> {
        match suspended {
            Suspended::Await { value, destination } => self.suspend_await(s, value, destination),
            yielded @ Suspended::Yield { .. } => {
                debug_assert!(s.pending_calls.is_empty());
                self.park_at_loop_pc(s);
                Ok(Flow::Done(FrameOutcome::Suspend(yielded, None)))
            }
        }
    }

    /// Returns `value` from the active frame through the in-loop callers that fall into a
    /// return of their callee's completion, storing it in the first that does not; with no
    /// in-loop caller left, the loop completes with it.
    #[inline]
    pub(super) fn return_through_pending_calls(
        &mut self,
        s: &mut GeneralLoop<'_>,
        mut value: Value,
        mut yielded: Option<MaterializedStop>,
    ) -> Result<Flow, JsError> {
        self.note_interpreted_completion(s.frame);
        while let Some(popped) = s.pending_calls.pop() {
            let (callee, mut pending) = popped.split();
            let (returned, settle_error) =
                self.return_into_caller(s, callee, &mut pending, value, &mut yielded);
            value = returned;
            drop(pending.call_guard);
            if let Some((call_pc, error)) = settle_error {
                self.unwind_loop_at(s, call_pc, error)?;
                return Ok(Flow::Proceed);
            }
            if !pending.returns {
                self.write(s.frame, pending.destination, value);
                return Ok(Flow::Proceed);
            }
        }
        self.park_at_loop_pc(s);
        Ok(Flow::Done(FrameOutcome::Complete(value)))
    }

    /// Records the JS-JIT interpreter time of the returning frame's activation, where it was
    /// timed.
    #[inline]
    fn note_interpreted_completion(&mut self, frame: usize) {
        let completed = &mut self.frames[frame];
        let Some(started) = completed.js_jit_interpreter_started.take() else {
            return;
        };
        let (program, function) = (completed.program, completed.function);
        let elapsed_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.programs
            .record_js_jit_interpreter_completion(program, function, elapsed_ns);
    }

    /// Retires the active frame into `pending`'s caller and makes the caller active: the
    /// call's value, and the error its settlement raised at the call.
    fn return_into_caller(
        &mut self,
        s: &mut GeneralLoop<'_>,
        callee: FrameHandle<Live>,
        pending: &mut CallRecord,
        value: Value,
        yielded: &mut Option<MaterializedStop>,
    ) -> (Value, Option<(u32, JsError)>) {
        let (value, request_error, derived_this) =
            self.retire_callee_frame(s, callee, pending, value, yielded);
        self.return_to_caller_frame(s, pending);
        let (value, settle_error) =
            self.settle_returned_value(s, pending, value, request_error, derived_this);
        self.resume_caller_code(s, pending.caller_cursor);
        (value, settle_error)
    }

    /// Pops the completed callee frame: the value its request or generator step settled to,
    /// the error an async request's settlement raised, and a derived constructor's `this`.
    fn retire_callee_frame(
        &mut self,
        s: &GeneralLoop<'_>,
        callee: FrameHandle<Live>,
        pending: &mut CallRecord,
        value: Value,
        yielded: &mut Option<MaterializedStop>,
    ) -> (Value, Option<(u32, JsError)>, Option<Value>) {
        debug_assert_eq!(s.frame, callee.index());
        let completed_frame = self.frames.pop().unwrap();
        // JavaScript in-loop pushes exclude the script root. Wasm calls
        // share this return path and may enter defined function zero.
        debug_assert!(
            completed_frame.function != crate::vm::ROOT_FUNCTION_ID
                || !self.call.coroutines.active.is_empty()
                || self
                    .programs
                    .wasm_function_signature(completed_frame.program, completed_frame.function)
                    .is_some()
        );
        // A derived constructor's construction yields from its `this` binding,
        // which its frame holds as it retires (`complete_user_frame` reads the same).
        let derived_this = matches!(pending.completion, CallCompletion::DerivedConstructor)
            .then_some(completed_frame.this);
        let (value, request_error) =
            self.retire_completed_frame(s, callee, pending, completed_frame, value, yielded);
        (value, request_error, derived_this)
    }

    /// Retires the completed callee frame by its completion: an async request settles its
    /// promise, any other frame retires as `retire_returned_frame` says. The call's value, and
    /// the error the request's settlement raised.
    fn retire_completed_frame(
        &mut self,
        s: &GeneralLoop<'_>,
        callee: FrameHandle<Live>,
        pending: &mut CallRecord,
        completed_frame: Box<Frame>,
        mut value: Value,
        yielded: &mut Option<MaterializedStop>,
    ) -> (Value, Option<(u32, JsError)>) {
        let mut request_error = None;
        match pending.completion.take_async_request() {
            Some(root) => {
                callee.retire();
                let settled = self.settle_materialized_request(
                    s.residual(),
                    completed_frame,
                    root,
                    value,
                    yielded.take(),
                );
                settle_into(settled, &mut value, pending.call_pc, &mut request_error);
            }
            None => {
                let stop = if pending.completion.is_generator() {
                    yielded.take()
                } else {
                    None
                };
                value = self
                    .retire_returned_frame(callee, completed_frame, &mut pending.completion, value, stop)
                    .0;
            }
        }
        (value, request_error)
    }

    /// Makes `pending`'s caller the active frame, its program executing again where the
    /// callee belonged to another.
    #[inline]
    fn return_to_caller_frame(
        &mut self,
        s: &mut GeneralLoop<'_>,
        pending: &mut CallRecord,
    ) {
        s.frame = pending.caller;
        if let Some(saved) = pending.caller_program.take() {
            s.executing = ExecutingProgram {
                id: saved.id,
                retained: saved.retained,
            };
            s.adopt_executing();
            self.set_active_program(s.executing.id);
        } else if self.frames[s.frame].program != s.executing.id {
            let caller_program = self.frames[s.frame].program;
            s.executing = ExecutingProgram {
                id: caller_program,
                retained: self.programs.get(caller_program),
            };
            s.adopt_executing();
            self.set_active_program(caller_program);
        }
        self.active.registers = self.frames[s.frame].registers.as_mut_ptr();
    }

    /// Resumes the caller's code at its PC, with the cursor it kept or one derived anew.
    #[inline]
    fn resume_caller_code(
        &mut self,
        s: &mut GeneralLoop<'_>,
        caller_cursor: Option<GeneralCodeCursor>,
    ) {
        s.pc = self.frames[s.frame].pc;
        s.cursor = caller_cursor.unwrap_or_else(|| self.frame_cursor(s));
        s.published_pc = &mut self.frames[s.frame].pc;
    }

    /// The value a returned call yields in its caller, and the error its settlement raised
    /// at the call; a later settlement's error replaces an earlier one.
    fn settle_returned_value(
        &mut self,
        s: &GeneralLoop<'_>,
        pending: &mut CallRecord,
        value: Value,
        request_error: Option<(u32, JsError)>,
        derived_this: Option<Value>,
    ) -> (Value, Option<(u32, JsError)>) {
        let mut settle_error =
            request_error.or_else(|| self.trap_result_error(s.residual(), pending, s.frame, value));
        let mut value =
            self.completed_call_value(&pending.completion, s.frame, pending.destination, value);
        if let Some(this) = derived_this {
            let constructed = self.derived_construct_value(s.residual(), value, this);
            settle_into(constructed, &mut value, pending.call_pc, &mut settle_error);
        }
        self.apply_completion_effects(s, pending, value, settle_error)
    }

    /// Applies the effects a call's completion adds to its value in the caller: a Wasm
    /// import's result conversion, a promise's resolution, a lane array step's finish.
    fn apply_completion_effects(
        &mut self,
        s: &GeneralLoop<'_>,
        pending: &mut CallRecord,
        mut value: Value,
        mut settle_error: Option<(u32, JsError)>,
    ) -> (Value, Option<(u32, JsError)>) {
        let call_pc = pending.call_pc;
        if let CallCompletion::ToWasm(result) = pending.completion {
            #[cfg(feature = "wasm")]
            settle_into(
                self.wasm_import_result(s.residual(), value, result),
                &mut value,
                call_pc,
                &mut settle_error,
            );
            #[cfg(not(feature = "wasm"))]
            let _ = result;
        }
        if let Some(root) = pending.completion.take_promise() {
            let promise = self.release_settled_call_root(root);
            if let Err(error) = self.promise_resolve_value(s.residual(), promise, value) {
                settle_error = Some((call_pc, error));
            }
            value = promise;
        }
        // A lane's array iteration whose callback this frame ran steps and
        // finishes on the native's path, from the caller's frame.
        if let Some(step) = pending.completion.take_array_step() {
            let finished = self.finish_array_step(s.residual(), *step, value);
            settle_into(finished, &mut value, call_pc, &mut settle_error);
            self.restore_caller_context(s);
        }
        (value, settle_error)
    }

    /// Makes the caller's register file and program active again after a native's path ran
    /// from its frame.
    #[inline]
    fn restore_caller_context(&mut self, s: &GeneralLoop<'_>) {
        self.active.registers = self.frames[s.frame].registers.as_mut_ptr();
        if self.active.program != s.executing.id {
            self.set_active_program(s.executing.id);
        }
    }

    /// Runs the callee `call` pushed as the active frame until it returns, setting the
    /// caller's program aside where the callee belongs to another.
    #[inline]
    fn enter_pushed_callee(
        &mut self,
        s: &mut GeneralLoop<'_>,
        mut call: PendingGeneralCall,
    ) -> Result<Flow, JsError> {
        // A callee of another program became active; the loop runs it until it returns.
        let callee_program = self.frames[s.frame + 1].program;
        call.caller_program = self.set_aside_caller_program(s, callee_program)?;
        s.pending_calls.push(call);
        s.frame += 1;
        self.enter_frame_code(s);
        // An entry is a safepoint: else a due collection waits for a loop, every call a frame.
        self.maybe_collect(s.residual());
        Ok(Flow::Proceed)
    }

    /// Makes `callee_program` executing where it differs from the executing program, which it
    /// sets aside for the return.
    #[inline]
    fn set_aside_caller_program(
        &mut self,
        s: &mut GeneralLoop<'_>,
        callee_program: ProgramId,
    ) -> Result<Option<SavedProgram>, JsError> {
        if callee_program == s.executing.id {
            return Ok(None);
        }
        let retained = self
            .programs
            .get(callee_program)
            .ok_or_else(Self::missing_callee_program)?;
        let saved = SavedProgram {
            id: s.executing.id,
            retained: s.executing.retained.replace(retained),
        };
        s.executing.id = callee_program;
        s.adopt_executing();
        Ok(Some(saved))
    }

    /// Adopts already materialized calls, resuming the innermost of their frames.
    fn adopt_recovered_calls(
        &mut self,
        s: &mut GeneralLoop<'_>,
        recovered: RecoveredCalls,
    ) -> Result<Flow, JsError> {
        s.pending_calls.extend(recovered.calls);
        s.frame = self.frames.len() - 1;
        // Static inline bindings admit only this program's plain functions.
        debug_assert_eq!(self.frames[s.frame].program, s.executing.id);
        self.enter_frame_code(s);
        if let Some((call_pc, error)) = recovered.failure {
            self.unwind_loop_at(s, call_pc, error)?;
        }
        Ok(Flow::Proceed)
    }

    /// Adopts the frame a tail call replaced the active one with, and its program.
    #[inline]
    fn adopt_tail_call(&mut self, s: &mut GeneralLoop<'_>) -> Result<Flow, JsError> {
        let replacement_program = self.frames[s.frame].program;
        if replacement_program != s.executing.id {
            self.set_active_program(replacement_program);
            s.executing.retained = Some(
                self.programs
                    .get(replacement_program)
                    .ok_or_else(Self::missing_tail_call_program)?,
            );
        }
        s.executing.id = replacement_program;
        s.adopt_executing();
        self.enter_frame_code(s);
        // The replacement frame publishes all callee roots before this back edge.
        self.maybe_collect(s.residual());
        Ok(Flow::Proceed)
    }

    /// An `await` of the active frame: an async call the loop pushed in place suspends into
    /// its caller; the loop's own frame suspends the loop.
    #[inline]
    fn suspend_await(
        &mut self,
        s: &mut GeneralLoop<'_>,
        value: Value,
        destination: Register,
    ) -> Result<Flow, JsError> {
        let frame = s.frame;
        let settling = s.pending_calls.pop_if(|pending| {
            pending.completion.is_settling() && !pending.returns && pending.caller + 1 == frame
        });
        if let Some(pending) = settling {
            return self.suspend_settling_call(s, pending, value, destination);
        }
        debug_assert!(s.pending_calls.is_empty());
        self.park_at_loop_pc(s);
        Ok(Flow::Done(FrameOutcome::Suspend(
            Suspended::Await { value, destination },
            None,
        )))
    }

    /// An async call the loop pushed in place (`Vm::try_settling_call`) suspends here: its
    /// frame becomes the continuation its promise's reaction resumes, and its caller
    /// continues with the promise, as `call_user_maybe_async` makes both for a call it runs
    /// apart.
    fn suspend_settling_call(
        &mut self,
        s: &mut GeneralLoop<'_>,
        popped: PendingGeneralCall,
        value: Value,
        destination: Register,
    ) -> Result<Flow, JsError> {
        let (callee, mut pending) = popped.split();
        let (promise, enqueued) =
            self.suspend_awaiting_frame(s, callee, &mut pending, value, destination);
        self.return_to_caller_frame(s, &mut pending);
        self.resume_caller_code(s, pending.caller_cursor);
        drop(pending.call_guard);
        match enqueued {
            Ok(()) => self.write(s.frame, pending.destination, promise),
            Err(error) => self.unwind_loop_at(s, pending.call_pc, error)?,
        }
        Ok(Flow::Next)
    }

    /// Makes the awaiting frame the continuation the reaction to its call's promise resumes:
    /// the promise, and whether that resumption was enqueued.
    fn suspend_awaiting_frame(
        &mut self,
        s: &GeneralLoop<'_>,
        callee: FrameHandle<Live>,
        pending: &mut CallRecord,
        value: Value,
        destination: Register,
    ) -> (Value, Result<(), JsError>) {
        self.park_at_loop_pc(s);
        let mut suspended = self
            .frames
            .pop()
            .expect("the awaiting frame is the innermost");
        callee.retire();
        suspended.with_objects = self.with_stack.split_off(suspended.with_base);
        let promise = self
            .release_settled_call_root(pending.completion.take_promise().expect("a settling call"));
        let continuation = self.suspend_activation(
            suspended,
            crate::vm::activation::Completion::Await(value),
            Some(destination),
            promise,
        );
        let enqueued = self.enqueue_async_resume(
            s.residual(),
            crate::heap::AwaitKind::function(continuation),
            promise,
            value,
        );
        (promise, enqueued)
    }
}
