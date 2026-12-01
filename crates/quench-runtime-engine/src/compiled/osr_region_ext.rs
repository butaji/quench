//! The OSR region's compiled-tier extension: the entry stamp, the captures key and the region's compile methods.

use super::*;

#[quench_macros::ext(EntryStampOps1)]
impl EntryStamp {
    /// The stamp of the activation an entry runs, its capture view not yet bound (`captures`).
    pub(super) fn of(
        vm: &Vm,
        (program, function, frame): (ProgramId, u32, usize),
        lane_context: usize,
        registers: *mut Value,
        specialized: bool,
    ) -> Self {
        let (frame_record, locals) = vm.frames.get(frame).map_or((0, 0), |record| {
            (
                std::ptr::from_ref(record).addr(),
                record.locals.as_ptr().addr(),
            )
        });
        Self {
            vm: std::ptr::from_ref(vm).addr(),
            program,
            function,
            frame,
            frame_record,
            locals,
            lane_context,
            registers: registers.addr(),
            specialized,
            captures: (0, 0),
        }
    }

    /// Whether `other` is the activation `self` was bound for: the same VM, program and function,
    /// frame (by index, record and locals), lane context and register file.
    pub(super) fn binds(&self, other: &Self) -> bool {
        self.vm == other.vm
            && self.program == other.program
            && self.function == other.function
            && self.frame == other.frame
            && self.frame_record == other.frame_record
            && self.locals == other.locals
            && self.lane_context == other.lane_context
            && self.registers == other.registers
    }
}

/// The capture view a run of frame `frame` binds (`JsStepDispatch::refresh_capture_view`), as the
/// key a stamp compares: the slots' address (0 where the view is none) and the native layout
/// epoch, which moves at every collection. Equal keys bind the same view: a collection that
/// retires or moves the frame's slots changes one of the two.
pub(super) fn captures_key(vm: &Vm, frame: usize) -> (usize, u64) {
    let slots = vm
        .current_capture_slots(frame)
        .filter(|(_, root)| root.is_none())
        .map_or(0, |(slots, _)| slots.addr());
    (slots, vm.heap_reads().native_layout_epoch())
}

#[quench_macros::ext(CompiledOsrRegionOps1)]
impl CompiledOsrRegion {
    /// Whether a run can begin at `pc`: the region's header, or a PC with a resume stub.
    pub(crate) fn can_run_from(&self, region: &LoopRegion, pc: u32) -> bool {
        pc == region.header || self.resumes.stub(pc).is_some()
    }

    /// The native entry and its `captures` argument that begin a run at `from` (`can_run_from`):
    /// the region's entry at its header; otherwise the resume thunk, given the stub's address.
    pub(super) fn start_at(&self, region: &LoopRegion, from: u32) -> (BodyEntry, u64) {
        let Some(stub) = self.resumes.stub(from).filter(|_| from != region.header) else {
            return (self.entry, 0);
        };
        let base = self.code.pointer();
        // SAFETY: the thunk is a routine of the code at `base`, of the lane body ABI.
        let thunk =
            unsafe { std::mem::transmute::<*mut u8, BodyEntry>(base.add(self.resumes.thunk())) };
        (thunk, base as u64 + stub as u64)
    }

    /// Whether a run builds an activation over the lane's VM frame; a bare run reads the registers alone.
    pub(crate) fn needs_frame(&self) -> bool {
        self.crossing != Crossing::Bare
    }

    /// Records an OSR run on the VM at `vm`.
    ///
    /// # Safety
    ///
    /// `vm` must be the live VM of the calling lane, as the caller's contract covers.
    unsafe fn record_osr_run(vm: *mut Vm) {
        // SAFETY: the caller's contract covers `vm`.
        unsafe {
            (*vm)
                .programs
                .tier_events()
                .record(quench_runtime::vm::tier_events::Event::OsrRun)
        };
    }

    /// Runs the region on `registers` with `entry`'s record, through the lane body ABI
    /// (`enter_body`), from its header or, where `can_run_from`, from the instruction at `from`;
    /// `lane` the lane context and whether the lane may make the activations of direct calls.
    ///
    /// # Safety
    /// `registers` is the running activation's register file, at least `Function::registers`
    /// long; `entry` was built for this region from the current values of its arrays and
    /// captures. Capacity helpers may refresh array backing words without collecting;
    /// `vm` and `interrupt` belong to
    /// this lane activation, which excludes other mutable VM access while native code runs.
    pub(crate) unsafe fn run(
        &self,
        registers: *mut quench_runtime::value::Value,
        entry: &mut LoopEntry,
        region: &LoopRegion,
        vm: *mut Vm,
        program: ProgramId,
        function: u32,
        frame: usize,
        interrupt: *const quench_runtime::execution_interrupt::ExecutionInterrupt,
        lane: (usize, bool),
        from: u32,
    ) -> RegionRun {
        let start = self.start_at(region, from);
        // SAFETY: the caller's contract covers `vm`.
        unsafe { Self::record_osr_run(vm) };
        // SAFETY: the caller's contract; the region runs the same lane entry ABI.
        unsafe {
            if self.crossing == Crossing::Bare {
                stencil_run::run_bare(start, registers, entry, interrupt)
            } else {
                self.run_lane(
                    start, registers, entry, region, vm, program, function, frame, interrupt, lane,
                )
            }
        }
    }

    /// Runs a loop compiled through the lane region specializer: the shared lane entry ABI,
    /// with the activation's dispatch as the payload and the register file as its arguments.
    ///
    /// # Safety
    /// As `run`: `registers` is the activation's live register file, and `vm`/`interrupt`
    /// belong to this lane activation.
    unsafe fn run_lane(
        &self,
        (code, resume): (BodyEntry, u64),
        registers: *mut quench_runtime::value::Value,
        entry: &mut LoopEntry,
        region: &LoopRegion,
        vm: *mut Vm,
        program: ProgramId,
        function: u32,
        frame: usize,
        interrupt: *const quench_runtime::execution_interrupt::ExecutionInterrupt,
        (lane_context, direct_calls): (usize, bool),
    ) -> RegionRun {
        let lend = self.calls.enters_callees().then_some(direct_calls);
        let calls = *self
            .region_calls
            .get_or_init(|| osr_lane::region_calls(region));
        // The dense capture copy is the region's own, taken for this run and put back after it
        // (`dense`), so an entry refills it in place.
        let mut captures = self.dense.take();
        let parked = self
            .parked
            .take()
            .filter(|_| self.crossing == Crossing::General);
        // The region's calls, named to the lane's helpers for the run (`rebind_region_call`).
        // SAFETY: `lane_context` is the running lane's.
        let outer_calls = unsafe {
            std::mem::replace(
                &mut (*(lane_context as *mut quench_runtime::vm::engine_types::LaneContext))
                    .region_calls,
                std::ptr::from_ref(&self.calls).addr(),
            )
        };
        // SAFETY: the caller's contract covers `vm`, `registers`, `interrupt` and the context.
        let outcome = unsafe {
            match parked {
                // The region's parked dispatch: an entry of the activation it was last fully bound for
                // rebinds only what a run changes (`rewarm_region`); any other rebinds in full.
                Some(mut dispatch) => {
                    let vm = &mut *vm;
                    let bound = match self.stamp.get() {
                        Some(stamp)
                            if stamp.binds(&EntryStamp::of(
                                &*vm,
                                (program, function, frame),
                                lane_context,
                                registers,
                                stamp.specialized,
                            )) =>
                        {
                            Some(stamp)
                        }
                        _ => None,
                    };
                    let stamp = match bound {
                        Some(stamp) => {
                            dispatch.rewarm_region(vm, stamp.specialized);
                            let view = captures_key(vm, frame);
                            if view != stamp.captures {
                                dispatch.refresh_capture_view(vm);
                            }
                            EntryStamp {
                                captures: view,
                                ..stamp
                            }
                        }
                        None => {
                            let Some(residual) = vm.programs.get(program) else {
                                return RegionRun::own(LaneExit::Terminated);
                            };
                            dispatch.rebind_region(vm, program, &residual, frame, registers);
                            osr_lane::bind_frame(
                                &mut dispatch,
                                &residual,
                                vm,
                                (program, function, lane_context),
                                registers,
                                true,
                            );
                            EntryStamp {
                                captures: captures_key(vm, frame),
                                ..EntryStamp::of(
                                    vm,
                                    (program, function, frame),
                                    lane_context,
                                    registers,
                                    residual.specialized,
                                )
                            }
                        }
                    };
                    osr_lane::bind_loop(&mut dispatch, region, entry, lane_context);
                    osr_lane::bind_captures(
                        region,
                        entry,
                        lane_context,
                        registers,
                        calls,
                        &mut captures,
                    );
                    self.stamp.set(Some(stamp));
                    let run = osr_lane::enter(
                        &mut dispatch,
                        vm,
                        program,
                        (code, resume),
                        registers,
                        interrupt,
                        (lane_context, lend),
                    );
                    self.parked.set(Some(dispatch));
                    run
                }
                // A run entered while another of the region's runs holds the parked dispatch, or the
                // first runs, builds its own activation. The first run parks an idle dispatch for the
                // runs after it.
                None => JsStepDispatch::with_function(
                    &mut *vm,
                    program,
                    (frame, function),
                    0,
                    false,
                    self.crossing == Crossing::General,
                    |dispatch, vm| {
                        dispatch.bind_native_storage(std::ptr::from_mut(vm));
                        osr_lane::bind_loop(dispatch, region, entry, lane_context);
                        osr_lane::bind_captures(
                            region,
                            entry,
                            lane_context,
                            registers,
                            calls,
                            &mut captures,
                        );
                        // `with_function` admitted the program; it holds it for the run.
                        let Some(residual) = vm.programs.get(program) else {
                            return RegionRun::own(LaneExit::Terminated);
                        };
                        osr_lane::bind_frame(
                            dispatch,
                            &residual,
                            vm,
                            (program, function, lane_context),
                            registers,
                            false,
                        );
                        let run = osr_lane::enter(
                            dispatch,
                            vm,
                            program,
                            (code, resume),
                            registers,
                            interrupt,
                            (lane_context, lend),
                        );
                        if self.crossing == Crossing::General && !self.made.replace(true) {
                            self.parked.set(Some(Box::new(JsStepDispatch::idle())));
                        }
                        run
                    },
                )
                .unwrap_or(RegionRun::own(LaneExit::Terminated)),
            }
        };
        self.dense.set(captures);
        // SAFETY: as above.
        unsafe {
            (*(lane_context as *mut quench_runtime::vm::engine_types::LaneContext)).region_calls =
                outer_calls
        };
        // SAFETY: as above; the activation that held `vm` has returned.
        note_osr_run(
            unsafe { (*vm).programs.tier_events() },
            &outcome,
            region,
            self.calls.enters_callees(),
        );
        outcome
    }
}
