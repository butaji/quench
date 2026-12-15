//! The one funnel every lane helper's status passes through on its return to compiled code (`complete`).
//! A helper that ran guest code may have retired the body it was called from: that body's invalidation
//! word (`LaneMethod::invalidation`) is then set, and a call that completed ends the body instead, as
//! `LANE_CALL_RETIRED` with the value it wrote in `callee_acc` (`LaneExit::Retired`).

use super::*;
use crate::compiled::LANE_CALL_RETIRED;
use quench_rows::session::{HelperOutcome, HelperRuns, Session};

/// `step`, a helper's work on the call record at `call_pc` of the running body of lane `context`, whose status
/// returns through the retirement check. The calling body's word is read before `step` runs. A completed
/// status whose word is then set becomes `LANE_CALL_RETIRED`, with the record's result register in `callee_acc`.
/// A zero `context` (an ahead body with no lane run) has no calling body, so its status is `step`'s.
pub(crate) fn complete(context: u64, call_pc: u64, step: impl FnOnce() -> u64) -> u64 {
    if context == 0 {
        return step();
    }
    let cx = context as usize as *mut LaneContext;
    let calling = calling_invalidation(cx);
    let status = step();
    if Session::<HelperRuns>::started(context).complete(status) == HelperOutcome::Next
        && invalidation_set(calling)
    {
        // SAFETY: `cx` is the running lane's, and `call_pc` a record of its running body.
        unsafe { retired_value_into_acc(cx, call_pc) };
        return LANE_CALL_RETIRED;
    }
    status
}

/// The invalidation word (`LaneMethod::invalidation`) of the body a helper's call is made from, after the frames
/// are linked and the running leaf materialized (the prefix `in_innermost_frame` makes): the innermost native
/// frame's body where one stands, else the body the lane entered (`LaneContext::running_invalidation`). Zero for none.
fn calling_invalidation(cx: *mut LaneContext) -> usize {
    let vm = unsafe { vm(cx) };
    vm.link_natives(cx);
    super::leaf_calls::materialize_running_leaf_in_lane(cx);
    match vm.lane_stack.top_native() {
        // SAFETY: a native frame's body is the live `LaneMethod` its header names.
        Some(frame) => unsafe {
            (*(frame.body as *const crate::compiled::LaneMethod))
                .invalidation
                .address()
        },
        // SAFETY: the running lane's context.
        None => unsafe { (*cx).running_invalidation },
    }
}

/// Whether the invalidation word `word` is set: the body it belongs to retired (zero names no body).
fn invalidation_set(word: usize) -> bool {
    // SAFETY: a running body's word outlives its run (`LaneMethod::invalidation`).
    word != 0 && unsafe { *(word as *const u64) } != 0
}

/// Stores the value the completed call at record `call_pc` wrote to its result register in `callee_acc`, the
/// value a `Retired` leave carries (`leave_by`).
///
/// # Safety
/// `cx` is the running lane's, and `call_pc` a record of its running function.
unsafe fn retired_value_into_acc(cx: *mut LaneContext, call_pc: u64) {
    let body = running_body_in_lane(cx);
    let register = body.widened(body.code[call_pc as usize]).result_register();
    // SAFETY: the running lane's registers, as the record's result register names them.
    unsafe { (*cx).callee.callee_acc = (*cx).registers.get(register) };
}
