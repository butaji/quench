//! One run of a lane body: the words an entry binds in the thread's lane frame, and the call
//! through the body's entry word.

use crate::compiled::lane_types::{LaneStackEntry, LaneStackStorage, LaneStackWords};
use super::entry_protocol::{self, EntryDescriptor};
use super::*;
use quench_runtime::vm::tier_events::Event;

/// The activations a run's window has no pending push for: its caller pushed the body's own.
pub const NO_PENDING_ACTIVATIONS: usize = 0;
/// A body entered through its entry cell runs before the activation of its call exists
/// (`dispatch_fast::enter_cell_body_in_lane`): one, which a leave pushes in the room reserved past
/// the activations the run's frames start from.
pub const CALLEE_ACTIVATION_PENDING: usize = 1;

/// What one run of a lane body is given.
pub struct BodyRun<'a> {
    pub method: &'a LaneMethod,
    /// Whether the body may call bodies by their compiled entries (`direct_calls_in_lane`).
    pub direct_calls: region_lend::CalleeEntries,
    pub program: ProgramId,
    pub residual: &'a ResidualProgram,
    /// The registers of the function the body runs.
    pub registers: *mut Value,
    pub receiver: Value,
    pub captures: *const usize,
    pub lane_context: *mut (),
    /// The activations of the running function not pushed yet (`CALLEE_ACTIVATION_PENDING`).
    pub pending: usize,
    /// Whether the frame's heap bases are those a running body of the same run reads
    /// (`Vm::run_lane_method`): nothing allocated since that body checked them, so the
    /// entry does not check them again.
    pub bases_stand: bool,
    /// The locals the entry already knows its function reads, bound as they are: a lane call's
    /// cell entry knows its callee's (`enter_cell_body_in_lane`). `None`: the binding resolves them
    /// from the lane context (`dispatch_fast::body_locals`).
    pub locals: Option<crate::compiled::lane_types::BodyLocals>,
    /// The code offset of the resume stub a frame's entry re-enters the body at (`LaneMethod::resumes`):
    /// `None` enters the body's first record.
    pub resume: Option<usize>,
}

/// How a lane body is entered: from its caller's lane (`Top`), nested in a body that is running
/// (`Nested`), or through its entry cell by a call whose activation may not be pushed yet (`Cell`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EntryPath {
    Top,
    Nested,
    Cell,
}

/// The entry words one kind binds the same way, whatever its call (`EntryPath::rules`).
#[derive(Clone, Copy)]
pub struct EntryRules {
    /// Whether the run keeps the entry words of the body running around it (`Vm::run_lane_method`).
    pub nests: bool,
    /// Whether the run makes direct calls whatever its caller allows (else the caller's policy).
    pub always_direct: bool,
    /// Whether the run's activation is pending (`CALLEE_ACTIVATION_PENDING`) unless its leaf materialized it.
    pub callee_pending: bool,
    /// Whether the run's heap bases stand (`BodyRun::bases_stand`).
    pub bases_stand: bool,
    /// Whether the run's locals are its method's entry facts, not resolved from the lane context.
    pub method_locals: bool,
}

/// The entry words of each kind, indexed by `EntryPath as usize`.
const ENTRY_RULES: [EntryRules; 3] = [
    // Top: the caller's own lane, whose bases are checked as any entry checks them.
    EntryRules {
        nests: false,
        always_direct: false,
        callee_pending: false,
        bases_stand: false,
        method_locals: false,
    },
    // Nested: entered while a body runs, whose helper left the program's bases standing.
    EntryRules {
        nests: true,
        always_direct: true,
        callee_pending: false,
        bases_stand: true,
        method_locals: false,
    },
    // Cell: the callee's own window, whose locals the entry cell knows.
    EntryRules {
        nests: false,
        always_direct: false,
        callee_pending: true,
        bases_stand: false,
        method_locals: true,
    },
];

impl EntryPath {
    pub const fn rules(self) -> EntryRules {
        ENTRY_RULES[self as usize]
    }
}

/// The words every kind of entry takes from its driver: the body, its program and registers.
pub struct EntrySite<'a> {
    pub method: &'a LaneMethod,
    pub program: ProgramId,
    pub residual: &'a ResidualProgram,
    pub registers: *mut Value,
    pub receiver: Value,
    pub captures: *const usize,
    pub lane_context: *mut (),
    pub resume: Option<usize>,
}

/// What an entry takes from its call beyond its `EntrySite`.
#[derive(Clone, Copy)]
pub struct EntryCall {
    /// The caller's direct-call policy (`direct_calls_in_lane`); a `Nested` entry makes direct calls regardless.
    pub direct_calls: region_lend::CalleeEntries,
    /// Whether a `Cell` entry's leaf materialized its activation already (`materialize_running_leaf_in_lane`).
    pub materialized: bool,
}

impl<'a> BodyRun<'a> {
    /// The run of a body entered as `kind` at `site`, by `call`: the one constructor of a lane body's run.
    pub fn enter(kind: EntryPath, site: EntrySite<'a>, call: EntryCall) -> Self {
        let rules = kind.rules();
        BodyRun {
            method: site.method,
            direct_calls: if rules.always_direct {
                region_lend::CalleeEntries::Direct
            } else {
                call.direct_calls
            },
            program: site.program,
            residual: site.residual,
            registers: site.registers,
            receiver: site.receiver,
            captures: site.captures,
            lane_context: site.lane_context,
            pending: if rules.callee_pending && !call.materialized {
                CALLEE_ACTIVATION_PENDING
            } else {
                NO_PENDING_ACTIVATIONS
            },
            bases_stand: rules.bases_stand,
            locals: if rules.method_locals {
                site.method.entry_facts.locals()
            } else {
                None
            },
            resume: site.resume,
        }
    }
}

impl LaneStackEntry {
    /// Binds the per-entry stack words of a lane run's direct calls into `dispatch` (`bind_body_entry`).
    pub fn bind(&self, dispatch: &mut JsStepDispatch) {
        dispatch.head.lane_frames_end = self.frames_end;
        dispatch.head.lane_values_end = self.values_end;
    }
}

impl LaneStackStorage {
    /// Binds the storage addresses of a lane run's direct calls into `dispatch`, once per run
    /// (`BodyRunContext::bind_run`).
    pub fn bind(&self, dispatch: &mut JsStepDispatch) {
        dispatch.head.lane_values_top = self.values_top;
        dispatch.head.lane_activations_top = self.activations_top;
        dispatch.head.plain_depth = self.plain_depth;
        dispatch.head.plain_depth_limit = self.plain_depth_limit;
        dispatch.head.activation_count = self.activation_count;
        dispatch.head.activation_limit = self.activation_limit.as_ptr().expose_provenance();
        dispatch.head.body_table = self.body_table;
        dispatch.head.invalidation_table = self.invalidation_table;
        dispatch.head.body_top = self.body_top;
        dispatch.head.native_table = self.native_table;
    }
}

impl LaneStackWords {
    /// Binds all the stack words of a lane run's direct calls into `dispatch`, as a region's payload
    /// needs them (`region_lend::bind_stacks`).
    pub fn bind(&self, dispatch: &mut JsStepDispatch) {
        self.entry.bind(dispatch);
        self.storage.bind(dispatch);
    }
}

/// Whether a body names direct callees, which its direct call rows push.
fn names_direct_callees(run: &BodyRun) -> bool {
    run.method.calls.binds_frames()
}

/// The locals words of the frame's dispatch, which a body's run saves around its own entry.
///
/// # Safety
/// `frame` is the thread's lane frame; no reference into it is live.
unsafe fn saved_locals(frame: *mut BodyRunContext) -> (*mut Value, usize, u64) {
    // SAFETY: as the caller promises.
    let dispatch = unsafe { &(*frame).dispatch };
    (
        dispatch.native_locals,
        dispatch.local_count,
        dispatch.environment_storage,
    )
}

/// Restores the locals words `saved_locals` saved.
///
/// # Safety
/// As `saved_locals`.
unsafe fn restore_locals(frame: *mut BodyRunContext, locals: (*mut Value, usize, u64)) {
    // SAFETY: as the caller promises.
    let dispatch = unsafe { &mut (*frame).dispatch };
    (
        dispatch.native_locals,
        dispatch.local_count,
        dispatch.environment_storage,
    ) = locals;
}

/// The shadow frames `run`'s entry binds. A run starts with no native frames; a body entered through its
/// cell has an activation pending, which a leave pushes first: it makes no direct call, the frames
/// of which would sit above that activation's room. A body that names no direct callee pushes no frame
/// of its own (its call rows refuse to the helper row, which spills first), so it binds none: the
/// plain frames stay where they are, and its entry pays no spill of them (~800 Ir a richards body entry).
fn shadow_frames(run: &BodyRun) -> usize {
    if run.direct_calls == region_lend::CalleeEntries::Direct
        && run.pending == NO_PENDING_ACTIVATIONS
        && names_direct_callees(run)
    {
        SHADOW_FRAMES
    } else {
        0
    }
}

/// The entry `run` makes: the body's entry, or for a resume stub (`BodyRun::resume`) the resume thunk
/// (`ResumeTable::thunk`), which takes the stub's address as its captures word and writes no header word.
/// A stub's run therefore writes the captures word into the window's header itself, as `bind_captures` does
/// for a region.
///
/// # Safety
/// `run.registers` is the live window the run executes in, and `run.method` a placed body's when it resumes.
unsafe fn body_descriptor(run: &BodyRun, captures: u64) -> EntryDescriptor {
    let Some(stub) = run.resume else {
        return EntryDescriptor {
            kind: entry_protocol::EntryKind::Body,
            receiver: run.receiver.to_bits(),
            captures,
            registers: run.registers.cast_const().cast(),
            entry: run.method.entry,
        };
    };
    // SAFETY: as the caller promises.
    unsafe { resume_descriptor(run, stub, captures) }
}

/// The descriptor of `run`'s resume stub at `stub`: the body's resume thunk, which reads the captures word the run
/// writes into the window's header.
///
/// # Safety
/// As [`body_descriptor`].
unsafe fn resume_descriptor(run: &BodyRun, stub: usize, captures: u64) -> EntryDescriptor {
    let receiver = run.receiver.to_bits();
    let registers = run.registers.cast_const().cast();
    let base = run
        .method
        ._code
        .as_ref()
        .expect("a resume stub belongs to a placed body")
        .pointer();
    // SAFETY: the thunk is a routine of the body's code, of the lane body ABI.
    let entry = unsafe {
        std::mem::transmute::<*mut u8, quench_runtime::vm::engine_types::BodyEntry>(
            base.add(run.method.resumes.thunk()),
        )
    };
    // SAFETY: as the caller promises; the stub's rows read the header's captures word.
    unsafe {
        crate::compiled::lane_words::set_frame_word(
            run.registers,
            quench_runtime::staged::frame::CONTEXT_BODY,
            captures,
        )
    };
    EntryDescriptor {
        kind: entry_protocol::EntryKind::Body,
        receiver,
        captures: base as u64 + stub as u64,
        registers,
        entry,
    }
}

/// Binds the activation's locals of `run` into `dispatch` (`dispatch_fast::body_locals`).
///
/// # Safety
/// `dispatch` is the thread's lane frame's dispatch, and no reference into it is live.
unsafe fn bind_body_locals(dispatch: *mut JsStepDispatch, run: &BodyRun) {
    // SAFETY: as the caller promises; the body's registers are the frame's own.
    let locals = run.locals.unwrap_or_else(|| unsafe {
        crate::compiled::lane_interface::body_locals(
            run.lane_context,
            run.registers,
            crate::compiled::lane_types::LocalsOf::Body,
        )
    });
    // SAFETY: as the caller promises.
    unsafe {
        (
            (*dispatch).head.native_locals,
            (*dispatch).head.local_count,
            (*dispatch).head.environment_storage,
        ) = (locals.locals, locals.count, locals.environment);
    }
}

#[quench_macros::ext(CompiledLaneBodyRunVm)]
impl Vm {
    /// Runs `run`'s body; where it left, or that it returned.
    pub fn run_lane_body(&mut self, run: &BodyRun) -> LaneExit {
        let frame = frame_in_lane();
        self.programs.tier_events().record(Event::Entered);
        // SAFETY: the activation's capture slots outlive its body's run, which collects nothing.
        let (view, stores) = unsafe { crate::compiled::lane_words::capture_view(run.captures) };
        let (capture_values, capture_len) = view.unwrap_or((std::ptr::null(), 0));
        // SAFETY: the frame lives for the thread and is never moved once made; no reference
        // into it is held across the body's run, which may enter it again
        // (`run_lane_method`).
        let outer_locals = unsafe { saved_locals(frame) };
        let context = unsafe { self.bind_body_entry(frame, run) };
        let captures = entry_cell::capture_word(capture_values, capture_len, stores);
        // Every body takes the captures word as the entry's word; a stencil body's entry writes it to its
        // window's header (`entry_body`). The activation's receiver is in the header already (an arrow's
        // lexical one included), which the entry's receiver word is not.
        let descriptor = unsafe { body_descriptor(run, captures) };
        let callee = entry_protocol::entry_call(context as usize as u64);
        // SAFETY: the body was compiled for this function, never allocates or collects, and
        // reads only the registers, constants and heap bases bound above.
        let returned = unsafe { self.call_body(run, &descriptor, context) };
        // A body re-reads its locals' address after each call-out, and a run its call-outs make
        // binds its own: the run it returns into gets back the address it entered with.
        unsafe { restore_locals(frame, outer_locals) };
        // SAFETY: as above; a completing body wrote the record before it returned.
        let exit = entry_protocol::exit(&descriptor, callee, returned, || unsafe {
            (*frame).dispatch.head.returned_pc
        });
        self.record_body_exit(exit)
    }

    /// A call's entry of a published body through its cell (`dispatch_fast::enter_cell_body_in_lane`), as one
    /// step: the body's invalidation word, its window, locals and captures bound in the thread's lane frame,
    /// the call, and its exit. The run's words stand across the lane run's entries (`bind_run_words`).
    pub fn run_cell_body(&mut self, site: EntrySite<'_>, call: EntryCall) -> LaneExit {
        let run = BodyRun::enter(EntryPath::Cell, site, call);
        let lane = run.lane_context.cast::<quench_runtime::vm::engine_types::LaneContext>();
        // SAFETY: a body runs in the lane context its entry names, which outlives the run.
        let outer = unsafe { std::mem::replace(&mut (*lane).running_invalidation, run.method.invalidation.address()) };
        let frame = frame_in_lane();
        // SAFETY: the activation's capture slots outlive its body's run, which collects nothing.
        let (view, stores) = unsafe { crate::compiled::lane_words::capture_view(run.captures) };
        let (capture_values, capture_len) = view.unwrap_or((std::ptr::null(), 0));
        // SAFETY: the frame lives for the thread; no reference into it is held across the call.
        let outer_locals = unsafe { saved_locals(frame) };
        let context = unsafe { self.bind_body_entry(frame, &run) };
        let captures = entry_cell::capture_word(capture_values, capture_len, stores);
        // SAFETY: the window is the live activation the body runs in.
        let descriptor = unsafe { body_descriptor(&run, captures) };
        let callee = entry_protocol::entry_call(context as usize as u64);
        // SAFETY: the body was compiled for this function and reads only what the entry bound.
        let returned = unsafe { self.call_body(&run, &descriptor, context) };
        unsafe { restore_locals(frame, outer_locals) };
        let exit = entry_protocol::exit(&descriptor, callee, returned, || unsafe {
            (*frame).dispatch.head.returned_pc
        });
        // SAFETY: as above.
        unsafe { (*lane).running_invalidation = outer };
        exit
    }

    /// Records the exit of a body's run: `Returned` where the body returned.
    fn record_body_exit(&self, exit: LaneExit) -> LaneExit {
        self.programs.tier_events().record(Event::ended(exit));
        if let LaneExit::Returned { .. } = exit {
            self.programs.tier_events().record(Event::Returned);
        }
        exit
    }

    /// The words an entry of `run` binds in the thread's lane frame: those of its run
    /// (`BodyRunContext::bind_run`), its registers and its stack's room, past the `pending`
    /// activations. The frame's context.
    ///
    /// # Safety
    /// `frame` is the thread's lane frame; no reference into it is live.
    unsafe fn bind_body_entry(
        &mut self,
        frame: *mut BodyRunContext,
        run: &BodyRun,
    ) -> *mut CallContext {
        // SAFETY: as the caller promises.
        unsafe {
            debug_assert!(
                (*frame).scratch.len() >= run.method.scratch_width,
                "a body's publication sized the scratch window"
            );
            self.bind_run_words(frame, run);
            let dispatch = &raw mut (*frame).dispatch;
            (*dispatch).native_registers = run.registers;
            bind_body_locals(dispatch, run);
            if !run.bases_stand {
                (*dispatch).refresh_object_bases_at_entry(self);
            }
            let vm = self as *mut Self;
            (*dispatch).bind_lane_storage(vm);
            // A run's direct calls push their callees' windows and frames onto the lane stack's own
            // tops, which the dispatch points at: the shadow frames of `shadow_frames`.
            let entry = crate::compiled::lane_interface::stack_entry_in_lane(self, shadow_frames(run));
            Self::admit_direct_calls(frame, run);
            entry.bind(&mut *dispatch);
            &raw mut (*frame).context
        }
    }

    /// Admits the direct calls of an entry of `run` into `frame`: a body naming direct callees has direct call
    /// rows that push whether or not the run may make them (`run.direct_calls` sizes only the shadow frames), so
    /// in a leaf's window they refuse to the helper row. A body naming none has no such rows, so it skips the
    /// refusal.
    ///
    /// # Safety
    /// `frame` is the thread's lane frame; no reference into it is live.
    unsafe fn admit_direct_calls(frame: *mut BodyRunContext, run: &BodyRun) {
        // SAFETY: as the caller promises.
        unsafe {
            (*frame).admits_frames = run.direct_calls == region_lend::CalleeEntries::Direct && names_direct_callees(run);
            if names_direct_callees(run) {
                crate::compiled::lane_interface::refuse_direct_calls_in_leaf(run.lane_context, run.registers);
            }
        }
    }

    /// Binds the words of `run` that last once per run into the frame (`BodyRunContext::bind_run`),
    /// and checks that the run's field cache entries stand.
    ///
    /// # Safety
    /// As `bind_body_entry`.
    unsafe fn bind_run_words(&mut self, frame: *mut BodyRunContext, run: &BodyRun) {
        // SAFETY: as the caller promises.
        unsafe {
            let dispatch = &raw mut (*frame).dispatch;
            let bound = LaneRun {
                vm: std::ptr::from_ref(self).addr(),
                program_id: run.program,
                lane_context: run.lane_context.expose_provenance(),
                residual: std::ptr::from_ref(run.residual).addr(),
                stores_specialized: usize::from(self.specialized && run.residual.specialized),
                stack: self.lane_stack.values.top_word().addr(),
            };
            // A run's field cache entries and lane stack storage are bound once per run (`bind_run`), not per entry;
            // the frame's word follows a moved field table from then on (`Vm::rebind_lane_field_entries`).
            if (*frame).bind_run(
                bound,
                &self.execution.interrupt,
                || self.program_field_entries(run.program).unwrap_or(0),
                || crate::compiled::lane_interface::stack_storage_in_lane(self),
            ) {
                self.programs.tier_events().record(Event::RunBound);
            }
            debug_assert_eq!(
                (*dispatch).head.field_entries,
                self.program_field_entries(run.program).unwrap_or(0),
                "the run's field cache entries stand"
            );
        }
    }

    /// The call of `descriptor`'s entry on the context `bind_body_entry` made, through the
    /// fault-resuming trampoline where the body polls by fault.
    ///
    /// # Safety
    /// As `enter_body`, for `run`'s body and the registers `descriptor` names.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn call_body(
        &self,
        run: &BodyRun,
        descriptor: &EntryDescriptor,
        context: *mut CallContext,
    ) -> BodyReturn {
        // SAFETY: the frame's context is the one this entry owns until it returns.
        let context = unsafe { &mut *context };
        if run.method.fault_poll {
            // SAFETY: as the caller promises.
            return unsafe { self.call_polling_body(context, descriptor) };
        }
        // SAFETY: as the caller promises.
        unsafe {
            (descriptor.entry)(
                context,
                descriptor.receiver,
                descriptor.captures,
                descriptor.registers,
            )
        }
    }

    /// `call_body` of a body that polls by fault: through the trampoline that resumes the fault,
    /// which lands in the entry that owns it. Out of line, so the other bodies' call is the
    /// entry's own.
    ///
    /// # Safety
    /// As `call_body`.
    #[inline(never)]
    unsafe fn call_polling_body(
        &self,
        context: &mut CallContext,
        descriptor: &EntryDescriptor,
    ) -> BodyReturn {
        // SAFETY: this entry owns the TLS binding until it returns. Reentrant entries
        // checkpoint it in `run_lane_method`; the run bound the rest of it.
        context.bind_poll_page(native_poll_page(&self.execution.interrupt));
        // SAFETY: as the caller promises.
        unsafe { entry_protocol::enter(context, descriptor) }
    }
}
