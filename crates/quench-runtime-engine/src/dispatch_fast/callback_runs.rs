//! Callback runs: the lane callback driver and the run records a callback keeps.

use super::*;

#[quench_macros::ext(DispatchFastVm7)]
impl Vm {
    /// `native_callback_in_lane`'s tests and resolution, made once for a native's loop of calls
    /// of `callee` with `receiver`: `None` where none of them would run in the lane.
    pub(crate) fn prepare_lane_callback(
        &mut self,
        callee: Value,
        receiver: Value,
    ) -> Option<PreparedLaneCallback> {
        if !self.execution.interprets() || self.lane.deferred.is_some() {
            return None;
        }
        let site = self.lane.native?;
        let cx: *mut LaneContext = site.cx.cast();
        if !unsafe { self.prepared_site_admitted(site, cx) } {
            return None;
        }
        let stack = quench_runtime::stack::StackGuard::enter().ok()?;
        let epoch = self.cache_epochs.gc;
        self.lane_stack
            .enter_generation((epoch, self.realm.globals));
        let target = script_target_in_lane(cx, callee)?;
        let this = call_this_in_lane(self, &target, receiver)?;
        Some(PreparedLaneCallback {
            cx,
            site,
            receiver,
            target,
            this,
            epoch,
            // SAFETY: as `native_callback_in_lane`'s copy; the native's caller resumes with it.
            caller: unsafe { std::ptr::read(cx) },
            shape: None,
            pending: self.reuse.call_stacks.pop().unwrap_or_default(),
            // SAFETY: as above.
            executing: quench_runtime::vm::dispatch_frame::ExecutingProgram {
                id: unsafe { (*cx).program },
                retained: None,
            },
            _stack: stack,
        })
    }

    /// Ends a prepared loop: the context names its caller's pending calls and executing
    /// program again (`Vm::call_prepared_lane` left the loop's named), and its pending-call
    /// stack returns to the pool.
    pub(crate) fn finish_lane_callback(&mut self, prepared: PreparedLaneCallback) {
        // SAFETY: the lane's context lives while its native, which ends the loop, runs.
        unsafe {
            (*prepared.cx).pending = prepared.caller.pending;
            (*prepared.cx).executing = prepared.caller.executing;
        }
        let PreparedLaneCallback { mut pending, .. } = prepared;
        pending.clear();
        self.reuse.call_stacks.push(pending);
    }

    /// `native_callback_in_lane` of the prepared callee with `args`, past what the loop proved:
    /// it tests the frame depth, the lane's activations and program, a due collection and
    /// the collection epoch, which the native's steps between calls can change. `None`
    /// leaves the call to the general path.
    pub(crate) fn call_prepared_lane(
        &mut self,
        prepared: &mut PreparedLaneCallback,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        let cx = prepared.cx;
        let site = prepared.site;
        // SAFETY: the lane's context lives while its native runs.
        let program = unsafe { (*cx).program };
        if self.prepared_callback_refused(site, program) {
            return None;
        }
        self.refresh_prepared_target(prepared)?;
        Self::refresh_prepared_shape(prepared, args.len());
        let registers = self.active.registers;
        // SAFETY: as `prepare_lane_callback`'s site: the context lives while its native runs.
        let start = unsafe { Self::enter_prepared_callback(prepared, cx, args) }?;
        let exit = dispatch_in_lane(cx, start);
        let outcome = match self.lane.completion.take_native_returned() {
            Some(value) => {
                debug_assert!(
                    prepared.executing.retained.is_none(),
                    "a completed callback's run retains no program"
                );
                Ok(value)
            }
            // SAFETY: the prepared callback's context lives while its native runs.
            None => unsafe { self.finish_prepared_callback(prepared, site, program, exit) },
        };
        self.active.registers = registers;
        if self.active.program != program {
            self.set_active_program(program);
        }
        Some(outcome)
    }

    /// Whether a native's lane site still admits a prepared loop: the frame depth it saw, its context being the
    /// lane's, no activation or scope of the lane open, and the context's program admitted by the lane.
    ///
    /// # Safety
    ///
    /// The site's context lives while its native runs.
    unsafe fn prepared_site_admitted(&self, site: LaneNativeCall, cx: *mut LaneContext) -> bool {
        site.frames == self.frames.len()
            && context_in_lane() == cx
            && self.lane_stack.activation_count() == 0
            && !self.scope.with_entered
            // SAFETY: the lane's context lives while its native runs.
            && self.lane_stack.admits_program(unsafe { (*cx).program })
    }

    /// Points the lane's pending and executing state at a prepared callback's run and starts its activation.
    /// Named past the call until the loop ends (`finish_lane_callback`) or an exit restores
    /// the caller's: between calls no run of this lane reads them, and a nested one restores them.
    unsafe fn enter_prepared_callback(
        prepared: &mut PreparedLaneCallback,
        cx: *mut LaneContext,
        args: &[Value],
    ) -> Option<Ip> {
        // SAFETY: as `native_callback_in_lane`'s.
        unsafe {
            (*cx).pending = &mut prepared.pending;
            (*cx).executing = &mut prepared.executing;
        }
        let start = Self::start_prepared_callback(prepared, args)?;
        unsafe { (*cx).memory = MemoryView::script(cx) };
        Some(start)
    }

    /// The activation shape a prepared callback's calls push, made once for each argument count (`PreparedShape`).
    fn refresh_prepared_shape(prepared: &mut PreparedLaneCallback, argc: usize) {
        if prepared
            .shape
            .as_ref()
            .is_none_or(|shape| shape.argc != argc)
        {
            prepared.shape =
                PreparedShape::of(&prepared.caller, prepared.site.call, &prepared.target, argc);
        }
    }

    /// Whether a prepared callback's call no longer holds what its loop proved: the frame depth, the lane's
    /// activations, deferred work and scope, the active program, or a collection due.
    fn prepared_callback_refused(&self, site: LaneNativeCall, program: ProgramId) -> bool {
        site.frames != self.frames.len()
            || self.lane_stack.activation_count() != 0
            || self.lane.deferred.is_some()
            || self.scope.with_entered
            || self.active.program != program
            || self.collection_due()
    }

    /// Re-resolves a prepared callback's target and `this` once the collection epoch it was resolved
    /// under has changed; `None` where its callee no longer resolves to a script target.
    fn refresh_prepared_target(&mut self, prepared: &mut PreparedLaneCallback) -> Option<()> {
        let cx = prepared.cx;
        if self.cache_epochs.gc != prepared.epoch {
            prepared.epoch = self.cache_epochs.gc;
            self.lane_stack
                .enter_generation((prepared.epoch, self.realm.globals));
            let callee = prepared.target.callee;
            prepared.target = script_target_in_lane(cx, callee)?;
            prepared.this = call_this_in_lane(self, &prepared.target, prepared.receiver)?;
            prepared.shape = None;
        }
        Some(())
    }

    /// The start of a prepared callback's run: its frame pushed from the prepared shape, else the
    /// general callback push (`push_callback_in_lane`), `None` where that declines.
    fn start_prepared_callback(prepared: &PreparedLaneCallback, args: &[Value]) -> Option<Ip> {
        let cx = prepared.cx;
        let pushed = match &prepared.shape {
            Some(shape) => push_prepared_in_lane(
                cx,
                shape,
                &shape.entry(&prepared.target, prepared.this),
                args,
            ),
            None => None,
        };
        // A match, not `Option::or_else`: the closure's captured words were spilled and its
        // out-of-line call made on every call of the loop, though the prepared push nearly
        // always succeeds.
        match pushed {
            Some(start) => Some(start),
            None => push_callback_in_lane(
                cx,
                prepared.site.call,
                &prepared.target,
                args,
                prepared.this,
                false,
            ),
        }
    }

    /// The outcome of a prepared callback's run that exits without its return: its activation became a
    /// frame, which the loop runs on from the exit and completes.
    unsafe fn finish_prepared_callback(
        &mut self,
        prepared: &mut PreparedLaneCallback,
        site: LaneNativeCall,
        program: ProgramId,
        exit: Ip,
    ) -> Result<Value, JsError> {
        let cx = prepared.cx;
        // SAFETY: handlers only return records of the active view.
        let pc = unsafe { record_pc(cx, exit) };
        // SAFETY: the lane's context is live until its exit materializes.
        unsafe { self.materialize_lane_exit(cx) };
        let frame = unsafe { (*cx).frame() };
        debug_assert!(
            frame >= site.frames,
            "the callback's activation became a frame"
        );
        self.frames[frame].pc = pc;
        let raised = self.lane.completion.take_raised();
        // SAFETY: as `native_callback_in_lane`'s; the copy holds no drop glue.
        unsafe { restore_context_in_lane(cx, std::ptr::read(&prepared.caller)) };
        let result = self.run_exited_callback(prepared, program, frame, raised);
        debug_assert_eq!(
            self.frames.len(),
            site.frames + 1,
            "the loop leaves the callback's frame"
        );
        prepared.pending.clear();
        self.complete_user_frame(result, false)
            .and_then(FrameOutcome::into_value)
    }

    /// Runs the loop on from a prepared callback's exit in its materialized `frame`, under the program the
    /// run left in: a frame call the lane made into another program switched it (`push_frame_call_in_lane`),
    /// and the general loop resumes there.
    fn run_exited_callback(
        &mut self,
        prepared: &mut PreparedLaneCallback,
        program: ProgramId,
        frame: usize,
        raised: Option<JsError>,
    ) -> Result<FrameOutcome, JsError> {
        // SAFETY: the lane's program outlives its run.
        let code = unsafe { &*prepared.caller.code };
        let executing = quench_runtime::vm::dispatch_frame::ExecutingProgram {
            id: std::mem::replace(&mut prepared.executing.id, program),
            retained: prepared.executing.retained.take(),
        };
        let exited = quench_runtime::vm::dispatch_frame::LaneExit { executing, raised };
        self.run_frames_after_lane_exit(code, frame, &mut prepared.pending, exited)
    }
}

/// The script target a native's callback calls, and whether it crosses into another program: a library's
/// function a benchmark's native call reaches runs as that program's activation, whose completion leaves
/// the program to re-enter (`cross_callback_target_in_lane`).
pub(super) fn native_callback_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
) -> Option<(ScriptCallTarget, bool)> {
    match script_target_in_lane(cx, callee) {
        Some(target) => Some((target, false)),
        None => cross_callback_target_in_lane(cx, callee),
    }
}

/// What materialization carries across the activations it makes frames of (`materialize_lane_activations`).
pub(super) struct MaterializeRun {
    pub(super) cx: *mut LaneContext,
    pub(super) root: LaneRoot,
    /// The frame the next activation's pending call returns to.
    pub(super) caller: usize,
    pub(super) steps: std::vec::IntoIter<quench_runtime::vm::engine_types::LaneArrayStep>,
    pub(super) iterators: Vec<(usize, quench_runtime::vm::ActiveIterator)>,
    pub(super) scopes: Vec<(usize, Value)>,
    pub(super) boundary: Option<NativeBoundary>,
    pub(super) before: usize,
}

/// One of the lane's activations as materialization makes its frame.
pub(super) struct ActivationFrame<'a> {
    pub(super) depth: usize,
    pub(super) code: &'a ResidualProgram,
    pub(super) activation: &'a Activation,
    pub(super) payload: SidePayload,
    pub(super) state: ActivationState,
    pub(super) count: usize,
    pub(super) window: &'a [Value],
    /// The locals a Wasm activation holds after its registers (`activation_locals`), none otherwise.
    pub(super) locals: &'a [Value],
}

/// The call record a materialized frame returns to: its caller frame, the call's record, and the register
/// its result takes.
pub(super) struct ReturnRecord {
    pub(super) caller: usize,
    pub(super) call_pc: usize,
    pub(super) result: quench_runtime::bytecode::Register,
}

/// The state a callback's run of a lane keeps while its activations run (`Vm::native_callback_in_lane`,
/// `Vm::deferred_callback_in_lane`): the lane's context as its native's caller left it, the program the
/// caller ran, and the pending calls and executing program the run's frames take. Those two are the
/// lane's `pending` and `executing` while the run lasts, so the run stays where it is until it ends.
pub(super) struct CallbackRun {
    pub(super) saved: LaneContext,
    pub(super) program: ProgramId,
    pub(super) pending: Vec<PendingGeneralCall>,
    pub(super) executing: quench_runtime::vm::dispatch_frame::ExecutingProgram,
}

impl CallbackRun {
    /// A run from the caller's context `saved`, with the pending calls `pending` it takes.
    pub(super) fn new(saved: LaneContext, pending: Vec<PendingGeneralCall>) -> Self {
        let program = saved.program;
        Self {
            saved,
            program,
            pending,
            executing: quench_runtime::vm::dispatch_frame::ExecutingProgram {
                id: program,
                retained: None,
            },
        }
    }

    /// Points the lane's pending calls and executing program at the run's own, which its frames take. The run
    /// must stay where it is until `restore_callers` has given them back.
    pub(super) fn point_lane_at_run(&mut self, cx: *mut LaneContext) {
        // SAFETY: the lane's context lives while its native runs.
        unsafe {
            (*cx).pending = &mut self.pending;
            (*cx).executing = &mut self.executing;
        }
    }

    /// Gives the lane back the pending calls and executing program of the native's caller.
    pub(super) fn restore_callers(&self, cx: *mut LaneContext) {
        unsafe {
            (*cx).pending = self.saved.pending;
            (*cx).executing = self.saved.executing;
        }
    }
}
