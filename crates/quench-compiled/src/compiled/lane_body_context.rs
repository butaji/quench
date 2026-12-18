//! The lane body run's per-thread frame, and the words its entries bind (`BodyRunContext`,
//! `LaneEntry`, `LaneRun`), written once per run.

use super::*;

/// The running frame of this thread, created on the first call. Its address never changes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn frame_in_lane() -> *mut BodyRunContext {
    let frame = LANE_FRAME.get();
    if frame.is_null() {
        return new_lane_frame();
    }
    frame
}

/// Allocates this thread's frame once; it lives for the thread.
#[cold]
#[inline(never)]
fn new_lane_frame() -> *mut BodyRunContext {
    let frame = Box::into_raw(Box::new(BodyRunContext::new()));
    LANE_FRAME.set(frame);
    frame
}

/// Direct calls a run nests natively: past them, a call takes the lane's helper path. The
/// machine stack each costs a frame; the bound keeps a native recursion within it.
pub const SHADOW_FRAMES: usize = 64;

/// The words of `JsStepDispatch` one lane body entry owns (`Vm::run_lane_method`).
#[derive(Clone, Copy)]
pub struct LaneEntry {
    pub program_id: ProgramId,
    pub field_entries: usize,
    pub lane_context: usize,
    pub native_registers: *mut Value,
    /// The activation's local slots and their count (`dispatch_fast::body_locals`), which a
    /// body's local rows read through the payload.
    pub native_locals: (*mut Value, usize),
    /// The storage of its environment-owned locals (`JsStepDispatch::environment_storage`).
    pub environment_storage: u64,
    pub residual: usize,
    /// The end of the frames the run may nest, which a nested run narrows and its caller regains.
    pub frames_end: usize,
}

impl LaneEntry {
    #[inline]
    pub fn of(dispatch: &JsStepDispatch) -> Self {
        Self {
            program_id: dispatch.program_id,
            field_entries: dispatch.field_entries,
            lane_context: dispatch.lane_context,
            native_registers: dispatch.native_registers,
            native_locals: (dispatch.native_locals, dispatch.local_count),
            environment_storage: dispatch.environment_storage,
            residual: dispatch.residual,
            frames_end: dispatch.lane_frames_end,
        }
    }

    /// This entry's per-entry words with the run words `dispatch` holds now: its program, field
    /// cache entries and residual.
    pub fn keeping_run_of(self, dispatch: &JsStepDispatch) -> Self {
        Self {
            program_id: dispatch.program_id,
            field_entries: dispatch.field_entries,
            residual: dispatch.residual,
            ..self
        }
    }

    #[inline]
    pub fn install(self, dispatch: &mut JsStepDispatch) {
        dispatch.program_id = self.program_id;
        dispatch.field_entries = self.field_entries;
        dispatch.bind_lane_context(self.lane_context);
        dispatch.native_registers = self.native_registers;
        (dispatch.native_locals, dispatch.local_count) = self.native_locals;
        dispatch.environment_storage = self.environment_storage;
        dispatch.residual = self.residual;
        dispatch.lane_frames_end = self.frames_end;
    }
}

/// The words of the dispatch payload and context that stand for every entry of one lane run: its VM, program, residual,
/// store specialization and lane stack (its values' top word's address), and what follows from them, the field cache
/// entries and the stack's storage addresses (`BodyRunContext::bind_run`). Per entry it writes its lane context
/// (compared only after it is written), its registers and the stack's room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LaneRun {
    pub vm: usize,
    pub program_id: ProgramId,
    pub lane_context: usize,
    pub residual: usize,
    pub stores_specialized: usize,
    pub stack: usize,
}

impl LaneRun {
    #[inline]
    pub fn of(dispatch: &JsStepDispatch) -> Self {
        Self {
            vm: dispatch.vm,
            program_id: dispatch.program_id,
            lane_context: dispatch.lane_context,
            residual: dispatch.residual,
            stores_specialized: dispatch.stores_specialized,
            stack: dispatch.lane_values_top,
        }
    }
}

/// The context and payload every lane body on this thread runs with
/// (`Vm::run_lane_method`). Thread facts are set once; each entry writes its own.
pub struct BodyRunContext {
    pub context: CallContext,
    pub dispatch: JsStepDispatch,
    /// The registers of an inlined callee its lane body left inside.
    pub scratch: Vec<Value>,
    /// Whether the running body's entry admitted direct-call frames (`bind_body_entry`): a helper's completed call
    /// binds them again for it (`Vm::rearm_direct_calls`). A nested entry keeps its caller's (`run_lane_method`).
    pub admits_frames: bool,
}

impl BodyRunContext {
    /// Binds the payload and context to `run`'s words, written once per run: a nested entry of the same run
    /// (`Vm::run_lane_method`) and each next entry of the lane's calls find them standing. `field_entries` derives
    /// the program's field cache entries, which stand until the table moves (`Vm::rebind_lane_field_entries`). The run's VM
    /// is bound after it (`JsStepDispatch::bind_lane_storage`), so a VM that is not the last entry's makes a new run. The
    /// native stack's limit is anchored where the run binds: the lane run's frame is at one depth for all its entries (its
    /// calls are activations, not native frames), a deeper run (a native callback's) has its own context and so binds its
    /// own, and the nested entries of one run (`Vm::run_lane_method`) spend the run's budget. The interrupt and the
    /// payload, whose address is the frame's, bind once per interrupt owner. The lane stack's storage addresses (`storage`)
    /// bind with the run: no reallocation moves them.
    /// Whether the entry bound a different run than the last one's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn bind_run(
        &mut self,
        run: LaneRun,
        interrupt: &quench_runtime::ExecutionInterrupt,
        field_entries: impl FnOnce() -> usize,
        storage: impl FnOnce() -> crate::compiled::lane_types::LaneStackStorage,
    ) -> bool {
        let owner = std::ptr::from_ref(interrupt);
        // The lane context is the entry's own activation, written by every entry; the other
        // words stand for the whole run.
        self.dispatch.bind_lane_context(run.lane_context);
        let rebound = LaneRun::of(&self.dispatch) != run;
        if rebound {
            self.dispatch.field_entries = field_entries();
            self.context.stack_limit = native_stack_limit();
            self.dispatch.program_id = run.program_id;
            self.dispatch.residual = run.residual;
            self.dispatch.stores_specialized = run.stores_specialized;
            storage().bind(&mut self.dispatch);
        }
        if self.context.interrupt_owner != owner {
            self.context.interrupt = std::ptr::NonNull::from(interrupt.atomic_flag());
            self.context.interrupt_owner = owner;
            self.context.adapter_payload = (&raw mut self.dispatch).cast();
        }
        rebound
    }

    #[quench_macros::test_visible]
    pub fn new() -> Self {
        let mut context = CallContext::native_adapter(std::ptr::null_mut(), std::ptr::null(), None);
        context.callout =
            method_exit_in_lane as unsafe extern "C" fn(u64, u64, u64, u64) -> i64 as usize;
        Self {
            context,
            dispatch: JsStepDispatch::idle(),
            scratch: Vec::new(),
            admits_frames: false,
        }
    }
}

impl Default for BodyRunContext {
    fn default() -> Self {
        Self::new()
    }
}

/// This thread's lane frame, leaked on first use (null until then).
#[thread_local]
pub static LANE_FRAME: std::cell::Cell<*mut BodyRunContext> = std::cell::Cell::new(std::ptr::null_mut());
