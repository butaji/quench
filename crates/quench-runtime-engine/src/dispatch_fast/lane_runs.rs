//! Lane runs: the entries that run a lane body on a call and the native and deferred callbacks it admits.

use super::*;

#[quench_macros::ext(DispatchFastVm6)]
impl Vm {
    /// The lane view a general-loop entry of `function` runs with, or null when it runs
    /// without one (`ProgramStore::entry_lane_view`).
    pub(crate) fn entry_lane_view(&self, program: ProgramId, function: u32) -> *const LaneView {
        let Some(code) = self.programs.residual(program) else {
            return std::ptr::null();
        };
        if !self.execution.runs_lane || !self.may_run_in_lane(program, code) {
            return std::ptr::null();
        }
        // A Wasm function that may loop, or one of a program with an AOT image, gets its view at entry; any
        // other derives it once a loop turns hot (`Vm::note_back_edge`).
        let wasm = code.kind == quench_runtime::bytecode::ProgramKind::Wasm;
        let image = self.programs.ahead_images(program, code).is_some();
        self.programs
            .entry_lane_view(
                program,
                function,
                |code| image || wasm && may_loop(code),
                |code, constants, kind, live, sites| {
                    crate::ahead_runner::view_in_lane(
                        self, function, code, constants, kind, live, sites, image,
                    )
                },
            )
            .unwrap_or(std::ptr::null())
    }

    /// Whether a lane run of `program` credits its functions' loop work: a Wasm program in
    /// compiled execution without an eager artifact (selective tiering) promotes its functions
    /// one by one, by calls and by loop work.
    fn credits_backedges_in_lane(&self, code: &ResidualProgram, program: ProgramId) -> bool {
        code.kind == quench_runtime::bytecode::ProgramKind::Wasm
            && self.execution.mode.compiles()
            && matches!(self.programs.compiled(program), Some(None))
            && self.programs.wasm_module_selective(program)
    }

    /// Whether the instruction at `pc` of `view` runs in the lane.
    ///
    /// # Safety
    ///
    /// A non-null `view` must be a live lane view of a program, as `LaneView` entries are read in place.
    #[inline(always)]
    pub(crate) unsafe fn runs_in_lane(view: *const LaneView, pc: usize) -> bool {
        // SAFETY: a non-null view has an entry for every validated PC.
        !view.is_null()
            && unsafe {
                let entries: &[u64] = &(*view).entries;
                *entries.get_unchecked(pc / u64::BITS as usize) & (1 << (pc % u64::BITS as usize))
                    != 0
            }
    }

    /// Whether a call from a native enters `view` at its first instruction: where the general
    /// loop would, or where the lane runs the call whole (`LaneView::returns_from_entry`).
    ///
    /// # Safety
    ///
    /// As `runs_in_lane`: a non-null `view` is a live lane view.
    #[inline(always)]
    pub(crate) unsafe fn runs_call_in_lane(view: *const LaneView) -> bool {
        // SAFETY: a non-null view lives with its program.
        unsafe { Self::runs_in_lane(view, 0) || !view.is_null() && (*view).returns_from_entry }
    }

    /// Run lane instructions from `pc` in `frame` up to the first one that needs the general path.
    ///
    /// # Safety
    ///
    /// `view` must be a live lane view of `program` (`LaneView`), which outlives the run.
    #[cfg(feature = "jit")]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn run_fast_lane(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
        view: *const LaneView,
        frame: &mut usize,
        pc: usize,
        pending: &mut Vec<PendingGeneralCall>,
        executing: &mut quench_runtime::vm::dispatch_frame::ExecutingProgram,
        inline_calls: bool,
    ) -> usize {
        // SAFETY: the cursor's view outlives the lane run.
        let view = unsafe { &*view };
        let registers = Registers(self.frames[*frame].registers.as_mut_ptr());
        let entered = self.enter_lane_floor(code, program);
        let start = self.frame_lane_start(
            code,
            program,
            *frame,
            view,
            registers,
            entered.cell,
            pending,
            executing,
            inline_calls,
        );
        // SAFETY: as `drive_frame_lane`, the view outlives the run.
        unsafe { self.drive_frame_lane(start, entered, frame, view, registers, pc) }
    }

    /// Drives the lane run `start` of `frame` from `pc`, and returns the PC it stops at in `view`.
    ///
    /// # Safety
    ///
    /// `view` must be the live lane view of `start`, which outlives the run.
    #[inline(always)]
    unsafe fn drive_frame_lane(
        &mut self,
        start: LaneStart<'_>,
        entered: LaneFloor,
        frame: &mut usize,
        view: &LaneView,
        registers: Registers,
        pc: usize,
    ) -> usize {
        let mut context = self.context_for_start(start);
        let function = self.frames[*frame].function;
        let ip = self.drive_lane(&mut context, entered, |cx| {
            frame_start_record(cx, view, registers, function, pc)
        });
        *frame = context.frame();
        // SAFETY: handlers only return records of the active view.
        unsafe { pc_in_view(context.base, ip) }
    }

    /// The start of a lane run entering `frame` of `code` at `view`: its `this`, the calls the run may
    /// make in the lane (`script_calls`, `script_constructs`), and the floor it entered.
    #[allow(clippy::too_many_arguments)]
    fn frame_lane_start<'a>(
        &mut self,
        code: &'a ResidualProgram,
        program: ProgramId,
        frame: usize,
        view: &LaneView,
        registers: Registers,
        floor: *const std::sync::atomic::AtomicUsize,
        pending: &mut Vec<PendingGeneralCall>,
        executing: &mut quench_runtime::vm::dispatch_frame::ExecutingProgram,
        inline_calls: bool,
    ) -> LaneStart<'a> {
        LaneStart {
            code,
            program,
            root: LaneRoot::Frame(frame),
            registers,
            base: view.records(),
            this: self.frame_lane_this(frame),
            pending,
            executing,
            inline_calls,
            script_calls: inline_calls
                && code.kind != quench_runtime::bytecode::ProgramKind::Wasm
                && frame + 1 == self.frames.len(),
            script_constructs: code
                .function_get(self.frames[frame].function as usize)
                .is_some_and(|function| {
                    function.dispatch == quench_runtime::bytecode::DispatchClass::General
                }),
            floor,
        }
    }

    /// `Vm::call_value` of `callee` from the native a lane called (`LaneNativeCall`), run as
    /// the lane's own call of it would run: an activation of that lane (`script_target_in_lane`,
    /// `activate_keeping_in_lane`) whose completion ends the run with its value
    /// (`Completion::ReturnsToNative`). Any other exit makes the activations frames, the
    /// callback's the entry frame of the general loop that finishes the call
    /// (`Vm::run_frames_after_lane_exit`), as a general call of it would have run it. `None`
    /// leaves the call to the general path: a native not running from the lane's frame, or a
    /// callee or call no lane call would activate.
    pub(crate) fn native_callback_in_lane(
        &mut self,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if !self.execution.mode.allows_dynamic_execution() {
            return None;
        }
        let site = self.lane.native?;
        let cx: *mut LaneContext = site.cx.cast();
        // The native runs from the lane's frame, the innermost, with no activation above it:
        // `call_native_in_lane` made them frames, and only this run makes more.
        // SAFETY: the site's context lives while its native runs.
        if unsafe { self.native_callback_refused(site, cx) } {
            return None;
        }
        // Each nested run takes native stack, as the general loop's would (`Vm::enter_stack`),
        // whose exhaustion the general path raises.
        let _stack = quench_runtime::stack::StackGuard::enter().ok()?;
        // A collection since the lane entered retires the targets it resolved.
        self.lane_stack
            .enter_generation((self.cache_epochs.gc, self.realm.globals));
        let (target, crosses) = native_callback_target_in_lane(cx, callee)?;
        let this = call_this_in_lane(self, &target, receiver)?;
        // SAFETY: as the refusal above: the site's context lives while its native runs.
        unsafe { self.run_native_callback_in_lane(cx, site, &target, this, args, crosses) }
    }

    /// Starts and runs a native callback from `site` in `cx` over the lane's copy, then ends its run in the
    /// lane (`end_callback_run`); `None` where the push found no room.
    unsafe fn run_native_callback_in_lane(
        &mut self,
        cx: *mut LaneContext,
        site: LaneNativeCall,
        target: &ScriptCallTarget,
        this: Value,
        args: &[Value],
        crosses: bool,
    ) -> Option<Result<Value, JsError>> {
        let registers = self.active.registers;
        // SAFETY: the site's context lives while its native runs.
        let (mut run, start) =
            unsafe { self.start_native_callback(cx, site, target, this, args, crosses) }?;
        let outcome =
            unsafe { self.run_native_callback(cx, &mut run, site, target, crosses, start) };
        self.end_callback_run(run, registers);
        Some(outcome)
    }

    /// `Vm::call_value` of `callee` from a native running beside the lane's activations
    /// (`DeferredLaneCall`), run as an activation above them whose completion ends the run
    /// with its value (`Completion::ReturnsToNative`), so they stay activations and the call
    /// stays deferred. A materialization while it runs makes the activations below it the
    /// native caller's frames, with the lane's outer pending calls (`NativeBoundary`); an exit
    /// finishes the callback's frames in the general loop, as `native_callback_in_lane`'s does,
    /// and the native then returns to its caller's frame, as an observed deferred call does.
    /// `None` leaves the call to the general path: another lane, program or frame count, a
    /// callee no lane call would activate, or a boundary already in place.
    pub(crate) fn deferred_callback_in_lane(
        &mut self,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if !self.execution.mode.allows_dynamic_execution() {
            return None;
        }
        let deferred = self.lane.deferred?;
        let cx: *mut LaneContext = deferred.cx.cast();
        // SAFETY: the deferred call's context lives while its native runs.
        if !unsafe { self.deferred_callback_admitted(deferred, cx) } {
            return None;
        }
        let _stack = quench_runtime::stack::StackGuard::enter().ok()?;
        self.lane_stack
            .enter_generation((self.cache_epochs.gc, self.realm.globals));
        let target = script_target_in_lane(cx, callee)?;
        // A callback of another program would enter it from the native's caller's view.
        if target.program() != unsafe { (*cx).program } {
            return None;
        }
        let this = call_this_in_lane(self, &target, receiver)?;
        let registers = self.active.registers;
        // SAFETY: as the admission above: the deferred call's context lives while its native runs.
        let (run, lower, start) =
            unsafe { self.start_deferred_callback(cx, deferred, &target, this, args) }?;
        Some(unsafe { self.run_deferred_callback(cx, deferred, run, lower, start, registers) })
    }
}

/// The record a frame's lane run starts at: its published body when the frame begins at its first
/// instruction (`pc` 0), else the record at `pc` of the view.
fn frame_start_record(
    cx: *mut LaneContext,
    view: &LaneView,
    registers: Registers,
    function: u32,
    pc: usize,
) -> Ip {
    // SAFETY: `cx` is the only access path to the context during the run. A frame at its first
    // instruction enters its published body as an activation does.
    unsafe { (*cx).memory = frame_memory_view(cx, view, registers) };
    if pc == 0
        && let Some(start) = body_calls::enter_frame_body(cx, function)
    {
        return start;
    }
    // SAFETY: the view has one record per instruction, and residual
    // validation establishes every reachable PC.
    unsafe { view.records().add(pc) }
}
