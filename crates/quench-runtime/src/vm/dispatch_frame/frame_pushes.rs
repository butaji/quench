//! Interpreter frames: frame pushes.

use super::*;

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

/// Binds a Wasm activation's locals: the parameters where the function keeps them, every other local
/// undefined. Each slot is written once.
#[inline]
fn bind_wasm_locals(frame: &mut Frame, function: &crate::bytecode::Function, arguments: &[Value]) {
    let local_arguments = &arguments[..arguments
        .len()
        .min(usize::from(function.local_parameter_count()))];
    frame.locals.clear();
    if function.locals != 0 {
        frame.locals.extend_from_slice(local_arguments);
        frame
            .locals
            .resize(usize::from(function.locals), Value::UNDEFINED);
    }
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
        let interprets = self.execution_mode.allows_dynamic_execution();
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

    /// Counts a backward jump of `cursor`'s activation in the general path over `span`
    /// instructions; at `HOT_LOOP_BACK_EDGES` of them, once their spans repay a view
    /// (`HotLoop`), its function's lane view is derived, which the lane enters at the loop's
    /// next instruction.
    #[inline(always)]
    pub(super) fn note_back_edge(&self, cursor: &mut GeneralCodeCursor, span: usize) {
        let Some(hot) = cursor.back_edges.as_mut() else {
            return;
        };
        hot.taken = hot.taken.saturating_add(1);
        hot.work = hot
            .work
            .saturating_add(u32::try_from(span).unwrap_or(u32::MAX));
        if hot.taken >= HOT_LOOP_BACK_EDGES && hot.work >= hot.due {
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

    pub(super) fn take_construction_target(&mut self, context: CallContext) -> Option<Value> {
        let target = self.construct_target?;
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
        context: CallContext,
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
        context: CallContext,
    ) -> Result<FrameOutcome, JsError> {
        self.run_user_frame(p, id, parent, this, args, context, false)
    }

    pub(in crate::vm) fn call_user_construct_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        args: &[Value],
        context: CallContext,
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
    ) -> Result<crate::stack::GuestCallGuard, JsError> {
        let caller = &self.frames[caller];
        let arguments_base = usize::from(arguments.base);
        let arguments: *const [Value] =
            &caller.registers[arguments_base..arguments_base + usize::from(arguments.count)];
        let env = caller.env;
        // SAFETY: the caller's registers stay in place while the callee's frame is filled.
        self.push_wasm_frame_over(p, id, env, unsafe { &*arguments })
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
    ) -> Result<crate::stack::GuestCallGuard, JsError> {
        // An in-loop activation grows the frame stack, not the native stack, so it counts
        // against the live guest-call budget.
        let function = &p.function(id as usize);
        let frame_storage_bytes = (usize::from(function.locals) + usize::from(function.registers))
            .saturating_mul(std::mem::size_of::<Value>());
        let call_guard = crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .map_err(|crate::stack::StackExhausted| Self::wasm_call_stack_exhausted())?;
        let program = self.active_program;
        let with_base = self.with_stack.len();
        let mut frame = self.pooled_frame();
        bind_wasm_locals(&mut frame, function, arguments);
        frame.prepare_wasm_registers(function, arguments);
        frame.place(id, program, env, Value::UNDEFINED, with_base);
        frame.context = CallContext::Internal;
        frame.fixed_this = false;
        self.frames.push(frame);
        Ok(call_guard)
    }

    /// Activate a Wasm function whose registers already hold `registers`:
    /// a lane activation becoming a frame. Its environment is the caller's.
    pub fn push_wasm_frame_with_registers(
        &mut self,
        p: &ResidualProgram,
        env: Value,
        id: u32,
        registers: &[Value],
    ) -> crate::stack::GuestCallGuard {
        let function = p.function(id as usize);
        debug_assert_eq!(function.locals, 0);
        let frame_storage_bytes =
            usize::from(function.registers).saturating_mul(std::mem::size_of::<Value>());
        // Lane admission reserves these bytes before it stores the activation. Materializing
        // the lane transfers that reservation to the frame's weighted guest-call guard.
        let call_guard = crate::stack::GuestCallGuard::enter_with_storage(frame_storage_bytes)
            .expect("lane Wasm activation storage was admitted before materialization");
        let program = self.active_program;
        let with_base = self.with_stack.len();
        let mut frame = self.pooled_frame();
        frame.locals.clear();
        frame.registers.clear();
        frame.registers.extend_from_slice(registers);
        frame.initialized_registers = frame.initialized_registers.max(registers.len());
        frame.place(id, program, env, Value::UNDEFINED, with_base);
        frame.context = CallContext::Internal;
        frame.fixed_this = false;
        self.frames.push(frame);
        call_guard
    }

    pub(in crate::vm) fn empty_frame(&self) -> Box<Frame> {
        Box::new(Frame::empty(self.active_program, self.with_stack.len()))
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
        context: CallContext,
    ) -> Result<crate::stack::GuestCallGuard, JsError> {
        self.activate_user_frame(p, id, parent, this, args, context)?;
        // An in-loop activation grows the frame stack, not the native stack, so it counts
        // against the live guest-call budget rather than a native transition.
        crate::stack::GuestCallGuard::enter()
            .map_err(|crate::stack::StackExhausted| self.unwind_exhausted_push(p))
    }

    /// Pops an in-loop activation the guest-call budget refused and yields the error.
    #[cold]
    #[inline(never)]
    pub(super) fn unwind_exhausted_push(&mut self, p: &ResidualProgram) -> JsError {
        let outcome = Err(self.guest_exhaustion_error(p.kind));
        let mut frame = self.frames.pop().unwrap();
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
        context: CallContext,
        capture_constructor_this: bool,
    ) -> Result<FrameOutcome, JsError> {
        // Some VM entry paths (notably host callbacks and nested eval) still
        // execute a user function by recursively entering `run_user_frame`
        // instead of pushing it onto the active dispatch loop. Count those
        // activations against the same guest budget so a small Node
        // `--stack_size` cannot exhaust the native worker stack first.
        let _call_guard = crate::stack::GuestCallGuard::enter()
            .map_err(|crate::stack::StackExhausted| self.guest_exhaustion_error(p.kind))?;
        let frame_index = self.activate_user_frame(p, id, parent, this, args, context)?;
        let view = if capture_constructor_this {
            std::ptr::null()
        } else {
            self.entered_lane_view(p, id)
        };
        let result = if Self::runs_call_in_lane(view) {
            let cursor = self.entry_cursor(p, id, view);
            self.run_frame_from_lane(p, frame_index, &cursor, 0)
        } else {
            self.run_frame_general(p, frame_index)
        };
        self.complete_user_frame(result, capture_constructor_this)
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
            program: self.active_program,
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
        let mut frame = self.frames.pop().unwrap();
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
            FrameOutcome::ConstructComplete { .. } => Err(self.escaped_construct_frame(frame)),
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
    fn escaped_construct_frame(&mut self, frame: Box<Frame>) -> JsError {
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
        context: CallContext,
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
        context: CallContext,
    ) -> Result<Box<Frame>, JsError> {
        self.activate_user_frame(p, id, parent, this, args, context)?;
        let mut frame = self.frames.pop().expect("the activation pushed a frame");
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
        context: CallContext,
        passed: &[Value],
        registers: &[Value],
    ) {
        #[cfg(any(test, feature = "test-support"))]
        super::super::activation::note_frame_made();
        // The receiver is already coerced and the body binds no `arguments` object, so
        // activation cannot fail; the registers below replace what it placed in them.
        self.activate_user_frame(p, id, env, this, passed, context)
            .expect("a frameless activation's frame activates without error");
        let frame = self
            .frames
            .last_mut()
            .expect("the activation pushed a frame");
        frame.registers.copy_from_slice(registers);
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
        context: CallContext,
        (passed, registers): (&[Value], &[Value]),
    ) -> Option<Box<Frame>> {
        let function = &p.function(id as usize);
        if id == super::super::ROOT_FUNCTION_ID || !function.plain_activation(p) {
            return None;
        }
        #[cfg(any(test, feature = "test-support"))]
        super::super::activation::note_frame_made();
        self.promote_tier0_if_due(p, id);
        self.profile
            .function(self.active_program.raw(), id as usize);
        // The receiver is already coerced, so binding it cannot fail.
        let this = self
            .lexical_activation_this(function, env, this)
            .expect("a frameless activation's receiver binds");
        let mut frame = self.pooled_frame();
        self.bind_detached_frame(p, &mut frame, id, function, (env, this), context, passed);
        frame.adopt_registers(function, registers);
        Some(frame)
    }

    /// Binds the frame of a detached plain activation of `function` (`id`) as `activate_plain_frame` binds
    /// one: its locals and invocation, its placement at `(env, this)`, the `with` objects it inherits and
    /// its construction target.
    #[allow(clippy::too_many_arguments)]
    fn bind_detached_frame(
        &mut self,
        p: &ResidualProgram,
        frame: &mut Frame,
        id: u32,
        function: &crate::bytecode::Function,
        (env, this): (Value, Value),
        context: CallContext,
        passed: &[Value],
    ) {
        let local_count = if function.call_plan(p).addresses_locals {
            usize::from(function.locals)
        } else {
            0
        };
        frame.reset_locals_undefined(local_count);
        self.initialize_frame_invocation(p, frame, function, context, passed);
        self.place_plain_frame(frame, id, (env, this));
        frame.with_objects =
            self.captured_with_objects_for_function(env, function.inherited_with_scope, p.kind);
        // A `new.target` set for this activation has no observable binding to land in.
        if self.take_construction_target(context).is_some() {
            frame.context = frame.context.constructed();
        }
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
        frame.place(id, self.active_program, env, this, self.with_stack.len());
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
        if self.with_scope_entered {
            self.with_stack
                .extend(self.captured_with_objects_for_function(
                    env,
                    function.inherited_with_scope,
                    kind,
                ));
        }
    }
}
