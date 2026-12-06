//! Native callbacks: the lane floor and the native callback runs that bracket a native call.

use super::*;

#[quench_macros::ext(DispatchFastNativeCallbacks)]
impl Vm {
    /// Raises the stack floor for a lane run of `program`: below the native stack's slack, or
    /// at once where a collection is due or the run credits loop work, so its backward jumps
    /// count in `safepoint_at` (`LaneContext::backedges_left`). The floor lives in the VM's
    /// interrupt state, where a termination request raises it; entry sets it before reading
    /// the request, the request raises it after setting itself, so one of the two sees the
    /// other.
    pub(crate) fn enter_lane_floor(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
    ) -> LaneFloor {
        let floor = if self.collection_due() || self.credits_backedges_in_lane(code, program) {
            COLLECTION_DUE_FLOOR
        } else {
            stack_pointer().saturating_sub(LANE_STACK_SLACK)
        };
        let cell: *const std::sync::atomic::AtomicUsize =
            self.lanes.execution_interrupt.floor_in_lane();
        let outer_cell = LANE_FLOOR.with(|current| current.replace(cell));
        // SAFETY: the VM holds its interrupt state for the whole run.
        let outer_floor = unsafe { &*cell }.swap(floor, std::sync::atomic::Ordering::SeqCst);
        if self.lanes.execution_interrupt.is_termination_requested() {
            unsafe { &*cell }.store(COLLECTION_DUE_FLOOR, std::sync::atomic::Ordering::SeqCst);
        }
        LaneFloor {
            cell,
            outer_cell,
            outer_floor,
        }
    }

    /// Restores the floor `entered` raised: an enclosing run of this VM keeps a raised floor
    /// raised, and a termination request raises it for good.
    fn leave_lane_floor(&self, entered: LaneFloor) {
        // SAFETY: the VM holds its interrupt state for the whole run.
        let floor = unsafe { &*entered.cell };
        if self.lanes.execution_interrupt.is_termination_requested() {
            floor.store(COLLECTION_DUE_FLOOR, std::sync::atomic::Ordering::SeqCst);
        } else {
            floor.store(entered.outer_floor, std::sync::atomic::Ordering::Relaxed);
        }
        LANE_FLOOR.with(|current| current.set(entered.outer_cell));
    }

    /// Makes a native callback's run over the lane's copy and pushes its activation at `start`; `None` when
    /// the push found no room, after the callers are restored.
    fn start_native_callback(
        &mut self,
        cx: *mut LaneContext,
        site: LaneNativeCall,
        target: &ScriptCallTarget,
        this: Value,
        args: &[Value],
        crosses: bool,
    ) -> Option<(CallbackRun, Ip)> {
        // SAFETY: as above; the context holds no drop glue. A completion to the native restores
        // the state of the native's caller (`restore_caller_in_lane`), so only an exit, which makes
        // frames, writes the copy back.
        let saved = unsafe { std::ptr::read(cx) };
        let mut run = CallbackRun::new(
            saved,
            self.call_stack
                .pending_call_stacks
                .pop()
                .unwrap_or_default(),
        );
        run.point_lane_at_run(cx);
        let Some(start) = push_callback_in_lane(cx, site.call, target, args, this, crosses) else {
            run.restore_callers(cx);
            self.call_stack.pending_call_stacks.push(run.pending);
            return None;
        };
        Some((run, start))
    }

    /// The outcome of a native callback's activations, run from `start`: a return restores the native's caller,
    /// and an exit finishes the callback's frames (`finish_native_callback`).
    fn run_native_callback(
        &mut self,
        cx: *mut LaneContext,
        run: &mut CallbackRun,
        site: LaneNativeCall,
        target: &ScriptCallTarget,
        crosses: bool,
        start: Ip,
    ) -> Result<Value, JsError> {
        unsafe { (*cx).memory = MemoryView::script(cx) };
        let exit = dispatch_in_lane(cx, start);
        match self.lanes.lane_completion.take_native_returned() {
            Some(value) => {
                run.restore_callers(cx);
                if crosses {
                    enter_program_in_lane(cx, run.program);
                }
                Ok(value)
            }
            None => self.finish_native_callback(cx, run, site, target, crosses, exit),
        }
    }

    /// Ends a callback's run in the lane: its pending calls return to the stack they came from, and the lane's
    /// registers and program are its caller's again.
    fn end_callback_run(&mut self, mut run: CallbackRun, registers: *mut Value) {
        run.pending.clear();
        self.call_stack.pending_call_stacks.push(run.pending);
        self.call_stack.active_registers = registers;
        if self.program_state.active_program != run.program {
            self.set_active_program(run.program);
        }
    }

    /// Whether a native's lane callback must not run from `site` in `cx`: the native's frame is not the innermost,
    /// or an activation, deferred call or scope lies above it, the lane's program is not admitted, or a
    /// collection is due (the general path takes its safepoints).
    fn native_callback_refused(&self, site: LaneNativeCall, cx: *mut LaneContext) -> bool {
        // SAFETY: the lane's context lives while its native runs; nothing else accesses it.
        // A due collection runs on the general path, whose safepoints take it; the lane's
        // floor, set for the native's caller, bounds this run's stack as it bounds the lane's
        // own calls (`LANE_STACK_SLACK`).
        site.frames != self.call_stack.frames.len()
            || context_in_lane() != cx
            || self.lanes.lane_stack.activation_count() != 0
            || self.lanes.lane_deferred.is_some()
            || self.call_stack.with_scope_entered
            || !self
                .lanes
                .lane_stack
                .admits_program(unsafe { (*cx).program })
            || self.collection_due()
    }

    /// The outcome of a native callback's run that exits without its return: its activations became
    /// frames, and the callback's is the entry frame of the general loop that finishes the call
    /// (`Vm::run_frames_after_lane_exit`), as a general call of it would have run it.
    fn finish_native_callback(
        &mut self,
        cx: *mut LaneContext,
        run: &mut CallbackRun,
        site: LaneNativeCall,
        target: &ScriptCallTarget,
        crosses: bool,
        exit: Ip,
    ) -> Result<Value, JsError> {
        // SAFETY: handlers only return records of the active view.
        let pc = unsafe { record_pc(cx, exit) } as usize;
        let code = self.callback_code(run, target, crosses);
        self.materialize_lane_exit(cx);
        let frame = unsafe { (*cx).frame() };
        debug_assert!(
            frame >= site.frames,
            "the callback's activation became a frame"
        );
        self.call_stack.frames[frame].pc = pc;
        let raised = self.lanes.lane_completion.take_raised();
        // SAFETY: as above; the copy holds no drop glue.
        unsafe { restore_context_in_lane(cx, std::ptr::read(&run.saved)) };
        // SAFETY: the lane's program outlives its run.
        let code = unsafe { &*code };
        let result = self.resume_exited_callback(code, frame, run, raised);
        debug_assert_eq!(
            self.call_stack.frames.len(),
            site.frames + 1,
            "the loop leaves the callback's frame"
        );
        self.complete_user_frame(result, false)
            .and_then(FrameOutcome::into_value)
    }

    /// The residual a native callback's frame runs in: its target's program when the callback
    /// crosses programs, the program the run saved otherwise.
    fn callback_code(
        &self,
        run: &CallbackRun,
        target: &ScriptCallTarget,
        crosses: bool,
    ) -> *const ResidualProgram {
        if crosses {
            self.program_state
                .programs
                .residual(target.program())
                .map_or(run.saved.code, std::ptr::from_ref)
        } else {
            run.saved.code
        }
    }

    /// Resume the general loop at the callback's `frame`, which the lane exited with `raised`, under
    /// the executing program the run left (`run_frames_after_lane_exit`).
    fn resume_exited_callback(
        &mut self,
        code: &ResidualProgram,
        frame: usize,
        run: &mut CallbackRun,
        raised: Option<JsError>,
    ) -> Result<FrameOutcome, JsError> {
        // The run is over, so the executing program it left is the one the general loop resumes.
        let executing = quench_runtime::vm::dispatch_frame::ExecutingProgram {
            id: run.executing.id,
            retained: run.executing.retained.take(),
        };
        let exited = quench_runtime::vm::dispatch_frame::LaneExit { executing, raised };
        self.run_frames_after_lane_exit(code, frame, &mut run.pending, exited)
    }
}
