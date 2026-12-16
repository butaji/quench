use super::*;
mod interpreter_frame;
mod loop_stack;
pub(super) use interpreter_frame::{InterpreterFrame, RowRun};
mod materialized_stops;
mod frame_handle;
pub use frame_handle::{FrameHandle, Live};

/// Values a pooled frame's buffers keep across activations; larger buffers are shrunk.
const RETAINED_FRAME_VALUES: usize = 256;

#[quench_macros::test_visible]
#[derive(Clone, Copy)]
pub struct GeneralCodeCursor {
    program: ProgramId,
    pub(super) function: u32,
    code: *const Instr,
    wide: *const WideInstruction,
    /// Fixed-width expansion of `code`; null while the function is cold.
    decoded: *const WideInstruction,
    /// The function's lane view, or null where the lane does not run.
    pub(super) lane: *const crate::vm::engine_types::LaneView,
    /// The loop work the activation did in the general path while it may still gain a view
    /// (`note_back_edge`); `None` once it cannot.
    back_edges: Option<HotLoop>,
}

/// Issued only by the interpreter when a jump reaches its own or an earlier PC.
/// All back edges to the same header in one function count toward one promotion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TakenBackEdge {
    function: u32,
    header: u32,
}

/// A view-less JavaScript activation's loop work so far (`Vm::note_back_edge`). Its back edges are
/// counted per loop in the program's `loop_runs`; the work is a budget, not a count.
#[quench_macros::test_visible]
#[derive(Clone, Copy)]
struct HotLoop {
    /// The instructions this activation's back edges spanned, and the span at which the loop has
    /// repaid a view of the whole function (`LANE_VIEW_LOOP_PAYBACK` per instruction).
    work: u32,
    due: u32,
}

impl HotLoop {
    fn of(function: &crate::bytecode::Function) -> Self {
        let instructions = u32::try_from(function.code.len()).unwrap_or(u32::MAX);
        Self {
            work: 0,
            due: instructions.saturating_mul(LANE_VIEW_LOOP_PAYBACK),
        }
    }
}

use crate::vm::tier_policy::LANE_VIEW_LOOP_PAYBACK;

mod frame_activation;
mod frame_arguments;
mod frame_environments;
mod frame_pushes;
mod general_loop;
mod general_loop_arms;
mod general_loop_returns;
mod general_loop_unwind;
use general_loop::{Flow, GeneralLoop};
mod lane_exit_frames;
/// A caller suspended by an in-loop frame push, resumed when its callee completes. The callee's frame is held by
/// its live handle, which the callee's return or unwind consumes; the record is what the caller resumes from.
pub struct PendingGeneralCall {
    pub callee: FrameHandle<Live>,
    pub record: CallRecord,
}

impl PendingGeneralCall {
    /// Splits the pending call into its callee's handle, consumed by the callee's retirement, and its record.
    pub fn split(self) -> (FrameHandle<Live>, CallRecord) {
        (self.callee, self.record)
    }
}

crate::delegate_deref!(mut PendingGeneralCall => CallRecord, record);

/// The caller side of a pending call: where it resumes and what its return stores.
pub struct CallRecord {
    pub caller: usize,
    /// The caller's cursor, still valid on resume: the residual outlives the loop and a hot
    /// decoding, once built, never moves; a cold caller simply keeps reading packed code.
    /// Lane calls leave it to the general loop, which derives it only if it resumes the caller.
    pub caller_cursor: Option<GeneralCodeCursor>,
    pub call_pc: u32,
    pub destination: Register,
    /// Constructor substitution, promise settlement or generator resumption;
    /// ordinary calls yield the returned value directly.
    pub completion: CallCompletion,
    /// The call falls into a return of its result: the caller completes with the callee's
    /// value instead of storing it. Sloppy callers keep their frame (it stays visible to
    /// legacy `caller` reflection), so this chains returns rather than replacing frames.
    pub returns: bool,
    /// `None` only for a lane activation materialized past the guest-call budget, which
    /// `WASM_ACTIVATION_LIMIT` bounds instead.
    pub call_guard: Option<crate::stack::GuestCallGuard>,
    /// The caller's program when the callee belongs to another one: the return or unwind
    /// into the caller makes it executing again. `None` when both share their program.
    pub caller_program: Option<SavedProgram>,
}

/// Already materialized calls, adopted by the ordinary return/unwind loop before resuming.
pub struct RecoveredCalls {
    pub(super) calls: Vec<PendingGeneralCall>,
    pub(super) failure: Option<(u32, JsError)>,
}

/// Where a lane run that no general loop started left its frames (`Vm::native_callback_in_lane`):
/// the program the innermost executes and the error a call the lane made raised there, which
/// the general loop resumes with as it does after its own lane run.
pub struct LaneStop {
    pub executing: ExecutingProgram,
    pub raised: Option<JsError>,
}

/// Where a general loop resumes its entry frame other than at its PC: after a lane run
/// (`LaneStop`).
pub(super) enum GeneralResume {
    Lane(LaneStop),
}

/// The general loop's executing program: its id and the residual keeping it alive (`None`
/// for the loop's entry program).
pub struct ExecutingProgram {
    pub id: ProgramId,
    pub retained: Option<Rc<ResidualProgram>>,
}

impl ExecutingProgram {
    /// The residual the executing program runs: its retained residual, else the loop's entry.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn residual<'a>(&'a self, entry_program: &'a ResidualProgram) -> &'a ResidualProgram {
        self.retained.as_deref().unwrap_or(entry_program)
    }
}

impl Frame {
    /// Sets the fields every activation places: its function, program, entry PC, environment,
    /// receiver and `with` base. The caller sets its context and `fixed_this`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn place(&mut self, id: u32, program: ProgramId, env: Value, this: Value, with_base: usize, region_base: crate::vm::placements::RegionMark) {
        self.function = id;
        self.program = program;
        self.pc = 0;
        self.pc_is_resume = true;
        self.binding_site_pc = None;
        self.env = env;
        self.this = this;
        self.captured = false;
        self.with_base = with_base;
        self.region_base = region_base;
    }
}

/// Whether an activation's `this` is fixed on its frame (`Frame::fixed_this`): the activation binds its
/// own receiver (`inherits_this` is false: an arrow or an eval reads a lexical `this` instead), and the
/// receiver is initialized (a derived constructor's stays deleted until `super()`). Every frame's
/// `fixed_this` is derived through this one predicate.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn this_is_fixed(inherits_this: bool, this: Value) -> bool {
    !inherits_this && !this.is_deleted()
}

/// An executing program set aside while an in-loop callee of another program runs.
pub struct SavedProgram {
    pub id: ProgramId,
    /// The residual that kept it alive, `None` for the loop's entry program.
    pub retained: Option<Rc<ResidualProgram>>,
}

/// Activations the dispatch loop holds before a Wasm call exhausts the call
/// stack. A Wasm call in the loop pushes a heap frame instead of recursing
/// natively, so the native stack guard does not bound it; the guest call
/// depth does.
pub const WASM_ACTIVATION_LIMIT: usize = crate::stack::MAX_GUEST_CALL_DEPTH;

impl GeneralCodeCursor {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn instruction(self, pc: usize) -> WideInstruction {
        // SAFETY: residual validation establishes every reachable PC and wide
        // operand index, and `decoded` has one entry per code word. This cursor stays local
        // to `run_frame_general_until`: the borrowed entry residual remains alive for the
        // whole call, and a switched residual is retained by `current_program` until the
        // cursor is refreshed. Inline frame pushes are restricted to the same program. The
        // loop refreshes the cursor whenever the active frame changes.
        if !self.decoded.is_null() {
            return unsafe { *self.decoded.add(pc) };
        }
        let packed = unsafe { *self.code.add(pc) };
        if packed.is_wide() {
            // SAFETY: the same validation guarantees this packed wide index is
            // within the current function's wide-instruction table.
            unsafe { *self.wide.add(packed.wide_index()) }
        } else {
            packed.as_wide()
        }
    }
}

impl Vm {
    /// Whether a frame entry may run the lane: execution-only support runs it only for a program
    /// with a loaded AOT image (`Vm::may_run_in_lane`).
    const FRAME_ENTRY_LANE_RUNS: bool = crate::DYNAMIC_EXECUTION_ENABLED;

    /// The general dispatch loop of `run_frame_general_until`, whose caller restores the active
    /// program and realm around it; from a `resume`, it continues where that left.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn run_general_loop<const STOPS: bool>(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        stop_pc: Option<usize>,
        initial_error: Option<JsError>,
        allow_inline_calls: bool,
        pending_calls: &mut Vec<PendingGeneralCall>,
        resume: Option<GeneralResume>,
    ) -> Result<FrameOutcome, JsError> {
        let (executing, raised, entered) = self.resumed_program(frame, resume);
        let returned_in_lane = self.lane.completion.take_returned();
        let _guest_frame = self.wasm_entry_frame_guard(entry_program, frame)?;
        let (_stack, raised) = self.enter_general_loop_stack(entry_program.kind, raised)?;
        let mut state = GeneralLoop {
            returned_in_lane,
            entered,
            ..self.general_loop_state::<STOPS>(
                entry_program,
                frame,
                stop_pc,
                allow_inline_calls,
                pending_calls,
                executing,
            )
        };
        self.begin_general_loop(&mut state, initial_error, raised)?;
        loop {
            if let Flow::Done(outcome) = self.general_iteration::<STOPS>(&mut state)? {
                return Ok(outcome);
            }
        }
    }

    pub(super) fn run_coroutine_general_loop(
        &mut self,
        entry_program: &ResidualProgram,
        frame: usize,
        pending_calls: &mut Vec<PendingGeneralCall>,
        initial_return: Option<Value>,
    ) -> Result<FrameOutcome, JsError> {
        let executing = ExecutingProgram {
            id: self.frames[frame].program,
            retained: None,
        };
        let (_stack, _) = self.enter_general_loop_stack(entry_program.kind, None)?;
        let mut state = self.general_loop_state::<false>(
            entry_program,
            frame,
            None,
            true,
            pending_calls,
            executing,
        );
        self.begin_general_loop(&mut state, None, None)?;
        if let Some(value) = initial_return
            && let Flow::Done(outcome) = self.return_through_pending_calls(&mut state, value, None)?
        {
            return Ok(outcome);
        }
        loop {
            if let Flow::Done(outcome) = self.general_iteration::<false>(&mut state)? {
                return Ok(outcome);
            }
        }
    }
}

/// The slots of the environment a promotion makes of `locals`: those the `selective` capture list
/// names, moved out and left deleted behind, or, with no list, all of them, which leave the locals
/// empty.
fn captured_slots(
    locals: &mut Vec<Value>,
    selective: Option<&[u16]>,
    runs: &mut crate::heap::EnvironmentRuns,
) -> crate::heap::EnvironmentRun {
    let Some(captured) = selective else {
        let slots = runs.copy_from_values(locals.iter().copied());
        locals.clear();
        return slots;
    };
    // `captured` is sorted, so one merge pass over the locals finds its slots.
    let mut pending = captured.iter().copied().peekable();
    runs.copy_from_values(locals.iter_mut().enumerate().map(
        |(slot, value)| {
            while pending
                .next_if(|captured| usize::from(*captured) < slot)
                .is_some()
            {}
            if pending
                .next_if(|captured| usize::from(*captured) == slot)
                .is_some()
            {
                std::mem::replace(value, Value::DELETED)
            } else {
                Value::DELETED
            }
        },
    ))
}
