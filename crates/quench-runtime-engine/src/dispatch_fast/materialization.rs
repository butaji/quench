//! Materialization: turning the lane's deferred activations back into frames.

use super::*;
use quench_runtime::vm::engine_types::frame_lens::{FrameHead, Resume};

#[quench_macros::ext(DispatchFastMaterialization)]
impl Vm {
    /// Defers the lane's call at `call_pc` beside its activations: the first observer makes them frames
    /// (`DeferredLaneCall`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn defer_lane_call(&mut self, cx: *mut LaneContext, call_pc: usize) {
        self.lane.deferred = Some(DeferredLaneCall {
            cx: cx.cast(),
            call_pc,
            frames: self.frames.len(),
        });
    }

    /// Raises `error` of a deferred call at `call_pc` for the general path. Where no frame observed the call
    /// (`unobserved`), the frames its activations become raise it, so the call is re-deferred for them first.
    pub(crate) fn raise_deferred_error(
        &mut self,
        cx: *mut LaneContext,
        call_pc: usize,
        unobserved: bool,
        error: JsError,
    ) {
        if unobserved {
            self.defer_lane_call(cx, call_pc);
            self.materialize_deferred_lane();
        }
        self.lane.completion.raise(error);
    }

    /// The deferred call's resumption once its activations became frames above `before`.
    fn resume_deferred_caller(&mut self, call_pc: usize, before: usize) {
        // The natives running beside the activations recorded the frame count without them;
        // their caller is now the innermost new frame (`Vm::function_caller`).
        let natives = self.realm.promise.active_native.len();
        self.shift_beside_natives(natives, before, self.frames.len() - before);
        // The call runs from the innermost activation's frame, resuming after it.
        let frame = self.frames.len() - 1;
        resume_at_call_site(&mut self.frames[frame], call_pc);
    }

    /// The lane's exit (`dispatch_in_lane`'s exit record): a running leaf, whose records may
    /// leave the lane (`materialize_leaf_in_lane`), then every activation becomes a frame the
    /// general path runs. Nothing else materializes while a leaf runs: its records call
    /// nothing, and a getter's activation makes it first.
    ///
    /// # Safety
    ///
    /// `cx` must be the live lane context of the exiting run.
    unsafe fn materialize_lane_exit(&mut self, cx: *mut LaneContext) {
        materialize_running_leaf_in_lane(cx);
        // SAFETY: the lane context is live while its run materializes.
        unsafe { self.materialize_lane_activations(cx) };
    }

    /// The one materializer: makes the lane's activations frames. A deferred call (`lane.deferred`) is
    /// taken with them, and its caller resumes at its call once they are frames.
    ///
    /// # Safety
    ///
    /// `cx` must be the live lane context of the run that is materializing.
    #[inline(never)]
    pub(crate) unsafe fn materialize_lane_activations(&mut self, cx: *mut LaneContext) {
        debug_assert!(
            unsafe { (*cx).leaf.call }.is_null(),
            "a running leaf materializes at the lane's exit"
        );
        let deferred = self.lane.deferred.take();
        let before = self.frames.len();
        self.link_natives(cx);
        if self.lane_stack.has_frames() {
            // SAFETY: the lane's context lives while its run materializes.
            unsafe { self.make_activation_frames(cx) };
        }
        if let Some(DeferredLaneCall { call_pc, .. }) = deferred {
            self.resume_deferred_caller(call_pc, before);
        }
    }

    /// Makes each of the lane's activations a frame, outermost first, above the frames there are.
    ///
    /// # Safety
    ///
    /// `cx` must be the live lane context of the run that is materializing.
    unsafe fn make_activation_frames(&mut self, cx: *mut LaneContext) {
        // Every frame taken off the stack where it is, each as the record its frame becomes reads
        // it, with what its side record carries (one-frame-one-call.md F4 (3)): no spill.
        let (activations, payloads): (Vec<Activation>, Vec<SidePayload>) =
            self.lane_stack.take_frames().into_iter().unzip();
        let lane_wasm_storage_bytes = std::mem::take(&mut self.lane_stack.wasm_storage_bytes);
        debug_assert_eq!(
            lane_wasm_storage_bytes,
            activations
                .iter()
                .map(Activation::frame_storage_bytes)
                .sum::<usize>()
        );
        // SAFETY: the lane's context lives while its run materializes.
        let (mut run, states) = unsafe { self.take_materialization(cx, &activations) };
        for (depth, ((activation, payload), state)) in activations
            .into_iter()
            .zip(payloads)
            .zip(states)
            .enumerate()
        {
            self.materialize_activation(&mut run, depth, activation, payload, state);
        }
        // SAFETY: the lane's context lives while its run materializes.
        unsafe { self.finish_materialization(cx, &mut run) };
    }

    /// Takes the lane's stacks that materialization rebuilds the frames from, with each activation's state
    /// (`ActivationState::of`), and the frame count before any frame is made.
    unsafe fn take_materialization(
        &mut self,
        cx: *mut LaneContext,
        activations: &[Activation],
    ) -> (MaterializeRun, Vec<ActivationState>) {
        let root = unsafe { (*cx).root };
        let caller = root.caller_of_first(self.frames.len());
        let steps = std::mem::take(&mut self.lane_stack.steps).into_iter();
        let iterators = std::mem::take(&mut self.lane_stack.iterators);
        let scopes = std::mem::take(&mut self.lane_stack.with_objects);
        // The records the lane's frames were eval-promoted into end with the lane's run.
        self.lane_stack.records.clear();
        let states = ActivationState::of(activations, cx);
        // A deferred native's caller activations below its callback take the lane's outer
        // pending calls and executing program (`NativeBoundary`).
        let boundary = self.lane_stack.native_boundary.take();
        let before = self.frames.len();
        (
            MaterializeRun {
                cx,
                root,
                caller,
                steps,
                iterators,
                scopes,
                boundary,
                before,
            },
            states,
        )
    }

    /// Ends a materialization: a deferred native's caller frames are its boundary's, the lane's values are
    /// cleared, and the lane continues in the innermost frame.
    unsafe fn finish_materialization(&mut self, cx: *mut LaneContext, run: &mut MaterializeRun) {
        debug_assert!(
            run.steps.next().is_none(),
            "every array step belongs to an activation"
        );
        if let Some(boundary) = run.boundary {
            // The native's caller is now the innermost of its activations' frames, as when
            // its deferred call is observed (`materialize_lane_activations`).
            let added = *self
                .lane_stack
                .boundary_frames
                .get_or_insert(self.frames.len() - run.before);
            let natives = boundary.natives.min(self.realm.promise.active_native.len());
            self.shift_beside_natives(natives, boundary.deferred.frames, added);
        }
        self.lane_stack.values.clear();
        // The frames now hold the guards the activations were counted against.
        self.lane_stack.refresh_activation_limit();
        // SAFETY: the lane's context lives while its run materializes.
        unsafe { self.enter_innermost_frame(cx, run.caller) };
    }

    /// Makes the lane continue in frame `caller`, the innermost, whose register file the general path's
    /// register access names from now on (`enter_frame_in_lane`).
    unsafe fn enter_innermost_frame(&mut self, cx: *mut LaneContext, caller: usize) {
        let registers = Registers(self.frames[caller].registers.as_mut_ptr());
        self.active.registers = registers.0;
        unsafe {
            (*cx).root = LaneRoot::Frame(caller);
            (*cx).registers = registers;
            self.put_head(cx, caller, registers, self.frame_head(caller));
            (*cx).instance = Value::DELETED;
        }
    }

    /// The header a lane's leave into frame `caller` rebuilds: its receiver as the lane reads it, and its
    /// environment reset to `Value::DELETED`.
    fn frame_head(&self, caller: usize) -> FrameHead {
        FrameHead {
            this: self.frame_lane_this(caller),
            env: Value::DELETED,
        }
    }

    /// Writes `head` into the register file `registers` of frame `caller`: the receiver and environment
    /// context words, the frame's captures reset, and its environment walks forgotten.
    ///
    /// # Safety
    ///
    /// `cx` must be the live lane context whose registers are `registers`.
    pub(crate) unsafe fn put_head(
        &self,
        cx: *mut LaneContext,
        caller: usize,
        registers: Registers,
        head: FrameHead,
    ) {
        note_frame_this(cx, self, caller, head.this);
        registers.set_this(head.this);
        registers.set_env(head.env);
        registers.set_capture(std::ptr::null());
        // SAFETY: as the caller guarantees.
        unsafe { forget_environment_walks(&mut (*cx).walks) };
    }

    /// Makes the frame of `activation` at `depth` from the bottom, and pends its call (`run.caller`).
    fn materialize_activation(
        &mut self,
        run: &mut MaterializeRun,
        depth: usize,
        activation: Activation,
        payload: SidePayload,
        state: ActivationState,
    ) {
        self.note_boundary_frame(run, depth);
        let (pending, executing_program) = pending_below(run, depth);
        let code = self.activation_code(state.program);
        // SAFETY: the executing program outlives the lane run, as the frame's caller holds it.
        let caller_program =
            unsafe { self.activation_caller_program(executing_program, &activation, state.program) };
        let mut ret = self.resume_materialized_caller(run, depth, &activation);
        let (count, window) = activation_registers(code, &activation);
        let locals = activation_locals(code, &activation, count);
        let completion =
            self.activation_completion(code, &mut run.steps, &activation, payload, state);
        let frame = ActivationFrame {
            depth,
            code,
            activation: &activation,
            payload,
            state,
            count,
            window,
            locals,
        };
        let (callee, call_guard) = self.push_activation_frame(run, &frame, pending, &mut ret);
        pend_body_call(&activation, pending, &ret, callee, completion, call_guard, caller_program);
        run.caller = ret.caller.wrapping_add(1);
    }

    /// Resumes the caller frame of the activation at `depth` at the PC its call resumes, and returns
    /// the call record the activation's return goes to.
    fn resume_materialized_caller(
        &mut self,
        run: &MaterializeRun,
        depth: usize,
        activation: &Activation,
    ) -> ReturnRecord {
        // SAFETY: a call record lies in its caller's view.
        let call_pc = unsafe { pc_in_view(activation.caller_base(), activation.call()) };
        let (result, resume) = activation.caller_resume(call_pc);
        self.resume_caller_frame(run.root, depth, run.caller, resume);
        ReturnRecord {
            caller: run.caller,
            call_pc,
            result,
        }
    }

    /// Notes a boundary activation's frame: the frames materialized from the boundary's activation up are
    /// the native's caller's, counted from the frames the materialization began with (`NativeBoundary`).
    fn note_boundary_frame(&mut self, run: &MaterializeRun, depth: usize) {
        if let Some(boundary) = run.boundary
            && depth == boundary.activation
        {
            self.lane_stack.boundary_frames = Some(self.frames.len() - run.before);
        }
    }
}

/// Makes `frame` resume at `resume`: its pc and whether that pc is a saved continuation (`Resume`).
/// The frame holds state only; its target is decided where it is resumed on the lane
/// (`published_entry::resume_frame_in_lane`).
pub(crate) fn put_resume(frame: &mut quench_runtime::vm::Frame, resume: Resume) {
    frame.pc_is_resume = match resume {
        Resume::After(_) | Resume::At(_) => true,
        Resume::Exit(_) => frame.pc_is_resume,
    };
    frame.pc = resume.pc();
}

/// Makes `frame` resume after its call record at `call_pc`, whose call has not returned yet: the
/// record a lane call leaves its caller at (`Resume::After`), the one every such site writes.
pub(crate) fn resume_at_call_site(frame: &mut quench_runtime::vm::Frame, call_pc: usize) {
    put_resume(frame, Resume::After(call_pc as u32));
}

/// The registers of `activation`'s function, and the window that holds them, which nothing writes
/// until its frame takes them.
fn activation_registers<'a>(
    code: &ResidualProgram,
    activation: &'a Activation,
) -> (usize, &'a [Value]) {
    let count = usize::from(code.function(activation.function() as usize).registers);
    // SAFETY: the activation's window holds its registers, which nothing writes until its frame
    // takes them.
    (count, unsafe { activation.window(count) })
}

/// The locals of a Wasm activation, which its window holds after its `count` registers (`fill_callee_window`);
/// empty for any other activation, whose locals its environment window or frame holds.
fn activation_locals<'a>(
    code: &ResidualProgram,
    activation: &'a Activation,
    count: usize,
) -> &'a [Value] {
    let locals = usize::from(code.function(activation.function() as usize).locals);
    match activation.kind() {
        ActivationKind::Wasm { .. } | ActivationKind::WasmEntry { .. } if locals != 0 => {
            // SAFETY: the window holds the registers, then the locals, which nothing writes until
            // its frame takes them.
            &(unsafe { activation.window(count + locals) })[count..]
        }
        _ => &[],
    }
}

/// Whether an activation returns to a native: a native callback or a job root, entered as a frame of
/// the general loop that finishes it.
fn returns_to_native(activation: &Activation) -> bool {
    activation.script().is_some_and(|script| {
        matches!(
            script.completion,
            Completion::ReturnsToNative | Completion::ResumesJob
        )
    })
}

/// Pend the call a materialized activation's frame returns to, at its caller record `ret`.
/// The pending calls and the executing program the activation at `depth` runs under: the native
/// boundary's, where one ends above it, else the lane's own.
fn pending_below<'a>(
    run: &MaterializeRun,
    depth: usize,
) -> (
    &'a mut Vec<PendingGeneralCall>,
    *mut quench_runtime::vm::dispatch_frame::ExecutingProgram,
) {
    let cx = run.cx;
    let below = run.boundary.filter(|boundary| depth < boundary.activation);
    // SAFETY: the pending calls and executing program outlive the lane run.
    let pending = unsafe { &mut *below.map_or((*cx).pending, |boundary| boundary.pending) };
    (
        pending,
        below.map_or(unsafe { (*cx).executing }, |boundary| boundary.executing),
    )
}

/// Pends the call of a materialized body activation. Native callbacks and job roots finish in the
/// general loop; a body's callee does not.
fn pend_body_call(
    activation: &Activation,
    pending: &mut Vec<PendingGeneralCall>,
    ret: &ReturnRecord,
    callee: FrameHandle<Live>,
    completion: CallCompletion,
    call_guard: Option<quench_runtime::stack::GuestCallGuard>,
    caller_program: Option<quench_runtime::vm::dispatch_frame::SavedProgram>,
) {
    if !returns_to_native(activation) {
        pend_materialized_call(pending, ret, callee, completion, call_guard, caller_program);
    }
}

fn pend_materialized_call(
    pending: &mut Vec<PendingGeneralCall>,
    ret: &ReturnRecord,
    callee: FrameHandle<Live>,
    completion: CallCompletion,
    call_guard: Option<quench_runtime::stack::GuestCallGuard>,
    caller_program: Option<quench_runtime::vm::dispatch_frame::SavedProgram>,
) {
    pending.push(PendingGeneralCall {
        callee,
        record: CallRecord {
            caller: ret.caller,
            caller_cursor: None,
            call_pc: ret.call_pc as u32,
            destination: quench_runtime::bytecode::Register::from_raw(
                ret.result.raw() & quench_runtime::bytecode::REGISTER_MASK,
            ),
            completion,
            returns: quench_runtime::vm::engine_types::returns_from_frame_bits(ret.result.raw()),
            call_guard,
            caller_program,
        },
    });
}
