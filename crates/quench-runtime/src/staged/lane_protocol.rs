//! The lane call protocol's helper routing: what a helper call returns (`LaneCall`) and where each
//! return sends the call row. Mounted by `quench_bjit::call_record` beside `call_outcome.rs`, which
//! owns every body and entry status (`CallOutcome`, `LaneStatus`) this file's leaves are.
//!
//! This file depends on nothing but `core` and its sibling `call_outcome`, so the host crate
//! (`quench-bjit`) and the stencil build compile the same routing. The Stage-generic steps the
//! stencils run over them live in `protocol.rs`.
//!
//! Two status domains share numbers: a helper's return (`LaneCall`) and a body's status
//! (`LaneStatus`) both use `1` (`LANE_CALL_MISSED`, `NATIVE_JS_STOPPED`).

use super::call_outcome::{LANE_BODY_RETIRED, LANE_BODY_THREW, NATIVE_JS_STOPPED, TERMINATED_STATUS};

/// What a helper call returned (`vm::compiled::LANE_CALL_*`): completed with its result in the
/// call's register, missed before any effect, left the lane inside the callee's activation,
/// terminated the run, a call-out that decides a comparison held, the callee's body ended by an
/// exception (its activation popped, the exception waiting in `Vm::lane_raised`), or a completed
/// step that branched (a conditional jump, taken).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneCall {
    Completed = 0,
    Missed = 1,
    Left = 2,
    Terminated = 3,
    /// `LANE_CALL_COMPLETED` is the comparison's not-holding completion.
    Holds = 4,
    Raised = 5,
    Branched = 6,
    /// The step ran guest code that retired the body it was called from: the value is the lane's
    /// accumulator (`callee_acc`), which the lane resumes the caller with (`LANE_BODY_RETIRED`).
    Retired = 7,
}

/// The result word of a stop inside a callee's activation (`LaneExit::Callee`), with `NATIVE_JS_STOPPED`.
pub const CALLEE_EXIT: u64 = 1 << 63;

/// The tag bit a body-table entry holds once the body it names is retired during an activation of it
/// (`LaneStack::retire_named_bodies`): a direct call's return reads it on the caller's entry, so the
/// entry's address bits stay the body's, and an entry no body names holds 0.
pub const RETIRED_BODY_BIT: u64 = 1;

pub const LANE_CALL_COMPLETED: u64 = LaneCall::Completed as u64;
pub const LANE_CALL_MISSED: u64 = LaneCall::Missed as u64;
pub const LANE_CALL_LEFT: u64 = LaneCall::Left as u64;
pub const LANE_CALL_TERMINATED: u64 = LaneCall::Terminated as u64;
pub const LANE_CALL_HOLDS: u64 = LaneCall::Holds as u64;
pub const LANE_CALL_RAISED: u64 = LaneCall::Raised as u64;
pub const LANE_CALL_BRANCHED: u64 = LaneCall::Branched as u64;
pub const LANE_CALL_RETIRED: u64 = LaneCall::Retired as u64;

/// Where a helper call's status sends the call row (`call_helper`'s successors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Continues at the next row.
    Next,
    /// Continues at the reloads of the registers live at the jump's target.
    Taken,
    /// Nothing ran: leaves at the call's pc.
    Missed,
    /// Leaves the lane with the leave's status (`leave_status`).
    Leaves(Leave),
}

/// How a call row leaves the lane once its callee has run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Stopped inside the callee's activation.
    Callee,
    /// The callee's body ended by an exception: the call's pc is recorded first.
    Raised,
    /// The run terminated.
    Terminated,
    /// The caller's body was retired during the call: the lane resumes the caller at the call's return PC.
    Retired,
}

impl Leave {
    /// The (status, word) the lane's exit receives.
    pub const fn status(self) -> (u32, u64) {
        match self {
            Leave::Callee => (NATIVE_JS_STOPPED, CALLEE_EXIT),
            Leave::Raised => (LANE_BODY_THREW, 0),
            Leave::Terminated => (TERMINATED_STATUS, 0),
            Leave::Retired => (LANE_BODY_RETIRED, 0),
        }
    }
}

/// The successor a helper's `status` selects. Any status but the four the rows continue or leave by
/// terminates the run, as the helper row always did.
pub fn helper_outcome(status: u64) -> Outcome {
    match status {
        LANE_CALL_COMPLETED => Outcome::Next,
        LANE_CALL_BRANCHED => Outcome::Taken,
        LANE_CALL_MISSED => Outcome::Missed,
        LANE_CALL_LEFT => Outcome::Leaves(Leave::Callee),
        LANE_CALL_RAISED => Outcome::Leaves(Leave::Raised),
        LANE_CALL_RETIRED => Outcome::Leaves(Leave::Retired),
        _ => Outcome::Leaves(Leave::Terminated),
    }
}
