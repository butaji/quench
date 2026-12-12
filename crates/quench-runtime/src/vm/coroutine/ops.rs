//! Coroutine lifecycle operations (`create`, `resume`, `yield`, `status`) and frame capture/restore.

use super::*;
use crate::vm::dispatch_frame::{ExecutingProgram, PendingGeneralCall};

impl Vm {
    /// Reports whether the active coroutine can currently suspend without crossing a host boundary.
    #[inline]
    pub fn is_yieldable(&self) -> bool {
        self.call.coroutines
            .active
            .last()
            .is_some_and(|active| active.host_call_depth == self.call.coroutines.host_call_depth)
    }

    /// Returns the currently executing coroutine cell and whether it is the root VM thread.
    #[inline]
    pub fn running_coroutine(&mut self) -> (Value, bool) {
        if let Some(active) = self.call.coroutines.active.last() {
            return (active.cell, false);
        }
        let root = match self.call.coroutines.root_cell {
            Some(root) => root,
            None => {
                let root = self
                    .heap
                    .alloc(Cell::Coroutine(Box::new(CoroutineState::new_root())));
                self.call.coroutines.root_cell = Some(root);
                root
            }
        };
        (root, true)
    }

    /// Reads the status of `co`.
    pub fn coroutine_status(&self, co: Value) -> Result<CoroutineStatus, JsError> {
        self.heap
            .coroutine(co)
            .map(|state| state.status)
            .ok_or_else(|| JsError("expected coroutine".into()))
    }

    /// Allocates a suspended coroutine around callable `callee`.
    pub fn create_coroutine(&mut self, callee: Value) -> Result<Value, JsError> {
        if !self.is_function(callee) {
            return Err(JsError("coroutine target must be callable".into()));
        }
        Ok(self
            .heap
            .alloc(Cell::Coroutine(Box::new(CoroutineState::new_suspended(
                callee,
            )))))
    }

    /// Suspends the innermost active coroutine with `values`, resuming with the passed values.
    pub fn yield_coroutine(&mut self, values: &[Value]) -> Result<Value, JsError> {
        if self.call.coroutines.active.is_empty() {
            return Err(JsError("attempt to yield from outside a coroutine".into()));
        }
        if !self.is_yieldable() {
            return Err(JsError("attempt to yield across a host call boundary".into()));
        }
        self.call.coroutines.pending_yield = Some(CoroutineYieldCapture {
            values: values.to_vec(),
            saved_pending: Vec::new(),
            yield_destination: None,
            yield_returns: false,
        });
        Err(JsError::coroutine_yield())
    }

    /// Captures pending call metadata during coroutine unwind before popping frames.
    pub(in crate::vm) fn capture_coroutine_yield(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        pc: usize,
        throwing_pc: u32,
        pending_calls: &mut Vec<PendingGeneralCall>,
        executing: &ExecutingProgram,
        error: JsError,
    ) -> JsError {
        self.frames[frame].pc = pc;
        self.frames[frame].pc_is_resume = true;
        let p = executing.retained.as_deref().unwrap_or(entry_program);
        let func = p.function(self.frames[frame].function as usize);
        let ins = func.widened(func.code[throwing_pc as usize]);
        let yield_returns = ins.returns_from_frame();
        let yield_destination = (!yield_returns).then(|| ins.defined_register()).flatten();
        let base_frame = self.call.coroutines.active.last().map_or(0, |a| a.base_frame);
        let saved_pending = super::frames::drain_pending_calls(pending_calls, base_frame);
        if let Some(capture) = self.call.coroutines.pending_yield.as_mut() {
            capture.saved_pending = saved_pending;
            capture.yield_destination = yield_destination;
            capture.yield_returns = yield_returns;
        }
        error
    }

    /// Resumes suspended coroutine `co` using the VM's currently active program.
    pub(crate) fn resume_active_coroutine(
        &mut self,
        co: Value,
        args: &[Value],
    ) -> Result<CoroutineStep, JsError> {
        let program = self
            .programs
            .get(self.active.program)
            .ok_or_else(|| JsError("active program unavailable for coroutine resume".into()))?;
        self.resume_coroutine(&program, co, args)
    }

    /// Resumes suspended coroutine `co` with `args`.
    pub(crate) fn resume_coroutine(
        &mut self,
        p: &ResidualProgram,
        co: Value,
        args: &[Value],
    ) -> Result<CoroutineStep, JsError> {
        let (caller_cell, entry_callee, started) = self.begin_coroutine_resume(co)?;
        if !started {
            self.start_coroutine(p, co, caller_cell, entry_callee, args)
        } else {
            self.continue_coroutine(p, co, caller_cell, args)
        }
    }

    fn begin_coroutine_resume(
        &mut self,
        co: Value,
    ) -> Result<(Option<Value>, Value, bool), JsError> {
        let state = self
            .heap
            .coroutine(co)
            .ok_or_else(|| JsError("expected coroutine".into()))?;
        if state.status != CoroutineStatus::Suspended {
            return Err(JsError(non_suspended_message(state.status).into()));
        }
        let (entry_callee, started) = (state.entry_callee, state.started);
        let caller_cell = self
            .call
            .coroutines
            .active
            .last()
            .map(|active| active.cell)
            .or(self.call.coroutines.root_cell);
        self.set_coroutine_status(caller_cell, CoroutineStatus::Normal);
        self.set_coroutine_status(Some(co), CoroutineStatus::Running);
        Ok((caller_cell, entry_callee, started))
    }

    fn set_coroutine_status(&mut self, cell: Option<Value>, status: CoroutineStatus) {
        if let Some(co) = cell
            && let Some(state) = self.heap.coroutine_mut(co)
        {
            state.status = status;
        }
    }

    fn mark_coroutine_dead(&mut self, co: Value) {
        if let Some(state) = self.heap.coroutine_mut(co) {
            state.status = CoroutineStatus::Dead;
            state.entry_callee = Value::UNDEFINED;
            state.clear_saved();
        }
    }

    fn enter_coroutine_guard(
        &mut self,
        p: &ResidualProgram,
        co: Value,
        caller_cell: Option<Value>,
    ) -> Result<crate::stack::GuestCallGuard, JsError> {
        crate::stack::GuestCallGuard::enter().map_err(|_| {
            self.mark_coroutine_dead(co);
            self.set_coroutine_status(caller_cell, CoroutineStatus::Running);
            self.guest_exhaustion_error(p.kind)
        })
    }

    fn start_coroutine(
        &mut self,
        p: &ResidualProgram,
        co: Value,
        caller_cell: Option<Value>,
        entry_callee: Value,
        args: &[Value],
    ) -> Result<CoroutineStep, JsError> {
        let Some((target_program, id, env, retained)) = self.coroutine_user_entry(p, entry_callee)
        else {
            return self.run_callable_coroutine(p, co, caller_cell, entry_callee, args);
        };
        let guard = self.enter_coroutine_guard(p, co, caller_cell)?;
        let target_p = retained.as_deref().unwrap_or(p);
        let base_frame = self.frames.len();
        if let Err(err) = self.activate_coroutine_entry(target_p, target_program, (id, env, co, entry_callee), args) {
            drop(guard);
            self.mark_coroutine_dead(co);
            self.set_coroutine_status(caller_cell, CoroutineStatus::Running);
            return Err(err);
        }
        let outcome = self.execute_coroutine_frames(target_p, co, base_frame, base_frame, Vec::new(), None);
        drop(guard);
        self.set_coroutine_status(caller_cell, CoroutineStatus::Running);
        self.complete_coroutine_outcome(co, base_frame, outcome)
    }

    fn activate_coroutine_entry(
        &mut self,
        target_p: &ResidualProgram,
        target_program: ProgramId,
        (id, env, co, entry_callee): (u32, Value, Value, Value),
        args: &[Value],
    ) -> Result<(), JsError> {
        self.reset_extra_returns_if_set();
        let prev_prog = self.replace_active_program(target_program);
        let activated = self.with_call_roots(
            [co, entry_callee].into_iter().chain(args.iter().copied()),
            |vm| {
                vm.activate_user_frame(
                    target_p,
                    id,
                    env,
                    Value::UNDEFINED,
                    args,
                    CallContext::user_function(id, entry_callee),
                )
            },
        );
        self.restore_active_program(prev_prog);
        activated.map(|_| ())
    }

    fn execute_coroutine_frames(
        &mut self,
        top_p: &ResidualProgram,
        co: Value,
        base_frame: usize,
        top_frame: usize,
        pending: Vec<PendingGeneralCall>,
        initial_return: Option<Value>,
    ) -> Result<FrameOutcome, JsError> {
        self.call.coroutines.active.push(ActiveCoroutine {
            cell: co,
            base_frame,
            host_call_depth: self.call.coroutines.host_call_depth,
        });
        let outcome = self.run_coroutine_loop(top_p, top_frame, pending, initial_return);
        self.call.coroutines.active.pop();
        outcome
    }

    /// The same-realm, non-async, non-generator, non-class-constructor user function `callee`
    /// resolves to, with the program that owns its code when that is not the active program.
    pub(super) fn coroutine_user_entry(
        &self,
        p: &ResidualProgram,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value, Option<Rc<ResidualProgram>>)> {
        let Ok(CallTarget::User(program_id, id, env)) = self.call_target(callee) else {
            return None;
        };
        let realm = self
            .heap
            .function(callee)
            .map_or(self.realm.globals, |func| self.record_realm(func));
        if realm != self.realm.globals {
            return None;
        }
        let retained = (program_id != self.active.program)
            .then(|| self.programs.get(program_id))
            .flatten();
        if program_id != self.active.program && retained.is_none() {
            return None;
        }
        let func = retained.as_deref().unwrap_or(p).function(id as usize);
        if func.is_async || func.is_generator || func.is_class_constructor {
            return None;
        }
        Some((program_id, id, env, retained))
    }

    fn run_callable_coroutine(
        &mut self,
        p: &ResidualProgram,
        co: Value,
        caller_cell: Option<Value>,
        entry_callee: Value,
        args: &[Value],
    ) -> Result<CoroutineStep, JsError> {
        let base_frame = self.frames.len();
        self.call.coroutines.active.push(ActiveCoroutine {
            cell: co,
            base_frame,
            host_call_depth: self.call.coroutines.host_call_depth.wrapping_add(1),
        });
        let result = self.call_value(p, entry_callee, Value::UNDEFINED, args);
        self.call.coroutines.active.pop();
        self.mark_coroutine_dead(co);
        self.set_coroutine_status(caller_cell, CoroutineStatus::Running);
        result.map(|first| CoroutineStep::Returned(self.collect_all_returns(first)))
    }

    fn continue_coroutine(
        &mut self,
        p: &ResidualProgram,
        co: Value,
        caller_cell: Option<Value>,
        args: &[Value],
    ) -> Result<CoroutineStep, JsError> {
        let guard = self.enter_coroutine_guard(p, co, caller_cell)?;
        let (base_frame, top_frame, pending, initial_return) =
            match self.restore_suspended_frames(p, co, args) {
                Ok(restored) => restored,
                Err(err) => {
                    drop(guard);
                    self.mark_coroutine_dead(co);
                    self.set_coroutine_status(caller_cell, CoroutineStatus::Running);
                    return Err(err);
                }
            };
        let top_program = self.frames[top_frame].program;
        let retained = (top_program != self.active.program)
            .then(|| self.programs.get(top_program))
            .flatten();
        let top_p = retained.as_deref().unwrap_or(p);
        let outcome = self.execute_coroutine_frames(top_p, co, base_frame, top_frame, pending, initial_return);
        drop(guard);
        self.set_coroutine_status(caller_cell, CoroutineStatus::Running);
        self.complete_coroutine_outcome(co, base_frame, outcome)
    }

    fn restore_suspended_frames(
        &mut self,
        p: &ResidualProgram,
        co: Value,
        args: &[Value],
    ) -> Result<(usize, usize, Vec<PendingGeneralCall>, Option<Value>), JsError> {
        let (saved_frames, saved_pending, yield_dest, yield_returns) = self.take_saved_coroutine(co)?;
        let base_frame = self.frames.len();
        for record in saved_frames {
            let with_base = self.with_stack.len();
            let mut frame = record.into_frame(with_base);
            self.with_stack.append(&mut frame.with_objects);
            self.frames.push(frame);
        }
        let restored_pending = self.rebuild_pending_calls(p, base_frame, saved_pending)?;
        let first = self.set_return_values(args);
        let top_frame = self.frames.len() - 1;
        let initial_return = if yield_returns {
            Some(first)
        } else {
            if let Some(dest) = yield_dest {
                self.frames[top_frame].registers[usize::from(dest)] = first;
            }
            None
        };
        Ok((base_frame, top_frame, restored_pending, initial_return))
    }

    fn complete_coroutine_outcome(
        &mut self,
        co: Value,
        base_frame: usize,
        outcome: Result<FrameOutcome, JsError>,
    ) -> Result<CoroutineStep, JsError> {
        match outcome {
            Err(error) if error.is_coroutine_yield() => {
                let yielded = self.capture_suspended_frames(co, base_frame);
                Ok(CoroutineStep::Yielded(yielded))
            }
            Ok(FrameOutcome::Complete(value)) => {
                self.drain_coroutine_frames(base_frame);
                self.mark_coroutine_dead(co);
                Ok(CoroutineStep::Returned(self.collect_all_returns(value)))
            }
            Ok(other) => self.fail_coroutine_outcome(co, base_frame, other.into_value().unwrap_err()),
            Err(error) => self.fail_coroutine_outcome(co, base_frame, error),
        }
    }

    fn fail_coroutine_outcome(
        &mut self,
        co: Value,
        base_frame: usize,
        error: JsError,
    ) -> Result<CoroutineStep, JsError> {
        self.drain_coroutine_frames(base_frame);
        self.call.coroutines.pending_yield = None;
        self.reset_extra_returns_if_set();
        self.mark_coroutine_dead(co);
        Err(error)
    }

    pub(in crate::vm) fn with_coroutine_host_depth<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        let entered = !self.call.coroutines.active.is_empty();
        self.call.coroutines.host_call_depth += u32::from(entered);
        let result = run(self);
        self.call.coroutines.host_call_depth -= u32::from(entered);
        result
    }
}

fn non_suspended_message(status: CoroutineStatus) -> &'static str {
    match status {
        CoroutineStatus::Dead => "cannot resume dead coroutine",
        CoroutineStatus::Running => "cannot resume running coroutine",
        CoroutineStatus::Normal => "cannot resume non-suspended coroutine",
        CoroutineStatus::Suspended => unreachable!(),
    }
}
