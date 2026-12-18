//! Interpreter frames: frame pushes.

use super::*;
use crate::bytecode::LoopDemand;

mod frame_bindings;
mod wasm_frames;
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
        // A script lane can borrow the expansion of this interpreted entry.
        // Wasm decides first whether it will run entirely from lane records.
        let wasm = program.kind == crate::bytecode::ProgramKind::Wasm;
        let demand = if admitted {
            self.execution.loop_demand(program.kind)
        } else {
            LoopDemand::AtEntry
        };
        let mut decoded = if interprets && !wasm {
            function_code.interpreter_entry(demand)
        } else {
            None
        };
        let view = if admitted {
            self.entry_lane_view(program_id, function)
        } else {
            std::ptr::null()
        };
        if interprets && wasm && view.is_null() {
            decoded = function_code.interpreter_entry(demand);
        }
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

    /// An observed hot edge can pay for a local proof before it pays for
    /// a view of the whole function. Both executions return at the header.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn note_back_edge(&mut self, s: &mut GeneralLoop<'_>, latch: usize) {
        let cursor = &mut s.cursor;
        let Some(hot) = cursor.back_edges.as_mut() else {
            return;
        };
        let span = latch + 1 - s.pc;
        hot.work = hot.work.saturating_add(u32::try_from(span).unwrap_or(u32::MAX));
        let paid = hot.work >= hot.due;
        let edge = TakenBackEdge { function: cursor.function, header: s.pc as u32 };
        if !self.programs.loop_back_edge_due(cursor.program, edge) {
            return;
        }
        if let Some(spent) = self.repeat_packed_edge(s, latch) {
            crate::clock::note_backedges(spent);
            return;
        }
        if paid {
            s.cursor.back_edges = None;
            s.cursor.lane = self.hot_loop_lane_view(s.cursor.program, s.cursor.function);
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
                body.interpreter_entry(LoopDemand::AtEntry)
                    .map_or(std::ptr::null(), <[WideInstruction]>::as_ptr)
            },
            lane: view,
            back_edges: None,
        }
    }

    /// Retire the innermost frame, a user activation that ran to `result` on the native
    /// stack, and yield its outcome; a constructor's with its receiver when
    /// `capture_constructor_this`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        self.restore_derived_frame_this(p, id, callee.index(), this);
        callee
    }

    /// Restores the initialized `this` receiver and its observable `lexical_this` binding on a
    /// materialized derived constructor frame whose `super()` already bound `this` in the lane.
    fn restore_derived_frame_this(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        frame_index: usize,
        this: Value,
    ) {
        if !p.function(id as usize).kind.derived() || this.is_deleted() {
            return;
        }
        let atom = self.atom.runtime.lexical_this;
        let frame = &mut self.frames[frame_index];
        frame.this = this;
        frame.fixed_this = true;
        if let Some((candidate, bound)) = frame.dynamic_bindings.last_mut()
            && *candidate == atom
        {
            *bound = this;
        }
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
        self.begin_activation(p, id);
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
