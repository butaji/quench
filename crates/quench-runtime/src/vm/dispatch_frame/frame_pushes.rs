//! Interpreter frames: frame pushes.

use super::*;

#[path = "frame_pushes/frame_bindings.rs"]
mod frame_bindings;
use frame_bindings::bind_wasm_locals;

/// The back-edge counter of a JavaScript activation the lane admits but gave no view yet: a loop that turns
/// hot derives its function's view (`note_back_edge`). `None` for a Wasm body or an activation that has one.
fn deferred_back_edges(
    admitted: bool,
    view: *const crate::vm::engine_types::LaneView,
    program: &ResidualProgram,
    function_code: &crate::bytecode::Function,
) -> Option<HotLoop> {
    (admitted && view.is_null() && program.kind != crate::bytecode::ProgramKind::Wasm)
        .then(|| HotLoop::of(function_code))
}

impl Vm {
    /// A code cursor for `function`, with its lane view where the lane runs.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn general_cursor(
        &self,
        program_id: ProgramId,
        program: &ResidualProgram,
        function: u32,
        lane: bool,
    ) -> GeneralCodeCursor {
        let function_code = program.function(function as usize);
        let interprets = self.execution.interprets();
        let admitted = lane && self.admits_in_lane(program_id, program);
        let view = if admitted {
            self.entry_lane_view(program_id, function)
        } else {
            std::ptr::null()
        };
        // Native transitions read only boundary metadata from packed code;
        // they must not warm or allocate an interpreter dispatch expansion.
        // A Wasm function its lane runs leaves the lane only at a rare operator: the general
        // loop reads its packed code there, without a second, expanded copy.
        let lane_runs_wasm = !view.is_null() && program.kind == crate::bytecode::ProgramKind::Wasm;
        let decoded = if interprets && !lane_runs_wasm {
            function_code
                .decoded
                .on_entry(&function_code.code, &function_code.wide)
        } else {
            None
        };
        GeneralCodeCursor {
            program: program_id,
            function,
            code: function_code.code.as_ptr(),
            wide: function_code.wide.as_ptr(),
            decoded: decoded.map_or(std::ptr::null(), <[WideInstruction]>::as_ptr),
            lane: view,
            back_edges: deferred_back_edges(admitted, view, program, function_code),
        }
    }

    /// Counts a backward jump of `cursor`'s activation in the general path to `header`, over `span`
    /// instructions. Once the loop's back edges are due (`ProgramStore::loop_back_edge_due`) and
    /// their spans repay a view (`HotLoop`), its function's lane view is derived, which the lane
    /// enters at the loop's next instruction.
    #[inline(always)]
    pub(super) fn note_back_edge(&self, cursor: &mut GeneralCodeCursor, header: usize, span: usize) {
        let Some(hot) = cursor.back_edges.as_mut() else {
            return;
        };
        hot.work = hot
            .work
            .saturating_add(u32::try_from(span).unwrap_or(u32::MAX));
        let due = self
            .programs
            .loop_back_edge_due(cursor.program, cursor.function, header as u32);
        if due && hot.work >= hot.due {
            cursor.back_edges = None;
            cursor.lane = self.hot_loop_lane_view(cursor.program, cursor.function);
        }
    }

    pub fn call_this_value(&mut self, this: Value, strict: bool) -> Result<Value, JsError> {
        if strict {
            Ok(this)
        } else if this.is_null() || this.is_undefined() {
            Ok(self.realm.globals)
        } else {
            self.box_object(this)
        }
    }

    pub(super) fn take_construction_target(&mut self, context: CallOrigin) -> Option<Value> {
        let target = self.call.construct_target?;
        if context.callee() != Some(target.callee) {
            return None;
        }
        self.set_construct_target(None);
        Some(target.new_target)
    }

    #[inline(never)]
    pub(in crate::vm) fn call_user(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<Value, JsError> {
        self.call_user_frame(p, id, parent, this, args, context)?
            .into_value()
    }

    pub(in crate::vm) fn call_user_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<FrameOutcome, JsError> {
        self.run_user_frame(p, id, parent, this, args, context, false)
    }

    pub(in crate::vm) fn call_user_construct_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<FrameOutcome, JsError> {
        self.run_user_frame(p, id, parent, Value::UNDEFINED, args, context, true)
    }

    /// Activate a Wasm function in the running dispatch loop. Wasm bodies
    /// observe only their locals and registers: no receiver, arguments
    /// object, dynamic binding or `with` scope belongs to the activation.
    /// A known call stays within its instance, and a Wasm frame is never
    /// captured nor enters a `with` scope, so the callee's environment is
    /// the caller's: the instance environment.
    #[inline(always)]
    pub fn push_wasm_frame(
        &mut self,
        p: &ResidualProgram,
        caller: usize,
        id: u32,
        arguments: crate::bytecode::RegisterWindow,
    ) -> Result<(FrameHandle<Live>, crate::stack::GuestCallGuard), JsError> {
        let caller = &self.frames[caller];
        let arguments_base = arguments.base.index();
        let arguments: *const [Value] =
            &caller.registers[arguments_base..arguments_base + usize::from(arguments.count)];
        let env = caller.env;
        // SAFETY: the caller's registers stay in place while the callee's frame is filled.
        self.push_wasm_frame_over(p, id, env, unsafe { &*arguments })
    }

    /// Pushes `frame` on the frame stack and mints the handle of the frame it pushed. The push is the only
    /// place a live handle is minted; every push returns its handle to the caller.
    pub fn push_frame(&mut self, frame: Box<Frame>) -> FrameHandle<Live> {
        self.frames.push(frame);
        FrameHandle::pushed(self.frames.len() - 1)
    }

    /// Activate Wasm function `id` of the active program `p` over instance environment
    /// `env`, passed the encoded `arguments`: the frame a Wasm call pushes
    /// (`push_wasm_frame`), or a JavaScript call of an exported function
    /// (`dispatch_fast::lane_wasm_export_frame`).
    #[inline(always)]
    pub fn push_wasm_frame_over(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        env: Value,
        arguments: &[Value],
    ) -> Result<(FrameHandle<Live>, crate::stack::GuestCallGuard), JsError> {
        // An in-loop activation grows the frame stack, not the native stack, so it counts
        // against the live guest-call budget.
        let function = &p.function(id as usize);
        let frame_storage_bytes = (usize::from(function.locals) + usize::from(function.registers))
            .saturating_mul(std::mem::size_of::<Value>());
        let call_guard = crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .map_err(|crate::stack::StackExhausted| Self::wasm_call_stack_exhausted())?;
        let program = self.active.program;
        let with_base = self.with_stack.len();
        let mut frame = self.pooled_frame();
        bind_wasm_locals(&mut frame, function, arguments);
        frame.prepare_wasm_registers(function, arguments);
        frame.place(id, program, env, Value::UNDEFINED, with_base, self.enter_region());
        frame.context = CallOrigin::Internal;
        frame.fixed_this = false;
        Ok((self.push_frame(frame), call_guard))
    }

    /// Activate a Wasm function whose registers and locals already hold `registers` and `locals`:
    /// a lane activation becoming a frame. Its environment is the caller's.
    pub fn push_wasm_frame_with_registers(
        &mut self,
        p: &ResidualProgram,
        env: Value,
        id: u32,
        (registers, locals): (&[Value], &[Value]),
    ) -> (FrameHandle<Live>, crate::stack::GuestCallGuard) {
        let function = p.function(id as usize);
        debug_assert_eq!(usize::from(function.locals), locals.len());
        let frame_storage_bytes = (usize::from(function.registers) + locals.len())
            .saturating_mul(std::mem::size_of::<Value>());
        // Lane admission reserves these bytes before it stores the activation. Materializing
        // the lane transfers that reservation to the frame's weighted guest-call guard.
        let call_guard = crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .expect("lane Wasm activation storage was admitted before materialization");
        let program = self.active.program;
        let with_base = self.with_stack.len();
        let mut frame = self.pooled_frame();
        frame.locals.clear();
        frame.registers.clear();
        frame.registers.extend_from_slice(registers);
        frame.locals.extend_from_slice(locals);
        frame.initialized_registers = frame.initialized_registers.max(registers.len());
        frame.place(id, program, env, Value::UNDEFINED, with_base, self.enter_region());
        frame.context = CallOrigin::Internal;
        frame.fixed_this = false;
        (self.push_frame(frame), call_guard)
    }

    /// Cold: allocates a frame only when the frame pool is empty, which happens once per
    /// deepest stack reached; later activations reuse pooled frames.
    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn empty_frame(&self) -> Box<Frame> {
        Box::new(Frame::empty(self.active.program, self.with_stack.len(), self.enter_region()))
    }

    /// Starts an activation that the dispatch loop runs in place.
    ///
    /// `args` may borrow the caller's register window: setup only pushes the new activation,
    /// never touching or resizing another frame's register buffer, and frame-stack growth moves
    /// the boxed frames' pointers rather than their buffers.
    pub fn push_general_user_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<(FrameHandle<Live>, crate::stack::GuestCallGuard), JsError> {
        let callee = self.activate_user_frame(p, id, parent, this, args, context)?;
        // An in-loop activation grows the frame stack, not the native stack, so it counts
        // against the live guest-call budget rather than a native transition.
        match crate::stack::GuestCallGuard::enter() {
            Ok(call_guard) => Ok((callee, call_guard)),
            Err(crate::stack::StackExhausted) => Err(self.unwind_exhausted_push(p, callee)),
        }
    }

    /// Pops an in-loop activation the guest-call budget refused and yields the error.
    #[cold]
    #[inline(never)]
    fn unwind_exhausted_push(&mut self, p: &ResidualProgram, callee: FrameHandle<Live>) -> JsError {
        let outcome = Err(self.guest_exhaustion_error(p.kind));
        let mut frame = callee.retire(&mut self.frames);
        self.deactivate_frame(&mut frame, &outcome);
        self.pool_frame(frame);
        match outcome {
            Err(error) => error,
            Ok(_) => unreachable!(),
        }
    }

    /// Runs a user activation to completion on the native stack.
    pub(super) fn run_user_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
        capture_constructor_this: bool,
    ) -> Result<FrameOutcome, JsError> {
        // Some VM entry paths (notably host callbacks and nested eval) still
        // execute a user function by recursively entering `run_user_frame`
        // instead of pushing it onto the active dispatch loop. Count those
        // activations against the same guest budget so a small Node
        // `--stack_size` cannot exhaust the native worker stack first.
        let _call_guard = crate::stack::GuestCallGuard::enter()
            .map_err(|crate::stack::StackExhausted| self.guest_exhaustion_error(p.kind))?;
        let (frame, result) = self.with_coroutine_host_depth(|vm| {
            let frame = vm.activate_user_frame(p, id, parent, this, args, context)?;
            let result = vm.run_activated_frame(p, id, &frame, capture_constructor_this);
            Ok((frame, result))
        })?;
        self.retire_user_frame(frame, result, capture_constructor_this)
    }

    /// Runs the activation `frame` of function `id` to completion: in its lane when the lane runs the call, else in
    /// the general loop. A constructor that captures its receiver runs in the general loop only.
    fn run_activated_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        frame: &FrameHandle<Live>,
        capture_constructor_this: bool,
    ) -> Result<FrameOutcome, JsError> {
        let view = if capture_constructor_this {
            std::ptr::null()
        } else {
            self.entered_lane_view(p, id)
        };
        // SAFETY: `view` is the entry's lane view, live for this call (`entered_lane_view`).
        if unsafe { Self::runs_call_in_lane(view) } {
            let cursor = self.entry_cursor(p, id, view);
            self.run_frame_from_lane(p, frame.index(), &cursor, 0)
        } else {
            self.run_frame_general(p, frame.index())
        }
    }

    /// The cursor of a call of function `id` of the active program `p` that enters `view`, a
    /// lane that runs it, at its first instruction.
    pub(in crate::vm) fn entry_cursor(
        &self,
        p: &ResidualProgram,
        id: u32,
        view: *const crate::vm::engine_types::LaneView,
    ) -> GeneralCodeCursor {
        let body = p.function(id as usize);
        GeneralCodeCursor {
            program: self.active.program,
            function: id,
            code: body.code.as_ptr(),
            wide: body.wide.as_ptr(),
            decoded: if !view.is_null() && p.kind == crate::bytecode::ProgramKind::Wasm {
                std::ptr::null()
            } else {
                body.decoded
                    .on_entry(&body.code, &body.wide)
                    .map_or(std::ptr::null(), <[WideInstruction]>::as_ptr)
            },
            lane: view,
            back_edges: None,
        }
    }

    /// Retire the innermost frame, a user activation that ran to `result` on the native
    /// stack, and yield its outcome; a constructor's with its receiver when
    /// `capture_constructor_this`.
    #[inline(always)]
    pub fn complete_user_frame(
        &mut self,
        result: Result<FrameOutcome, JsError>,
        capture_constructor_this: bool,
    ) -> Result<FrameOutcome, JsError> {
        // The lane callback sites reach the innermost frame without a push result in hand.
        let live = FrameHandle::pushed(self.frames.len() - 1);
        self.retire_user_frame(live, result, capture_constructor_this)
    }

    /// Retires the live activation `live`, the innermost frame, which ran to `result` on the native stack. Its
    /// handle is consumed here, so the frame is popped and pooled exactly once.
    pub fn retire_user_frame(
        &mut self,
        live: FrameHandle<Live>,
        result: Result<FrameOutcome, JsError>,
        capture_constructor_this: bool,
    ) -> Result<FrameOutcome, JsError> {
        let mut frame = live.retire(&mut self.frames);
        self.deactivate_frame(&mut frame, &result);
        match result? {
            FrameOutcome::Complete(value) => {
                let outcome = if capture_constructor_this {
                    FrameOutcome::ConstructComplete {
                        value,
                        this: frame.this,
                    }
                } else {
                    FrameOutcome::Complete(value)
                };
                self.pool_frame(frame);
                Ok(outcome)
            }
            FrameOutcome::ConstructComplete { .. } => Err(self.pool_escaped_constructor(frame)),
            FrameOutcome::Suspend(suspended @ Suspended::Await { .. }, _) => {
                Ok(FrameOutcome::Suspend(suspended, Some(frame)))
            }
            FrameOutcome::Suspend(Suspended::Yield { .. }, _) => {
                Err(JsError("yield requires generator continuation".into()))
            }
            FrameOutcome::ParameterInitializationComplete => Err(JsError(
                "unexpected generator parameter initialization boundary".into(),
            )),
        }
    }

    /// Pools the frame of a constructor completion that escaped its activation, and yields the error for it.
    #[cold]
    #[inline(never)]
    fn pool_escaped_constructor(&mut self, frame: Box<Frame>) -> JsError {
        self.pool_frame(frame);
        JsError("nested constructor completion escaped its activation".into())
    }

    /// The frame of an activation of `id` bound and left unrun, off the frame stack, as a suspension
    /// at its first instruction holds it: what an owner keeps to start in a lane run
    /// (`Vm::start_root_job`).
    pub(in crate::vm) fn unstarted_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        context: CallOrigin,
    ) -> Result<Box<Frame>, JsError> {
        self.unstarted_frame_with(p, id, parent, this, &[], context)
    }

    /// `unstarted_frame` bound with the values `args` passed.
    pub(in crate::vm) fn unstarted_frame_with(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallOrigin,
    ) -> Result<Box<Frame>, JsError> {
        let live = self.activate_user_frame(p, id, parent, this, args, context)?;
        let mut frame = live.retire(&mut self.frames);
        frame.with_objects = self.with_stack.split_off(frame.with_base);
        Ok(frame)
    }

    /// The frame a frameless lane activation of `id` stands for (`ScriptActivation`): the
    /// activation its call would have pushed with the same callee, receiver and `passed`
    /// arguments, holding the activation's current registers.
    #[allow(clippy::too_many_arguments)]
    pub fn push_script_frame_with_registers(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        env: Value,
        this: Value,
        context: CallOrigin,
        passed: &[Value],
        registers: &[Value],
    ) -> FrameHandle<Live> {
        #[cfg(any(test, feature = "test-support"))]
        super::super::activation::note_frame_made();
        // The receiver is already coerced and the body binds no `arguments` object, so
        // activation cannot fail; the registers below replace what it placed in them.
        let callee = self
            .activate_user_frame(p, id, env, this, passed, context)
            .expect("a frameless activation's frame activates without error");
        self.frames[callee.index()].registers.copy_from_slice(registers);
        callee
    }

    /// The frame `push_script_frame_with_registers` would push for a plain activation of `id`
    /// (`Function::plain_activation`), made off the frame stack as `unstarted_frame_with`
    /// detaches one: bound as `activate_plain_frame` binds it, with the `with` objects it
    /// would push held by the frame, and `registers` moved into its file once rather than
    /// over the values activation filled and placed. `None` for any other function, which
    /// takes the push.
    pub fn detached_plain_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        (env, this): (Value, Value),
        context: CallOrigin,
        (passed, registers): (&[Value], &[Value]),
    ) -> Option<Box<Frame>> {
        let function = &p.function(id as usize);
        if id == super::super::ROOT_FUNCTION_ID || !function.plain_activation(p) {
            return None;
        }
        #[cfg(any(test, feature = "test-support"))]
        super::super::activation::note_frame_made();
        self.promote_tier0_if_due(self.active.program, p, id);
        self.count_activation(p, id);
        // The receiver is already coerced, so binding it cannot fail.
        let this = self
            .lexical_activation_this(function, env, this)
            .expect("a frameless activation's receiver binds");
        let mut frame = self.pooled_frame();
        self.bind_detached_frame(p, &mut frame, id, function, (env, this), context, passed);
        frame.adopt_registers(function, registers);
        Some(frame)
    }

    /// Places a plain activation's frame of `id` at its function's start in the active program,
    /// with environment `env` and bound receiver `this`: the placement of `activate_plain_frame`
    /// and of a detached frame (`detached_plain_frame`).
    pub(super) fn place_plain_frame(
        &self,
        frame: &mut Frame,
        id: u32,
        (env, this): (Value, Value),
    ) {
        frame.place(id, self.active.program, env, this, self.with_stack.len(), self.enter_region());
        frame.fixed_this = this_is_fixed(false, this);
    }

    /// Pushes the `with` objects an activation of `function` inherits from its environment `env`.
    #[inline(always)]
    pub(super) fn push_inherited_with_scopes(
        &mut self,
        env: Value,
        function: &crate::bytecode::Function,
        kind: crate::bytecode::ProgramKind,
    ) {
        if let Some(objects) =
            self.captured_with_objects_for_function(env, function.inherited_with_scope, kind)
        {
            self.with_stack.extend(objects);
        }
    }
}
