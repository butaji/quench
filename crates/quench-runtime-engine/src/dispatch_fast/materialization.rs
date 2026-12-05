//! Materialization: turning the lane's deferred activations back into frames.

use super::*;

#[quench_macros::ext(DispatchFastMaterialization)]
impl Vm {
    #[cold]
    #[inline(never)]
    fn materialize_deferred_lane_now(&mut self) {
        let Some(DeferredLaneCall { cx, call_pc, .. }) = self.lane_deferred.take() else {
            return;
        };
        let before = self.frames.len();
        self.materialize_lane_activations(cx.cast::<LaneContext>());
        self.resume_deferred_caller(call_pc, before);
    }

    /// The deferred call's resumption once its activations became frames above `before`.
    fn resume_deferred_caller(&mut self, call_pc: usize, before: usize) {
        // The natives running beside the activations recorded the frame count without them;
        // their caller is now the innermost new frame (`Vm::function_caller`).
        let natives = self.realm.promise.active_native.len();
        self.shift_beside_natives(natives, before, self.frames.len() - before);
        // The call runs from the innermost activation's frame, resuming after it.
        let frame = self.frames.len() - 1;
        self.frames[frame].pc = call_pc + 1;
        self.frames[frame].pc_is_resume = true;
    }

    /// The lane's exit (`dispatch_in_lane`'s exit record): a running leaf, whose records may
    /// leave the lane (`materialize_leaf_in_lane`), then every activation becomes a frame the
    /// general path runs. Nothing else materializes while a leaf runs: its records call
    /// nothing, and a getter's activation makes it first.
    fn materialize_lane_exit(&mut self, cx: *mut LaneContext) {
        materialize_running_leaf_in_lane(cx);
        self.materialize_lane_activations(cx);
    }

    fn materialize_lane_activations(&mut self, cx: *mut LaneContext) {
        debug_assert!(
            unsafe { (*cx).leaf.call }.is_null(),
            "a running leaf materializes at the lane's exit"
        );
        self.link_natives(cx);
        if !self.lane_stack.has_frames() {
            return;
        }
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
        let (mut run, states) = self.take_materialization(cx, &activations);
        for (depth, ((activation, payload), state)) in activations
            .into_iter()
            .zip(payloads)
            .zip(states)
            .enumerate()
        {
            self.materialize_activation(&mut run, depth, activation, payload, state);
        }
        self.finish_materialization(cx, &mut run);
    }

    /// Takes the lane's stacks that materialization rebuilds the frames from, with each activation's state
    /// (`ActivationState::of`), and the frame count before any frame is made.
    fn take_materialization(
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
    fn finish_materialization(&mut self, cx: *mut LaneContext, run: &mut MaterializeRun) {
        debug_assert!(
            run.steps.next().is_none(),
            "every array step belongs to an activation"
        );
        if let Some(boundary) = run.boundary {
            // The native's caller is now the innermost of its activations' frames, as when
            // its deferred call is observed (`materialize_deferred_lane_now`).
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
        self.enter_innermost_frame(cx, run.caller);
    }

    /// Makes the lane continue in frame `caller`, the innermost, whose register file the general path's
    /// register access names from now on (`enter_frame_in_lane`).
    fn enter_innermost_frame(&mut self, cx: *mut LaneContext, caller: usize) {
        let registers = Registers(self.frames[caller].registers.as_mut_ptr());
        self.active_registers = registers.0;
        unsafe {
            (*cx).root = LaneRoot::Frame(caller);
            (*cx).registers = registers;
            let this = self.frame_lane_this(caller);
            note_frame_this(cx, self, caller, this);
            registers.set_this(this);
            registers.set_env(Value::DELETED);
            (*cx).instance = Value::DELETED;
            (*cx).registers.set_capture(std::ptr::null());
            (*cx).outer = NO_OUTER_WALK;
            (*cx).root_walk = NO_OUTER_WALK;
        }
    }

    /// Makes the frame of `activation`, the `depth`th of the lane's activations from the bottom, and its
    /// pending call from the record its caller frame holds (`run.caller`, then the frame after it).
    fn materialize_activation(
        &mut self,
        run: &mut MaterializeRun,
        depth: usize,
        activation: Activation,
        payload: SidePayload,
        state: ActivationState,
    ) {
        let cx = run.cx;
        let below = run.boundary.filter(|boundary| depth < boundary.activation);
        self.note_boundary_frame(run, depth);
        // SAFETY: the pending calls and executing program outlive the lane run.
        let pending = unsafe { &mut *below.map_or((*cx).pending, |boundary| boundary.pending) };
        let executing_program =
            below.map_or(unsafe { (*cx).executing }, |boundary| boundary.executing);
        let program = state.program;
        let code = self.activation_code(program);
        let caller_program =
            self.activation_caller_program(executing_program, &activation, program);
        // SAFETY: a call record lies in its caller's view.
        let call_pc = unsafe { pc_in_view(activation.caller_base(), activation.call()) };
        let (result, resume_pc) = activation.caller_resume(call_pc);
        self.resume_caller_frame(run.root, depth, run.caller, resume_pc);
        let count = usize::from(code.function(activation.function() as usize).registers);
        // SAFETY: the activation's window holds its registers, which nothing writes until
        // its frame takes them.
        let window = unsafe { activation.window(count) };
        let completion = self.activation_completion(&mut run.steps, &activation, payload, state);
        // Native callbacks and job roots are entered as frames of the general loop that finishes
        // them; a body's callee is not.
        let to_native = activation.script().is_some_and(|script| {
            matches!(
                script.completion,
                Completion::ReturnsToNative | Completion::ResumesJob
            )
        });
        let frame = ActivationFrame {
            depth,
            code,
            activation: &activation,
            payload,
            state,
            count,
            window,
        };
        let mut ret = ReturnRecord {
            caller: run.caller,
            call_pc,
            result,
        };
        let call_guard = self.push_activation_frame(run, &frame, pending, &mut ret);
        if !to_native {
            pending.push(PendingGeneralCall {
                caller: ret.caller,
                caller_cursor: None,
                call_pc: ret.call_pc as u32,
                destination: ret.result & quench_runtime::bytecode::REGISTER_MASK,
                completion,
                returns: ret.result & quench_runtime::bytecode::RETURN_REGISTER != 0,
                call_guard,
                caller_program,
            });
        }
        run.caller = ret.caller.wrapping_add(1);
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
