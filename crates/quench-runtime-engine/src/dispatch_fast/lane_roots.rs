//! What a lane run is rooted in: the VM frame a general loop entered it from, or, for a promise
//! job or a native `next`, the suspended frame of an async function or a generator that its
//! owner keeps (`Vm::run_lane_job`). A job's lane resumes the activation over its record's register file
//! with no VM frame beneath it; its `await` suspends it back into the record (`await_in_lane`), its
//! return ends the run, and any other exit makes it a frame the general loop finishes.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
mod job_run;
mod job_window;
use job_run::DispatchFastJobRunVm;
use quench_runtime::vm::activation::{FrameRecord, JobResume, JobRoot};
use quench_runtime::vm::dispatch_frame::ExecutingProgram;

/// The frame index of no frame: reads that look a frame up find none, and any other is a state
/// a job's lane excludes while its activations run.
const NO_FRAME: usize = usize::MAX;

pub(crate) use quench_runtime::vm::engine_types::LaneRoot;

struct LaneTlsGuard {
    outer_context: *mut (),
    outer_fuel: *mut u32,
}

impl Drop for LaneTlsGuard {
    fn drop(&mut self) {
        LANE_FUEL.with(|current| current.set(self.outer_fuel));
        LANE_CONTEXT.with(|current| current.set(self.outer_context));
    }
}

/// Makes `cx` the running lane's context and fuel, returning the outer ones it replaces and the
/// guard that restores them if the run unwinds.
fn enter_lane_tls(cx: *mut LaneContext) -> (*mut (), *mut u32, LaneTlsGuard) {
    let outer_context = LANE_CONTEXT.with(|current| current.replace(cx.cast()));
    // SAFETY: `cx` outlives the run, which restores the outer fuel before it ends.
    let outer_fuel = LANE_FUEL.with(|current| current.replace(unsafe { &raw mut (*cx).fuel }));
    let guard = LaneTlsGuard {
        outer_context,
        outer_fuel,
    };
    (outer_context, outer_fuel, guard)
}

/// Retires the outer lane's binding when a collection this run made left it stale. A collection
/// ran under this run's own context, not the outer one, which resumes now: it drops what it
/// resolved before (`retire_lane_binding`).
fn retire_outer_binding(outer: *mut (), collected: bool) {
    if outer.is_null() || !collected {
        return;
    }
    // SAFETY: every active context has the repr(C) prefix, whose callback owns its Host.
    unsafe {
        (outer
            .cast::<LaneBinding>()
            .as_ref()
            .unwrap_unchecked()
            .retire)(outer)
    };
}

#[quench_macros::ext(LaneRootOps1)]
impl LaneRoot {
    /// The VM frame the run continues, if it has one: a job's has none until its activations
    /// become frames.
    #[inline]
    pub(crate) fn frame(self) -> Option<usize> {
        match self {
            Self::Frame(frame) => Some(frame),
            Self::Job(_) => None,
        }
    }

    /// The frame the first activation to materialize returns to, given the `frames` on the
    /// stack: the root's own, or, for a job, the index below its first frame, which wraps for an
    /// empty stack. Nothing reads it: that frame enters as the general loop's entry frame, which
    /// no pending call names (`Completion::ResumesJob`).
    pub(crate) fn caller_of_first(self, frames: usize) -> usize {
        self.frame().unwrap_or(frames.wrapping_sub(1))
    }
}

#[quench_macros::ext(LaneContextOps1)]
impl LaneContext {
    /// The VM frame the lane runs, for the code a frame's run reads; `NO_FRAME` where a job's
    /// activations run.
    #[inline(always)]
    pub(crate) fn frame(&self) -> usize {
        self.root.frame().unwrap_or(NO_FRAME)
    }

    /// Whether the lane runs a VM frame, which a region's activation reads (`CompiledOsrRegion::needs_frame`).
    #[inline(always)]
    pub(crate) fn has_frame(&self) -> bool {
        self.root.frame().is_some()
    }
}

use quench_runtime::vm::engine_types::INNERMOST_STATE_LEN;

/// Everything a lane run's context starts from (`Vm::context_for_start`).
pub(crate) struct LaneStart<'a> {
    pub(crate) code: &'a ResidualProgram,
    pub(crate) program: ProgramId,
    pub(crate) root: LaneRoot,
    pub(crate) registers: Registers,
    pub(crate) base: Ip,
    pub(crate) this: Value,
    pub(crate) pending: *mut Vec<PendingGeneralCall>,
    pub(crate) executing: *mut ExecutingProgram,
    pub(crate) inline_calls: bool,
    pub(crate) script_calls: bool,
    pub(crate) script_constructs: bool,
    pub(crate) floor: *const std::sync::atomic::AtomicUsize,
}

pub(crate) use quench_runtime::vm::engine_types::JobEnd;

pub(crate) use quench_runtime::vm::engine_types::ParkedLane;

#[quench_macros::ext(DispatchFastLaneRootsVm)]
impl Vm {
    /// The receiver and environment of the innermost activation of the live lane, which its
    /// context holds: the context of the native call it runs beside (`lane_deferred`) or of the
    /// native whose callbacks it runs (`lane_native`). Both `undefined` where no native
    /// does, a direct eval's record then holding them (`lane_eval`).
    pub(crate) fn innermost_lane_state(&self) -> [Value; INNERMOST_STATE_LEN] {
        let cx = self
            .lane_deferred
            .map(|call| call.cx)
            .or(self.lanes.lane_native.map(|call| call.cx));
        // SAFETY: a native call's lane runs, so its context lives.
        cx.map_or([Value::UNDEFINED; INNERMOST_STATE_LEN], |cx| unsafe {
            let cx = cx.cast::<LaneContext>();
            [(*cx).registers.this(), (*cx).registers.env()]
        })
    }

    /// Runs `run`, which starts lane runs, above the activations of the run that is live, which
    /// it must neither see nor disturb: that run's lane stack parks on the root stack
    /// (`Vm::lane_roots`) with the `innermost` receiver and environment of its context, its
    /// deferred native call and the native it called, while `run` starts over an empty one (`Vm::spare_lane_stacks`), so
    /// every run's materialization takes its own activations alone. A collection `run` makes
    /// traces the parked stacks as the live one (`LaneStack::extend_roots`). The parked run's
    /// call targets name the objects of the generation it left, which a collection retires
    /// (`enter_generation`). A job run (`run_job`) and the code of a direct eval (`lane_eval`)
    /// start nested runs.
    pub(crate) fn nested_lane_run<T>(
        &mut self,
        innermost: [Value; 2],
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        // The stacks swap boxes, as a stack is large to move.
        let mut stack = self.lanes.spare_lane_stacks.pop().unwrap_or_default();
        // Its cached targets admit calls of the program that runs (`LaneStack::enter_program`).
        stack.enter_program(self.program_state.active_program);
        std::mem::swap(&mut self.lanes.lane_stack, &mut stack);
        self.lanes.lane_roots.push(ParkedLane { stack, innermost });
        let (deferred, native, window) = (
            self.lanes.lane_deferred.take(),
            self.lanes.lane_native.take(),
            self.lanes.running_window.take(),
        );
        let result = run(self);
        (
            self.lanes.lane_deferred,
            self.lanes.lane_native,
            self.lanes.running_window,
        ) = (deferred, native, window);
        let mut stack = self
            .lane_roots
            .pop()
            .expect("the lane stack this run parked")
            .stack;
        std::mem::swap(&mut self.lanes.lane_stack, &mut stack);
        if !stack.has_frames() {
            self.lanes.spare_lane_stacks.push(stack);
        }
        self.lanes
            .lane_stack
            .enter_generation((self.program_state.cache_epochs.gc, self.core.realm.globals));
        result
    }

    /// The context of a lane run that starts as `start` says; its other state starts empty.
    #[inline(always)]
    pub(crate) fn context_for_start(&mut self, start: LaneStart<'_>) -> LaneContext {
        self.bind_start_registers(&start);
        let (program, code) = (start.program, start.code);
        let (views, constants) = self.program_state.programs.lane_tables(program);
        LaneContext {
            binding: self.lane_binding(),
            views: std::ptr::from_ref(views),
            constants: std::ptr::from_ref(constants),
            inline_calls: start.inline_calls
                && code.kind == quench_runtime::bytecode::ProgramKind::Wasm,
            script_calls: start.script_calls,
            script_constructs: start.script_constructs,
            tiers_run: self.tiers_run_in_lanes(),
            ahead_rebinds: self
                .program_state
                .programs
                .ahead_images(program, code)
                .is_some(),
            // `script_calls` starts on only where `inline_calls` is.
            returns_script_frame: false,
            instance: Value::DELETED,
            walks: NO_LANE_WALKS,
            wasm_table: NO_WASM_RUN_TABLE,
            backedges_left: self
                .credits_backedges_in_lane(code, program)
                .then_some(self.program_state.programs.tiers().wasm.backedges_per_entry),
            fuel: start_fuel(start.floor),
            floor: start.floor,
            memory: MemoryView::NONE,
            resolved: (Value::UNDEFINED, MemoryView::NONE),
            resumed_acc: Slot::of(Value::UNDEFINED),
            callee: NO_CALLEE_LEAVE,
            callee_warming: false,
            leaf: NO_LEAF_CALL,
            proofs: quench_runtime::tier_surface::ArrayStorageProofs::new(),
            region_payload: 0,
            region_calls: 0,
            vm: self,
            code,
            program,
            root: start.root,
            registers: start.registers,
            base: start.base,
            pending: start.pending,
            executing: start.executing,
        }
    }

    /// The root's receiver is its window's context word (`Registers::this`); its environment
    /// and captures are the window's to write where it has its own (a frame's run has none).
    /// A run's start is where the lane resumes an activation it did not bind: its `this` is
    /// checked here (`note_lane_this`).
    fn bind_start_registers(&mut self, start: &LaneStart<'_>) {
        let (root, program) = (start.root, start.program);
        crate::dispatch_fast::note_lane_this(self, start.this, || match root {
            LaneRoot::Frame(frame) => self
                .programs
                .views_in_lane(program)
                .and_then(|views| views.get(self.call_stack.frames[frame].function as usize))
                .and_then(quench_runtime::vm::program_store::derived_lane_view)
                .is_none_or(|view| view.this_rows),
            LaneRoot::Job(_) => true,
        });
        start.registers.set_this(start.this);
        start.registers.set_env(Value::DELETED);
        start.registers.set_capture(std::ptr::null());
    }

    /// The binding a lane run resumes and retires with, at the heap's current object base.
    fn lane_binding(&self) -> LaneBinding {
        LaneBinding {
            object_base: self
                .heap_reads()
                .object_record_base()
                .unwrap_or(std::ptr::null()),
            resume: resume_lane_binding,
            retire: retire_lane_binding,
        }
    }

    /// Runs `context`'s lane from the record `start` enters, until a handler exits (a start that
    /// is itself an exit leaves at once, as a raise at the entry does), then makes the
    /// activations frames the general path runs, and restores the lane that was running
    /// (`entered`, the floor it raised, was made by `enter_lane_floor`). The record it exited at.
    pub(crate) fn drive_lane(
        &mut self,
        context: &mut LaneContext,
        entered: LaneFloor,
        start: impl FnOnce(*mut LaneContext) -> Ip,
    ) -> Ip {
        self.lanes.lane_stack.refresh_activation_limit();
        self.lanes
            .lane_stack
            .enter_generation((self.program_state.cache_epochs.gc, self.core.realm.globals));
        // The tier's diagnostics, which no proved call runs under (`Admission::DIAGNOSED`).
        self.lanes
            .lane_stack
            .set_diagnosed(self.program_state.programs.js_jit_diagnostics_enabled());
        let epoch = self.program_state.cache_epochs.gc;
        let cx: *mut LaneContext = context;
        // The lane's admission mirrors the run's `script_calls` (`LaneStack::set_script_calls`);
        // the outer run's resumes after this one.
        let outer_script_calls = self.lanes.lane_stack.script_calls_allowed();
        self.lanes.lane_stack.set_script_calls(context.script_calls);
        let (outer, outer_fuel, tls_guard) = enter_lane_tls(cx);
        let _proofs = quench_runtime::tier_surface::LaneProofScope::enter();
        let (first, left) = exited(start(cx));
        let ip = if left || !cfg!(feature = "jit") {
            first
        } else {
            dispatch_in_lane(cx, first)
        };
        self.materialize_lane_exit(cx);
        std::mem::forget(tls_guard);
        LANE_FUEL.with(|current| current.set(outer_fuel));
        retire_outer_binding(outer, self.program_state.cache_epochs.gc != epoch);
        self.leave_lane(outer, entered);
        self.lanes.lane_stack.set_script_calls(outer_script_calls);
        ip
    }

    /// Makes the lane that was running, whose context was `outer`, the running one again, and
    /// restores the floor this run raised (`entered`).
    fn leave_lane(&mut self, outer: *mut (), entered: LaneFloor) {
        LANE_CONTEXT.with(|current| current.set(outer));
        if !outer.is_null() {
            // SAFETY: every active context has this repr(C) prefix. Its callback owns the
            // actual Host type, which may differ from this nested run's Host.
            let binding = unsafe { &*outer.cast::<LaneBinding>() };
            if binding.object_base.is_null() {
                unsafe { (binding.resume)(outer) };
            }
        }
        self.leave_lane_floor(entered);
    }

    /// The activation at `depth` of a lane run with `root` becomes a frame whose call is in
    /// frame `caller`, which resumes at `pc` after it. A job's bottom activation has no caller
    /// frame.
    pub(crate) fn resume_caller_frame(
        &mut self,
        root: LaneRoot,
        depth: usize,
        caller: usize,
        pc: usize,
    ) {
        if depth > 0 || root.frame().is_some() {
            self.call_stack.frames[caller].pc = pc;
            self.call_stack.frames[caller].pc_is_resume = true;
        }
    }

    /// The frame of a windowed activation of `script`, made a VM frame where the activations of
    /// a lane run with `root` materialize: its owner's, a generator's or a job's.
    pub(crate) fn push_window_frame(
        &mut self,
        root: LaneRoot,
        script: &ScriptActivation,
        iterators: impl Iterator<Item = quench_runtime::vm::ActiveIterator>,
        with_objects: impl Iterator<Item = Value>,
    ) {
        match root {
            LaneRoot::Job(job) if script.completion == Completion::ResumesJob => {
                self.push_job_window_frame(job, iterators, with_objects)
            }
            _ => self.push_generator_window_frame(script.callee, iterators, with_objects),
        }
    }

    /// Resumes the activation `job` names, an async function's or an async generator's that
    /// awaited in the lane or a frame, or a generator's, as the root of a lane run over its
    /// frame's register file, which stays in its owner (`Vm::resume_job_window`): `resume` is
    /// the value its `await` or `yield` evaluates to, or the error it raises there, which a
    /// handler of its function catches or which ends it in its owner (`JobEnd::Threw`). `code`
    /// is the program of its function, the active one, and the realm is the one that resumed
    /// it, starting over an empty lane stack (`Vm::nested_lane_run`). `resume` back, changing nothing, where the lane does not admit it (`admit_job`).
    pub(crate) fn run_lane_job(
        &mut self,
        code: &ResidualProgram,
        job: JobRoot,
        frame: *const FrameRecord,
        resume: JobResume,
    ) -> Result<JobEnd, JobResume> {
        let Some(window) = self.admit_job(code, job, frame, resume.sent()) else {
            return Err(resume);
        };
        let mut pending = self
            .call_stack
            .pending_call_stacks
            .pop()
            .unwrap_or_default();
        let end = self.drive_job_window(code, job, window, resume, &mut pending);
        self.call_stack.pending_call_stacks.push(pending);
        Ok(end)
    }

    /// `run_lane_job` of a job a chain of await jobs resumes (`Vm::run_job_chain`), over the
    /// pending general calls `pending`, which the chain keeps for all its jobs instead of taking
    /// a stack from `pending_call_stacks` and giving it back for each one. `pending` is empty
    /// when the run starts and when it ends.
    pub(crate) fn run_chained_lane_job(
        &mut self,
        code: &ResidualProgram,
        (job, frame): (JobRoot, *const FrameRecord),
        resume: JobResume,
        pending: &mut Vec<PendingGeneralCall>,
    ) -> Result<JobEnd, JobResume> {
        let Some(window) = self.admit_job(code, job, frame, resume.sent()) else {
            return Err(resume);
        };
        Ok(self.drive_job_window(code, job, window, resume, pending))
    }
}

/// The fuel a run starts with: none while a collection is due, so its first backward jump
/// reaches the safepoint, else a full batch.
fn start_fuel(floor: *const std::sync::atomic::AtomicUsize) -> u32 {
    // SAFETY: the VM holds its interrupt state for the whole run.
    if unsafe { &*floor }.load(std::sync::atomic::Ordering::Relaxed) == COLLECTION_DUE_FLOOR {
        0
    } else {
        LANE_FUEL_BATCH
    }
}
