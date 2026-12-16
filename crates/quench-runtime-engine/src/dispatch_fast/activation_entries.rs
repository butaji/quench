//! The activation entries of the lane: a passed call's activation, a native call's completion, and a loop edge's step.

use super::*;

/// The activation of a `passed_target_in_lane` with receiver `this` and the `passed` values:
/// an environment activation, a settling one (`begin_settling_in_lane`), a plain call's push where
/// the callee keeps nothing past its parameters, or a keeping one, which keeps them; either may
/// enter another program (`Completion::Cross`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn activate_passed_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    if target.entry == CallEntry::Settles {
        // The promise's allocation follows the read, so a listed call's `Listed::Held` values are copied.
        let values = quench_runtime::vm::call_arguments::CallArguments::from_slice(passed);
        return begin_settling_in_lane(cx, (r, ip), target, values.as_slice(), this);
    }
    if target.entry == CallEntry::Environment {
        return quench_runtime::staged::call_activation::step_activation_of(
            &mut read_stage(cx),
            &mut LaneEnvironmentCall {
                cx,
                r,
                ip,
                target,
                passed,
                this,
                constructs: false,
            },
            (),
        );
    }
    activate_kept_in_lane::<true>(cx, r, ip, target, passed, this)
}

/// The lane `Call` record `i` completed with `value` (`call_complete::step_call_completed_of` over
/// `LaneCompleted`): in its result register, or returned from the caller for a call that returns its
/// result; the general path for `None`.
#[inline]
pub(crate) fn native_complete_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    value: Option<Value>,
) -> Resumed {
    let Some(value) = value else {
        return Resumed::Exit(exit(cx, LaneExit::At(ip as usize)));
    };
    let mut call = lane_native_calls::LaneCompleted { cx, ip };
    quench_runtime::staged::call_complete::step_call_completed_of(
        &mut read_stage(cx),
        &mut call,
        Register::from_raw(i.a),
        value.to_bits(),
    )
}

/// The staged `BackEdge` row over a frame at a loop's edge (`LaneFrame::at_loop_edge`), which the loop
/// handlers of this module's children share: whether the edge continues plainly.
#[inline]
pub(crate) fn loop_edge_step(cx: *mut LaneContext, frame: &mut lane_frame::LaneFrame<ACC_NONE>) -> bool {
    let stage = &mut read_stage(cx);
    matches!(
        step_back_edge_of::<quench_runtime::staged::op_kind::kind_types::BackEdge_, _, _>(stage, frame, ()),
        Step::Value(_)
    )
}
