//! Interpreter frames: frame environments.

use super::*;

impl Vm {
    /// A frame from the pool, or a fresh one; its fields are set by activation.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn pooled_frame(&mut self) -> Box<Frame> {
        self.reuse
            .frames
            .pop()
            .unwrap_or_else(|| self.empty_frame())
    }

    pub fn promote_frame_environment(&mut self, frame: usize) -> Value {
        if self.frames[frame].captured {
            return self.frames[frame].env;
        }
        let state = &mut *self.frames[frame];
        let (mut locals, bindings) = (
            std::mem::take(&mut state.locals),
            std::mem::take(&mut state.dynamic_bindings),
        );
        let (program, function, parent) = (state.program, state.function, state.env);
        let (env, _) = self.promoted_environment(parent, program, function, &mut locals, bindings);
        // A root's promoted environment is the one its written-once slots are read from (`root_environment`).
        if function == super::super::ROOT_FUNCTION_ID {
            self.programs.note_root_environment(program, env);
        }
        // The locals' buffer stays with the frame for its next activation.
        let state = &mut *self.frames[frame];
        state.locals = locals;
        state.env = env;
        state.captured = true;
        env
    }

    /// The environment under `parent` an activation of `function` of `program` makes of its
    /// `locals` when a closure first captures them, with its slot storage: it copies the slots it
    /// captures out of the locals, which read as deleted from now on, and takes over the
    /// activation's implicit `bindings`.
    pub(in crate::vm) fn promoted_environment(
        &mut self,
        parent: Value,
        program: ProgramId,
        function: u32,
        locals: &mut Vec<Value>,
        bindings: Vec<(Atom, Value)>,
    ) -> (Value, crate::heap::EnvironmentRun) {
        let code = self.programs.get(program);
        let selective = code
            .as_ref()
            .and_then(|code| code.function_get(function as usize))
            .and_then(|function| function.selective_capture_slots.as_deref());
        let slots = captured_slots(locals, selective, &mut self.heap.environment_runs);
        let scope = self.heap.intern_scope(crate::heap::EnvironmentScope {
            program: Some(program.raw()),
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: bindings.into(),
            with_objects: Box::default(),
        });
        self.heap.alloc_environment(parent, function, slots, scope)
    }

    pub fn clone_frame_environment(
        &mut self,
        frame: usize,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
    ) -> Result<(), JsError> {
        if !self.frames[frame].captured {
            return Ok(());
        }
        let (source, program, function) = (
            self.frames[frame].env,
            self.frames[frame].program,
            self.frames[frame].function,
        );
        self.frames[frame].env =
            self.iteration_environment(source, program, function, fresh, reset)?;
        Ok(())
    }

    /// The environment whose dynamic bindings a copy of `source` shares: `None` when `source` holds none
    /// and its function's names all resolve statically (so the copy keeps an unboxed scope of its own).
    /// A copy shares the activation's dynamic bindings with it: its implicit `this` and `new.target` and
    /// any a direct eval declares. A function whose names all resolve statically has no direct eval, so an
    /// activation holding none now never will, and its copies keep an unboxed scope of their own.
    fn copy_binding_owner(
        &self,
        source: Value,
        program: ProgramId,
        function: u32,
    ) -> Result<Option<Value>, JsError> {
        let never_binds_dynamically = self
            .heap
            .environment_bindings(source)
            .is_some_and(Vec::is_empty)
            && self.programs.residual(program).is_some_and(|p| {
                p.function_get(function as usize)
                    .is_some_and(|function| function.names_resolve_statically(p))
            });
        if never_binds_dynamically {
            return Ok(None);
        }
        self.heap
            .environment_binding_owner(source)
            .map(Some)
            .ok_or_else(|| JsError("invalid environment clone owner".into()))
    }

    /// The copy of `source`, the captured environment of an activation of `function` of
    /// `program`, that a `CloneEnv` of a loop iteration makes: its `fresh` slots own their
    /// current values, its `reset` slots own `undefined`, and every other slot stays shared
    /// with the binding's owner, so closures of earlier iterations and the activation keep
    /// seeing one binding (`EnvironmentRuns::commit`). A frame's and an environment
    /// activation's window's clones (`clone_environment_of`) are this one copy.
    pub fn iteration_environment(
        &mut self,
        source: Value,
        program: ProgramId,
        function: u32,
        fresh: &[u16],
        reset: crate::bytecode::Resets<'_>,
    ) -> Result<Value, JsError> {
        let plan = self
            .heap
            .clone_environment_slots(source, fresh, reset)
            .ok_or_else(|| JsError("invalid environment clone slots".into()))?;
        let owner = self.copy_binding_owner(source, program, function)?;
        let Some(record) = self.heap.environment(source) else {
            return Err(JsError("invalid environment clone".into()));
        };
        let (parent, function, source_scope) = (record.parent, record.function, record.scope);
        let scope_ref = iteration_scope(&mut self.heap, source_scope, owner);
        let slots = self.heap.environment_runs.commit(plan);
        Ok(self
            .heap
            .alloc_environment(parent, function, slots, scope_ref)
            .0)
    }

    pub(in crate::vm) fn deactivate_frame(
        &mut self,
        frame: &mut Frame,
        outcome: &Result<FrameOutcome, JsError>,
    ) {
        match outcome {
            Ok(FrameOutcome::Suspend(..)) => {
                // Without `with` scopes the activation entered, its (empty) list stays.
                if self.with_stack.len() > frame.with_base {
                    frame.with_objects = self.with_stack.split_off(frame.with_base);
                }
            }
            _ => {
                self.leave_region(frame.region_base);
                self.finish_frame_scopes(frame);
            }
        }
    }

    /// The retirement of a frame that returned `value` to its pending call of `completion`, which
    /// the general loop's return and the lane's return of a VM frame
    /// (`return_script_frame_in_lane`) both make: a generator's activation finishes its step,
    /// stopped as `stop` says (returned where `None`), and its result is the call's value; any
    /// other frame ends its scopes and goes back to the pool, its value unchanged. True where a
    /// generator's step finished, which may have allocated.
    pub fn retire_returned_frame(
        &mut self,
        callee: FrameHandle<Live>,
        completed: Box<Frame>,
        completion: &mut CallCompletion,
        value: Value,
        stop: Option<super::super::generator::MaterializedStop>,
    ) -> (Value, bool) {
        callee.retire();
        match completion.take_generator() {
            Some(resume) => {
                let stop = stop.unwrap_or(super::super::generator::MaterializedStop::Returned);
                (
                    self.finish_materialized_generator_step(completed, resume, value, stop),
                    true,
                )
            }
            None => {
                self.leave_region(completed.region_base);
                self.finish_frame_scopes(&completed);
                self.pool_frame(completed);
                (value, false)
            }
        }
    }

    /// Drops the `with` scopes a finished (not suspended) activation entered.
    #[inline(always)]
    pub fn finish_frame_scopes(&mut self, frame: &Frame) {
        self.with_stack.truncate(frame.with_base);
    }

    /// Return a Wasm frame the lane pushed to the pool: its live handle is consumed.
    #[inline(always)]
    pub fn retire_wasm_frame(&mut self, callee: FrameHandle<Live>) {
        callee.retire();
        let frame = self.frames.pop().expect("pending frame is active");
        self.finish_frame_scopes(&frame);
        self.pool_frame(frame);
    }

    pub fn pool_frame(&mut self, frame: impl Into<Box<Frame>>) {
        let mut frame = frame.into();
        Self::recycle_frame(&mut frame);
        self.reuse.frames.push(frame);
    }

    /// Empties a finished frame's appendable buffers and drops its callee for reuse, bounding
    /// what the buffers retain. Every activation sets legacy argument reflection and
    /// `fixed_this` itself.
    #[quench_macros::test_visible]
    #[inline]
    pub(in crate::vm) fn recycle_frame(frame: &mut Frame) {
        frame.context = CallContext::Internal;
        frame.js_jit_interpreter_started = None;
        frame.original_arguments.clear();
        frame.with_objects.clear();
        frame.dynamic_bindings.clear();
        frame.active_iterators.clear();
        let retained = frame
            .original_arguments
            .capacity()
            .max(frame.locals.capacity())
            .max(frame.registers.capacity())
            .max(frame.dynamic_bindings.capacity());
        if retained > RETAINED_FRAME_VALUES {
            Self::shrink_frame_buffers(frame);
        }
    }

    /// Bounds what a pooled frame's buffers retain after an unusually large activation.
    #[cold]
    #[inline(never)]
    pub(super) fn shrink_frame_buffers(frame: &mut Frame) {
        frame.original_arguments.shrink_to(RETAINED_FRAME_VALUES);
        if frame.locals.capacity() > RETAINED_FRAME_VALUES {
            frame.locals.clear();
            frame.locals.shrink_to(RETAINED_FRAME_VALUES);
        }
        if frame.registers.capacity() > RETAINED_FRAME_VALUES {
            frame.registers.clear();
            frame.registers.shrink_to(RETAINED_FRAME_VALUES);
        }
        frame.initialized_registers = frame.initialized_registers.min(frame.registers.len());
        frame.dynamic_bindings.shrink_to(RETAINED_FRAME_VALUES);
    }
}

/// The scope of an iteration copy of the environment whose scope is `source`, sharing the dynamic
/// bindings of `owner` (owning none when `None`). A scope that names only its program stays
/// shared, with nothing built.
fn iteration_scope(
    heap: &mut crate::heap::Heap,
    source: crate::heap::EnvironmentScopeRef,
    owner: Option<Value>,
) -> crate::heap::EnvironmentScopeRef {
    let view = heap.scope_view(source);
    if let (None, Some(program)) = (owner, view.program())
        && names_only_program(view)
    {
        return crate::heap::EnvironmentScopeRef::of_program(program);
    }
    let scope = general_iteration_scope(view, owner);
    heap.intern_scope(scope)
}

/// Whether `scope` holds nothing but its program and dynamic bindings: no root eval scope, no
/// binding site and no `with` object.
fn names_only_program(scope: crate::heap::ScopeView<'_>) -> bool {
    !scope.root_eval_scope() && scope.binding_site_pc().is_none() && scope.with_objects().is_empty()
}

/// `iteration_scope` of a scope that carries more than its program: cold, since only a loop under
/// a `with`, a direct eval's scope or an activation holding dynamic bindings makes one.
#[cold]
fn general_iteration_scope(
    scope: crate::heap::ScopeView<'_>,
    owner: Option<Value>,
) -> crate::heap::EnvironmentScope {
    crate::heap::EnvironmentScope {
        program: scope.program(),
        root_eval_scope: scope.root_eval_scope(),
        binding_site_pc: scope.binding_site_pc(),
        dynamic_bindings: owner.map_or_else(
            || crate::heap::EnvironmentBindings::Owned(Vec::new()),
            crate::heap::EnvironmentBindings::Shared,
        ),
        with_objects: scope.with_objects().into(),
    }
}
