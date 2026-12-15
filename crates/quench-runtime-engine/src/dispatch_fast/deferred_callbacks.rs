//! Deferred callbacks: the callbacks a lane defers to its caller and their completion.

use super::*;
use quench_runtime::vm::engine_types::frame_lens::Resume;

#[quench_macros::ext(DispatchFastDeferredCallbacks)]
impl Vm {
    /// Makes a deferred callback's run over the lane's copy and pushes its activation at `start` above the
    /// caller's `lower` activations; `None` when the push found no room, after the deferred call is abandoned.
    unsafe fn start_deferred_callback(
        &mut self,
        cx: *mut LaneContext,
        deferred: DeferredLaneCall,
        target: &ScriptCallTarget,
        this: Value,
        args: &[Value],
    ) -> Option<(CallbackRun, usize, Ip)> {
        // SAFETY: as `native_callback_in_lane`'s; the copy is the innermost caller activation's
        // state, which an in-lane completion restores and an exit rebuilds as a frame's.
        let saved = unsafe { std::ptr::read(cx) };
        // SAFETY: the deferred call's record lies in the caller activation's view.
        let call = unsafe { saved.base.add(deferred.call_pc) };
        let lower = self.lane_stack.activation_count();
        let Some(start) = push_callback_in_lane(cx, call, target, args, this, false) else {
            self.abandon_deferred_callback(deferred);
            return None;
        };
        // The callback's activation is made: a materialization from now on gives the
        // caller's activations the outer pending calls and executing program.
        let run = CallbackRun::new(saved, self.reuse.call_stacks.pop().unwrap_or_default());
        Some((run, lower, start))
    }

    /// A deferred callback whose push found no room: the activations it would have made are frames, as the
    /// native's observation of the frame stack would have them.
    fn abandon_deferred_callback(&mut self, deferred: DeferredLaneCall) {
        if self.frames.len() != deferred.frames {
            self.lane.deferred = None;
            self.resume_deferred_caller(deferred.call_pc, deferred.frames);
        }
    }

    /// Runs a deferred callback's activation, started at `start` above its caller's `lower` activations, with
    /// the native's boundary open: it completes in the lane, or its exit finishes as frames.
    unsafe fn run_deferred_callback(
        &mut self,
        cx: *mut LaneContext,
        deferred: DeferredLaneCall,
        mut run: CallbackRun,
        lower: usize,
        start: Ip,
        registers: *mut Value,
    ) -> Result<Value, JsError> {
        run.point_lane_at_run(cx);
        self.open_callback_boundary(&run, deferred, lower);
        // A callback of a native an earlier callback's frames run nests its own boundary.
        let outer_boundary_frames = self.lane_stack.boundary_frames.take();
        // A native the callback calls defers in its own turn, with its own window.
        self.lane.deferred = None;
        let window = self.lane.running_window.take();
        unsafe { (*cx).memory = MemoryView::script(cx) };
        let exit = dispatch_in_lane(cx, start);
        let returned = self.lane.completion.take_native_returned();
        let boundary_frames =
            std::mem::replace(&mut self.lane_stack.boundary_frames, outer_boundary_frames);
        if let (Some(value), None) = (returned, boundary_frames) {
            return Ok(self.stay_deferred_in_lane(cx, run, deferred, window, registers, value));
        }
        // SAFETY: the deferred callback's context lives while its native runs.
        unsafe {
            self.finish_deferred_callback(
                cx,
                &mut run,
                deferred,
                exit,
                returned,
                boundary_frames,
                outer_boundary_frames,
            )
        }
    }

    /// Opens the native boundary a deferred callback's run returns across: the activation floor `lower`, the
    /// callback's saved pending calls and executing program, and the natives its promise jobs track now.
    fn open_callback_boundary(
        &mut self,
        run: &CallbackRun,
        deferred: DeferredLaneCall,
        lower: usize,
    ) {
        self.lane_stack.native_boundary = Some(NativeBoundary {
            activation: lower,
            pending: run.saved.pending,
            executing: run.saved.executing,
            deferred,
            natives: self.realm.promise.active_native.len(),
        });
    }

    /// Ends a deferred callback that completed in the lane above its caller's activations: its boundary closes,
    /// its callers are restored, and the call stays deferred with the window it had.
    fn stay_deferred_in_lane(
        &mut self,
        cx: *mut LaneContext,
        run: CallbackRun,
        deferred: DeferredLaneCall,
        window: Option<quench_runtime::vm::engine_types::WindowScope>,
        registers: *mut Value,
        value: Value,
    ) -> Value {
        self.lane_stack.native_boundary = None;
        run.restore_callers(cx);
        self.lane.deferred = Some(deferred);
        self.lane.running_window = window;
        self.end_callback_run(run, registers);
        value
    }

    /// The frame a deferred callback's exit records, and the boundary's frames it made (`boundary_frames`), which
    /// its materialization counts from the frames it began with.
    unsafe fn exit_deferred_callback(
        &mut self,
        cx: *mut LaneContext,
        exit: Ip,
        boundary_frames: &mut Option<usize>,
        outer_boundary_frames: Option<usize>,
    ) -> usize {
        // SAFETY: handlers only return records of the active view.
        let pc = unsafe { record_pc(cx, exit) };
        self.lane_stack.boundary_frames = None;
        // SAFETY: the lane's context is live until its exit materializes.
        unsafe { self.materialize_lane_exit(cx) };
        if let Some(made) =
            std::mem::replace(&mut self.lane_stack.boundary_frames, outer_boundary_frames)
        {
            *boundary_frames = Some(made);
        }
        let frame = unsafe { (*cx).frame() };
        put_resume(&mut self.frames[frame], Resume::Exit(pc as u32));
        frame
    }

    /// Makes the lane's context the caller frame's: the copy of the native's caller is restored before the general
    /// loop runs, as `native_callback_in_lane`'s is, and the frame's registers, root and receiver are then set.
    unsafe fn restore_deferred_caller(
        &mut self,
        cx: *mut LaneContext,
        run: &CallbackRun,
        caller: usize,
    ) {
        // SAFETY: as above; the copy is restored before the general loop runs, as
        // `native_callback_in_lane`'s is, then made the caller frame's.
        unsafe {
            restore_context_in_lane(cx, std::ptr::read(&run.saved));
            let frame_registers = Registers(self.frames[caller].registers.as_mut_ptr());
            (*cx).root = LaneRoot::Frame(caller);
            (*cx).registers = frame_registers;
            self.put_head(cx, caller, frame_registers, self.frame_head(caller));
            (*cx).memory = MemoryView::script(cx);
        }
    }

    /// The result of a deferred callback's run: its return, or, after an exit, the callback's frame completes in
    /// the general loop from the exit (`run_frames_after_lane_exit`).
    fn deferred_result(
        &mut self,
        run: &mut CallbackRun,
        returned: Option<Value>,
        exit_pc: Option<usize>,
    ) -> Result<Value, JsError> {
        match (returned, exit_pc) {
            (Some(value), _) => Ok(value),
            (None, Some(frame)) => {
                let raised = self.lane.completion.take_raised();
                // SAFETY: the lane's program outlives its run.
                let code = unsafe { &*run.saved.code };
                let executing = quench_runtime::vm::dispatch_frame::ExecutingProgram {
                    id: run.executing.id,
                    retained: run.executing.retained.take(),
                };
                let exited = quench_runtime::vm::dispatch_frame::LaneStop { executing, raised };
                let result = self.run_frames_after_lane_exit(code, frame, &mut run.pending, exited);
                self.complete_user_frame(result, false)
                    .and_then(FrameOutcome::into_value)
            }
            (None, None) => unreachable!("an exit records its frame"),
        }
    }

    /// Whether a deferred callback may run for `deferred` in `cx`: the native runs at its frame count
    /// above the lane's activations, with no boundary or scope of its own above them, and the lane's
    /// program is admitted with no collection due.
    unsafe fn deferred_callback_admitted(
        &self,
        deferred: DeferredLaneCall,
        cx: *mut LaneContext,
    ) -> bool {
        deferred.frames == self.frames.len()
            // A native run from its frame (`call_from_frame_in_lane`) observes the frame stack; its
            // activations are made frames on demand, never run beside.
            && self.lane.native.is_none()
            && context_in_lane() == cx
            // Spills on purpose: the callback's trampoline header must be the only one, so a
            // header naming the trampoline already becomes a record (one-frame-one-call.md F2c).
            && !self.lane_stack.activations().is_empty()
            && self.lane_stack.native_boundary.is_none()
            && !self.scope.with_entered
            // SAFETY: as `native_callback_in_lane`'s.
            && self.lane_stack.admits_program(unsafe { (*cx).program })
            && !self.collection_due()
    }

    /// The outcome of a deferred callback that left the lane above its caller's activations, or completed
    /// there with a materialization: the caller's activations are frames, and the lane continues in the
    /// innermost of them, the native's caller, once the callback's frames finish.
    unsafe fn finish_deferred_callback(
        &mut self,
        cx: *mut LaneContext,
        run: &mut CallbackRun,
        deferred: DeferredLaneCall,
        exit: Ip,
        returned: Option<Value>,
        boundary_frames: Option<usize>,
        outer_boundary_frames: Option<usize>,
    ) -> Result<Value, JsError> {
        let mut boundary_frames = boundary_frames;
        let exit_pc = returned.is_none().then(|| {
            // SAFETY: the deferred callback's context lives while its native runs.
            unsafe {
                self.exit_deferred_callback(cx, exit, &mut boundary_frames, outer_boundary_frames)
            }
        });
        // The caller's activations are frames: the lane continues in the innermost,
        // the native's caller, once the callback's frames finish.
        let caller = deferred.frames
            + boundary_frames.expect("the caller's activations became frames above the native's")
            - 1;
        self.lane_stack.native_boundary = None;
        // SAFETY: the deferred callback's context lives while its native runs.
        unsafe { self.restore_deferred_caller(cx, run, caller) };
        let result = self.deferred_result(run, returned, exit_pc);
        run.pending.clear();
        self.reuse
            .call_stacks
            .push(std::mem::take(&mut run.pending));
        self.active.registers = self.frames[caller].registers.as_mut_ptr();
        if self.active.program != run.program {
            self.set_active_program(run.program);
        }
        result
    }
}
