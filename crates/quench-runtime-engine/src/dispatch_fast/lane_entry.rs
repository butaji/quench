//! Lane entry: the lane activation-freeze predicates and the lane entry points that admit a program into the lane.

use super::*;

// The lane holds 64-bit payloads only in place (`Value::from_bits64`): a
// boxed operand or a result that needs a box leaves the lane, and the
// general loop, which boxes, runs the instruction. The handlers then make
// no calls.

#[quench_macros::ext(DispatchFastVm2)]
impl Vm {
    /// Make the lane's activations VM frames, innermost last, each with the
    /// pending call its push would have recorded; the lane continues in the
    /// innermost one. The bottom caller is the lane run's VM frame.
    /// Whether a lane may call `native` (the function `callee`) beside its activations
    /// (`Native::runs_beside_activations`, `Host::host_function_runs_beside_activations`).
    fn runs_beside_activations(&self, native: Native, callee: Value) -> bool {
        if native != Native::HostFunction {
            return native.runs_beside_activations();
        }
        let Some(index) = self
            .function_record(callee)
            .and_then(|function| self.host_operation_index(function.env))
        else {
            return false;
        };
        self.host
            .host_function_runs_beside_activations(index as usize)
    }

    /// Whether `native` called on `receiver` runs beside activations as the natives of
    /// `runs_beside_activations` do: `%IteratorPrototype%.next` of an array, string, map or set
    /// iterator, whose step reads its source alone. A generator's step resumes its frame and an
    /// iterator helper's may step one, so those take frames first.
    fn steps_beside_activations(&self, native: Native, receiver: Value) -> bool {
        use quench_runtime::tier_surface::IteratorKind;
        native == Native::IteratorNext
            && self
                .heap_reads()
                .iterator(receiver)
                .is_some_and(|iterator| {
                    matches!(
                        iterator.kind(),
                        IteratorKind::Array
                            | IteratorKind::ArrayKeys
                            | IteratorKind::ArrayValues
                            | IteratorKind::ArrayEntries
                            | IteratorKind::String
                            | IteratorKind::MapKeys
                            | IteratorKind::MapValues
                            | IteratorKind::MapEntries
                            | IteratorKind::SetValues
                            | IteratorKind::SetEntries
                    )
                })
    }

    /// Whether the innermost lane activation runs over a suspended frame's record (a generator's
    /// or an async function's window, or one a direct eval gave a record): leaving the lane boxes
    /// that record's state as a frame, which a call waiting for its callee's view would do. The
    /// innermost is the caller deciding; a window further out only tunes when a callee lowers.
    pub(crate) fn runs_windows_in_lane(&self) -> bool {
        self.lane_stack
            .top_frame()
            .and_then(|frame| frame.script())
            .is_some_and(|script| !script.record.is_null())
    }

    /// Whether `callee` is a native that runs beside a lane's activations
    /// (`runs_beside_activations`), which a call made while they stay frameless may make
    /// without making them frames.
    pub(crate) fn callee_runs_beside_activations(&self, callee: Value) -> bool {
        match self.function_record(callee).map(FunctionRecord::kind) {
            Some(FunctionKind::Native(native)) => self.runs_beside_activations(native, callee),
            _ => false,
        }
    }

    /// Whether the activations of a lane native call deferred beside them (`lane_deferred`)
    /// run a function of `program`: the innermost runs its lane context's program, and each
    /// names its caller's, the outermost's being a frame's.
    pub(crate) fn deferred_activations_run(&self, program: ProgramId) -> bool {
        let Some(DeferredLaneCall { cx, .. }) = &self.lane.deferred else {
            return false;
        };
        // SAFETY: the deferred call's lane runs, so its context lives.
        let innermost = unsafe { (*cx.cast::<LaneContext>()).program };
        innermost == program
            || self
                .lane_stack
                .frames()
                .any(|activation| activation.caller_program() == program)
    }

    /// Make a deferred lane native call's activations frames (`DeferredLaneCall`), as
    /// `call_native_in_lane` would have before calling: at every point that observes the frame
    /// stack while a native runs, which guest code, a stack capture and a collection do. Its
    /// context is the deferred call's; the frames are `materialize_lane_activations`'s.
    #[inline(always)]
    pub(crate) fn materialize_deferred_lane(&mut self) {
        if let Some(DeferredLaneCall { cx, .. }) = self.lane.deferred {
            // SAFETY: the deferred call's lane runs, so its context lives.
            unsafe { self.materialize_lane_activations(cx.cast::<LaneContext>()) };
        }
    }

    /// Whether `program` runs in the lane when dynamic execution is allowed:
    /// Wasm always, JavaScript where it and the VM are specialized. A lane run keeps its program and the VM's specialization, so the
    /// lane's field caches (`Vm::primary_own_field_hit` and its kin) need not test them.
    pub(crate) fn specialized_operations_enabled(&self, program: &ResidualProgram) -> bool {
        program.kind == quench_runtime::bytecode::ProgramKind::Wasm
            || (self.specialized && program.specialized)
    }

    /// Whether the lane may run program `id`: every program in a dynamic build, else one with a loaded AOT image.
    /// Whether program `id` has a loaded AOT image, whose bodies the lane runs and views derive from (`ahead_images`).
    pub(crate) fn holds_ahead_image(&self, id: ProgramId, code: &ResidualProgram) -> bool {
        self.programs.ahead_images(id, code).is_some()
    }

    pub(crate) fn may_run_in_lane(&self, id: ProgramId, code: &ResidualProgram) -> bool {
        self.execution.interprets()
            || self.holds_ahead_image(id, code)
    }

    /// Whether an AOT image's bodies run where the lane enters them: with lane bodies, or as the only code.
    pub(crate) fn images_run_in_lane(&self) -> bool {
        self.programs.js_jit_lane_methods_enabled()
            || !self.execution.interprets()
    }

    pub(crate) fn admits_in_lane(&self, id: ProgramId, code: &ResidualProgram) -> bool {
        self.may_run_in_lane(id, code) && self.specialized_operations_enabled(code)
    }

    /// The lane view a hot loop of `function` runs with (`Vm::note_back_edge`), or null.
    pub(crate) fn hot_loop_lane_view(&self, program: ProgramId, function: u32) -> *const LaneView {
        self.view_any_in_lane(program, function)
            .unwrap_or(std::ptr::null())
    }

    /// The lane view of `function`, derived on first use.
    pub(crate) fn view_any_in_lane(
        &self,
        program: ProgramId,
        function: u32,
    ) -> Option<*const LaneView> {
        let code = self.programs.residual(program)?;
        if !self.execution.runs_lane || !self.may_run_in_lane(program, code) {
            return None;
        }
        let image = self.holds_ahead_image(program, code);
        self.programs
            .view_in_lane(program, function, |code, constants, kind, typed, live, sites| {
                crate::ahead_runner::view_in_lane(
                    self, function, code, constants, kind, typed, live, sites, image,
                    &|pc| self.site_placement(program, function, pc),
                    &|columns| self.queue_placements(program, function, columns),
                )
            })
    }
}
