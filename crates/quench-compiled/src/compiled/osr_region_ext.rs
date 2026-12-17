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
        .map_or(0, |(slots, _)| vm.heap_reads().environment_header_address(slots) as usize);
    (slots, vm.heap_reads().native_layout_epoch())
}

/// The values one lane run binds, the same whether it resumes the parked dispatch or builds one:
/// the activation's program, function and frame, its registers and interrupt, and the lane's
/// context and direct-call policy (`lend`, where the callees are entered).
#[derive(Clone, Copy)]
struct LaneRun {
    vm: *mut Vm,
    activation: (ProgramId, u32, usize),
    registers: *mut quench_runtime::value::Value,
    interrupt: *const quench_runtime::execution_interrupt::ExecutionInterrupt,
    lane: (usize, Option<region_lend::CalleeEntries>),
    body: (BodyEntry, u64),
}

/// The loop a lane run binds: its region and loop entry, whether its calls are the region's
/// direct ones, and the dense capture copy it refills (`dense`).
struct LoopBinding<'a> {
    region: &'a LoopRegion,
    entry: &'a mut LoopEntry,
    calls: bool,
    captures: Vec<quench_runtime::Value>,
}

impl<'a> LoopBinding<'a> {
    /// The binding of `region` and its loop entry for a run of `osr`: the region's direct-call
    /// policy, and the dense capture copy `osr` keeps.
    fn of(osr: &CompiledOsrRegion, region: &'a LoopRegion, entry: &'a mut LoopEntry) -> Self {
        let calls = *osr
            .region_calls
            .get_or_init(|| osr_lane::region_calls(region));
        Self {
            region,
            entry,
            calls,
            captures: osr.dense.take(),
        }
    }
}

#[quench_macros::ext(CompiledOsrRegionOps1)]
impl CompiledOsrRegion {
    /// Whether a run can begin at `pc`: the region's header, or a PC with a resume stub.
    pub fn can_run_from(&self, region: &LoopRegion, pc: u32) -> bool {
        pc == region.header || self.resumes.stub(pc).is_some()
    }

    /// The native entry and its `captures` argument that begin a run at `from` (`can_run_from`):
    /// the region's entry at its header (`entry_for`); otherwise the resume thunk, given the stub's address.
    pub(super) fn start_at(
        &self,
        region: &LoopRegion,
        from: u32,
        held: &quench_runtime::vm::engine_types::FrameFacts,
    ) -> (BodyEntry, u64) {
        let Some(stub) = self.resumes.stub(from).filter(|_| from != region.header) else {
            return (self.entry_for(held), 0);
        };
        let base = self.code.pointer();
        // SAFETY: the thunk is a routine of the code at `base`, of the lane body ABI.
        let thunk =
            unsafe { std::mem::transmute::<*mut u8, BodyEntry>(base.add(self.resumes.thunk())) };
        (thunk, base as u64 + stub as u64)
    }

    /// The region's entry at its header for a frame holding `held` facts: the proven entry where `held` satisfies
    /// `entry_facts` (the shape checks it names are proven by the leaving frame), else the checked entry. The
    /// interpreter holds no facts, so it always enters the checked one.
    fn entry_for(&self, held: &quench_runtime::vm::engine_types::FrameFacts) -> BodyEntry {
        match self.proven_entry {
            Some(offset) if held.satisfies(&self.entry_facts) => {
                // SAFETY: the proven entry is a routine of the code at `offset`, of the lane body ABI.
                unsafe {
                    std::mem::transmute::<*mut u8, BodyEntry>(self.code.pointer().add(offset))
                }
            }
            _ => self.entry,
        }
    }

    /// Whether a run builds an activation over the lane's VM frame; a bare run reads the registers alone.
    pub fn needs_frame(&self) -> bool {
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
    /// `held` the facts of the frame that enters (`start_at`); `lane` the lane context and whether
    /// the lane may make the activations of direct calls.
    ///
    /// # Safety
    /// `registers` is the running activation's register file, at least `Function::registers`
    /// long; `entry` was built for this region from the current values of its arrays and
    /// captures. Capacity helpers may refresh array backing words without collecting; `vm` and
    /// `interrupt` belong to this lane activation, which excludes other mutable VM access while
    /// native code runs.
    pub unsafe fn run(
        &self,
        registers: *mut quench_runtime::value::Value,
        entry: &mut LoopEntry,
        region: &LoopRegion,
        vm: *mut Vm,
        program: ProgramId,
        function: u32,
        frame: usize,
        interrupt: *const quench_runtime::execution_interrupt::ExecutionInterrupt,
        lane: (usize, region_lend::CalleeEntries),
        (from, held): (u32, &quench_runtime::vm::engine_types::FrameFacts),
    ) -> RegionRun {
        let start = self.start_at(region, from, held);
        // SAFETY: the caller's contract covers `vm`.
        unsafe { Self::record_osr_run(vm) };
        let (lane_context, entries) = lane;
        let lend = self.calls.enters_callees().then_some(entries);
        let run = LaneRun {
            vm,
            activation: (program, function, frame),
            registers,
            interrupt,
            lane: (lane_context, lend),
            body: start,
        };
        // SAFETY: the caller's contract; the region runs the same lane entry ABI.
        unsafe { self.run_lane(run, region, entry) }
    }

    /// Runs a loop compiled through the lane region specializer, or a region without a lane as a
    /// bare stencil run: the shared lane entry ABI, with the activation's dispatch as the payload
    /// and the register file as its arguments.
    ///
    /// # Safety
    /// As `run`: `run`'s registers are the activation's live register file, and its `vm` and
    /// `interrupt` belong to this lane activation.
    unsafe fn run_lane(
        &self,
        run: LaneRun,
        region: &LoopRegion,
        entry: &mut LoopEntry,
    ) -> RegionRun {
        if self.crossing == Crossing::Bare {
            // SAFETY: as above.
            return unsafe { stencil_run::run_bare(run.body, run.registers, entry, run.interrupt) };
        }
        // The dense capture copy is taken for this run and put back by `settle_run`.
        let mut bind = LoopBinding::of(self, region, entry);
        let parked = self
            .parked
            .take()
            .filter(|_| self.crossing == Crossing::General);
        // SAFETY: `lane_context` is the running lane's.
        let outer_calls = unsafe { self.bind_region_calls(run.lane.0) };
        let outcome = match parked {
            // SAFETY: as above.
            Some(dispatch) => unsafe { self.run_parked(dispatch, run, &mut bind) },
            None => Some(unsafe { self.run_fresh(run, &mut bind) }),
        };
        let Some(outcome) = outcome else {
            return RegionRun::own(LaneExit::Terminated);
        };
        // SAFETY: as above; the activation that held `vm` has returned.
        unsafe { self.settle_run(run, region, outer_calls, bind.captures, &outcome) };
        outcome
    }

    /// Names the region's calls to the lane for a run (`rebind_region_call`), returning the calls
    /// the lane named before.
    ///
    /// # Safety
    /// `lane_context` is the running lane's context.
    unsafe fn bind_region_calls(&self, lane_context: usize) -> usize {
        // SAFETY: the caller's contract covers `lane_context`.
        unsafe {
            std::mem::replace(
                &mut (*(lane_context as *mut quench_runtime::vm::engine_types::LaneContext))
                    .region_calls,
                std::ptr::from_ref(&self.calls).addr(),
            )
        }
    }

    /// Puts the run's capture copy back, restores the lane's calls and records the run.
    ///
    /// # Safety
    /// As `run_lane`: the lane context and VM of `run` belong to the activation that has returned.
    unsafe fn settle_run(
        &self,
        run: LaneRun,
        region: &LoopRegion,
        outer_calls: usize,
        captures: Vec<quench_runtime::Value>,
        outcome: &RegionRun,
    ) {
        self.dense.set(captures);
        // SAFETY: as above.
        unsafe {
            (*(run.lane.0 as *mut quench_runtime::vm::engine_types::LaneContext)).region_calls =
                outer_calls;
            note_osr_run(
                (*run.vm).programs.tier_events(),
                outcome,
                region,
                self.calls.enters_callees(),
            );
        }
    }

    /// The region's parked dispatch: an entry of the activation it was last fully bound for
    /// rebinds only what a run changes (`rewarm_region`); any other rebinds in full. `None` where
    /// the program is gone.
    ///
    /// # Safety
    /// As `run_lane`: the pointers of `run` belong to this lane activation.
    unsafe fn run_parked(
        &self,
        mut dispatch: Box<JsStepDispatch>,
        run: LaneRun,
        bind: &mut LoopBinding,
    ) -> Option<RegionRun> {
        // SAFETY: as above.
        let vm = unsafe { &mut *run.vm };
        let stamp = self.parked_stamp(&mut dispatch, vm, run)?;
        self.stamp.set(Some(stamp));
        // SAFETY: as above.
        let outcome = unsafe { enter_run(&mut dispatch, vm, run, bind, &self.facts.local_views) };
        self.parked.set(Some(dispatch));
        Some(outcome)
    }

    /// The stamp a parked dispatch enters with: where the stamp binds the activation, the dispatch
    /// rewarms only what changed; else it is rebound in full.
    fn parked_stamp(
        &self,
        dispatch: &mut JsStepDispatch,
        vm: &mut Vm,
        run: LaneRun,
    ) -> Option<EntryStamp> {
        let bound = self.stamp.get().filter(|stamp| {
            // An activation can reuse a register window with a different
            // environment. Its slot pointer is valid for one run only.
            if dispatch.environment_storage != quench_runtime::tier_surface::absent_environment_storage() {
                return false;
            }
            stamp.binds(&EntryStamp::of(
                &*vm,
                run.activation,
                run.lane.0,
                run.registers,
                stamp.specialized,
            ))
        });
        match bound {
            Some(stamp) => Some(rewarm_stamp(dispatch, vm, run.activation.2, stamp)),
            None => rebind_stamp(dispatch, vm, run),
        }
    }

    /// A run entered while another of the region's runs holds the parked dispatch, or the first
    /// runs, builds its own activation. The first run parks an idle dispatch for the runs after it.
    ///
    /// # Safety
    /// As `run_lane`: the pointers of `run` belong to this lane activation.
    unsafe fn run_fresh(&self, run: LaneRun, bind: &mut LoopBinding) -> RegionRun {
        let (program, function, frame) = run.activation;
        // SAFETY: as above.
        unsafe {
            JsStepDispatch::with_function(
                &mut *run.vm,
                program,
                (frame, function),
                0,
                false,
                self.crossing == Crossing::General,
                |dispatch, vm| self.enter_fresh(dispatch, vm, run, bind),
            )
            .unwrap_or(RegionRun::own(LaneExit::Terminated))
        }
    }

    /// Binds a fresh activation's dispatch in full for `run` and enters it.
    ///
    /// # Safety
    /// As `run_lane`: the pointers of `run` belong to this lane activation.
    unsafe fn enter_fresh(
        &self,
        dispatch: &mut JsStepDispatch,
        vm: &mut Vm,
        run: LaneRun,
        bind: &mut LoopBinding,
    ) -> RegionRun {
        let (program, function, _) = run.activation;
        // SAFETY: as above.
        unsafe {
            dispatch.bind_native_storage(std::ptr::from_mut(vm));
            // `with_function` admitted the program; it holds it for the run.
            let Some(residual) = vm.programs.get(program) else {
                return RegionRun::own(LaneExit::Terminated);
            };
            let lane_context = run.lane.0;
            osr_lane::bind_frame(
                dispatch,
                &residual,
                vm,
                (program, function, lane_context),
                run.registers,
                false,
            );
            let outcome = enter_run(dispatch, vm, run, bind, &self.facts.local_views);
            if self.crossing == Crossing::General && !self.made.replace(true) {
                self.parked.set(Some(Box::new(JsStepDispatch::idle())));
            }
            outcome
        }
    }
}

/// Binds the loop's words and capture view for a run (`bind_loop`, `bind_captures`).
///
/// # Safety
/// As `run_lane`: the registers of `run` are the live window the run executes in.
unsafe fn bind_run_loop(dispatch: &mut JsStepDispatch, run: LaneRun, bind: &mut LoopBinding) {
    let lane_context = run.lane.0;
    // SAFETY: as above.
    unsafe {
        osr_lane::bind_loop(dispatch, bind.region, bind.entry, lane_context);
        osr_lane::bind_captures(
            bind.region,
            bind.entry,
            lane_context,
            run.registers,
            bind.calls,
            &mut bind.captures,
        );
    }
}

/// Enters the lane body of `run` on `dispatch` (`osr_lane::enter`).
///
/// # Safety
/// As `run_lane`: the pointers of `run` belong to this lane activation.
unsafe fn enter_run(
    dispatch: &mut JsStepDispatch,
    vm: &mut Vm,
    run: LaneRun,
    bind: &mut LoopBinding,
    slots: &[u16],
) -> RegionRun {
    if !slots.is_empty() && !bind_views(vm, dispatch.environment_storage, bind.entry, slots) {
        return RegionRun::own(LaneExit::Entry);
    }
    let (program, _, _) = run.activation;
    // SAFETY: as above.
    unsafe {
        bind_run_loop(dispatch, run, bind);
        osr_lane::enter(
            dispatch,
            vm,
            program,
            run.body,
            run.registers,
            run.interrupt,
            run.lane,
        )
    }
}

/// Re-prove each value against this activation, including on a parked
/// dispatch. No pointer is published with the compiled code.
fn bind_views(vm: &mut Vm, storage: u64, entry: &mut LoopEntry, slots: &[u16]) -> bool {
    use quench_runtime::staged::{elements, environment};
    let mut stage = vm.heap_reads().reading_stage();
    for (index, &slot) in slots.iter().enumerate() {
        let Some(words) = LoopEntry::view_words(index).filter(|words| words.base >= entry.length) else {
            return false;
        };
        let Some(view) = environment::environment_slot(&mut stage, storage, slot, ())
            .and_then(|base| elements::tagged_entry(&mut stage, base, ()))
        else {
            return false;
        };
        entry.words[words.base].write(view.base);
        entry.words[words.length].write(view.length);
        entry.words[words.values].write(view.values);
    }
    true
}

/// The stamp of a bound activation after a run rebinds what it changed: its region words, and
/// its capture view where that moved.
fn rewarm_stamp(
    dispatch: &mut JsStepDispatch,
    vm: &mut Vm,
    frame: usize,
    stamp: EntryStamp,
) -> EntryStamp {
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

/// The stamp of an activation bound in full for `run` (`rebind_region`, then `bind_frame`), or
/// `None` where the program is gone.
fn rebind_stamp(dispatch: &mut JsStepDispatch, vm: &mut Vm, run: LaneRun) -> Option<EntryStamp> {
    let (program, function, frame) = run.activation;
    let lane_context = run.lane.0;
    let residual = vm.programs.get(program)?;
    dispatch.rebind_region(vm, program, &residual, frame, run.registers);
    // SAFETY: as `run_lane`: `run`'s registers belong to this lane activation.
    unsafe {
        osr_lane::bind_frame(
            dispatch,
            &residual,
            vm,
            (program, function, lane_context),
            run.registers,
            true,
        );
    }
    Some(EntryStamp {
        captures: captures_key(vm, frame),
        ..EntryStamp::of(
            vm,
            (program, function, frame),
            lane_context,
            run.registers,
            residual.specialized,
        )
    })
}
