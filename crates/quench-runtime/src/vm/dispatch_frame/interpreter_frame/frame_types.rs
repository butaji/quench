//! The interpreter frame's types: the fact a register keeps, the control a row ends in, how a staged
//! row ends in the general loop, and the frame the rows borrow.

use super::*;

/// The fact the interpreter keeps about a register: how its word becomes a `Value`. A staged
/// numeric row defines a binary64 result as its raw bits, which the write boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum InterpreterFact {
    Value,
    Double,
}

/// Where the interpreter frame's row goes beyond an edge: a return or a raise (the frame's
/// completion).
pub(in crate::vm) enum InterpreterControl {
    Edge(Edge),
    Return(Value),
    Throw(Value),
}

/// How a staged row ends in the general loop: the edge it takes, that the arm's own path runs the
/// instruction, or the step result the VM's run stops with.
pub(in crate::vm) enum RowRun {
    Done(Edge),
    Declined,
    Stop(Result<StepResult, JsError>),
}

impl RowRun {
    /// The step a staged row reports when it completed or stopped the frame; `None` when it declined.
    pub(in crate::vm) fn completed(self) -> Option<Result<StepResult, JsError>> {
        match self {
            RowRun::Done(_) => Some(Ok(StepResult::Continue)),
            RowRun::Stop(stop) => Some(stop),
            RowRun::Declined => None,
        }
    }
}

/// The running frame's register file and local slots, and the VM the row's calls answer through,
/// borrowed for one staged row.
pub(in crate::vm) struct InterpreterFrame<'a> {
    /// The running VM (`InterpreterFrame::step_row`). The row runner holds no other reference into
    /// the VM while the row runs, so the frame's calls are its only access to it.
    pub(super) vm: *mut Vm,
    pub(super) program: &'a ResidualProgram,
    pub(super) site: CallSite,
    pub(super) registers: *mut Value,
    pub(super) locals: *mut Value,
    pub(super) locals_len: usize,
    /// The function of a captured activation, whose environment holds the slots it keeps there
    /// (`Function::local_slot_uses_environment`): the frame's locals of those slots are stale since
    /// the capture (`Vm::promote_frame_environment`), so a local row leaves them to the owner step.
    /// `None` while the activation keeps every slot in its locals.
    pub(super) environment_function: Option<&'a crate::bytecode::Function>,
    /// The error a VM call raised. The row answers `None` after raising, and the runner throws
    /// this rather than running the operation again on its miss path.
    pub(super) raised: Option<JsError>,
    /// Whether a read's getter may run as an in-place activation (`Vm::load_field_step`): the caller's
    /// `allow_inline_calls`, which `step` passes down.
    pub(super) allow_inline_calls: bool,
    /// The activation a read's getter pushed, which the row stops the run on (`step_row`).
    pub(super) pushed: Option<StepResult>,
    /// The record the row runs, whose operands a call's activation reads (`CallFrame::call_activate`).
    pub(super) instruction: WideInstruction,
}
