//! The completion and exception statuses of a lane body, and the statuses of its native calls.

/// The status of a lane body whose activation completes: its result word holds the value,
/// and `JsStepDispatch::returned_pc` the record that completes it (`LaneExit::Returned`). It
/// sits below the return statuses and above every small status.
/// The lane body's completion and exception statuses, defined once in `quench_facts::call_record::LaneStatus`.
/// `Returned`: the activation completes, its result word holds the value and `JsStepDispatch::returned_pc`
/// names the completing record. `Threw`: the exception is in `Vm::lane_raised` and `returned_pc` names the
/// record that raised it (`LaneExit::Threw`), which native callers unwind through.
pub use quench_facts::call_record::{LANE_BODY_RETIRED, LANE_BODY_RETURNED, LANE_BODY_THREW};

/// What a lane body's native call (`dispatch_fast::body_call_helper`) did: completed, with its
/// result in the call's register; missed before any effect, so the body leaves at the call;
/// or left the lane in the callee's activation it made.
/// Termination is terminal: the outer native body must not reconstruct or replay a call.
pub use quench_facts::call_record::{
    LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_HOLDS, LANE_CALL_LEFT, LANE_CALL_MISSED,
    LANE_CALL_RETIRED, LANE_CALL_TERMINATED,
};
