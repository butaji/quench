//! A lane body's calls of natives: a native that completes in place writes its value to the call's
//! register, and any other is called out of line (`body_native_out_in_lane`).
use super::super::body_forms::BodyCall;
use super::super::{body_calls, lane_body_stats, regexp_calls};
use super::*;
use quench_runtime::staged::call_complete::concrete_write_call_result;

/// The native `callee` is, where it is one.
fn callee_native(vm: &Vm, callee: Value) -> Option<Native> {
    match vm.function_record(callee) {
        Some(FunctionRecord {
            kind: FunctionKind::Native(native),
            ..
        }) => Some(*native),
        _ => None,
    }
}

/// The value a native call answers in place (`Vm::in_place_native_value`), else its steady RegExp
/// method call (`steady_regexp_in_lane`).
fn native_value_in_place(
    cx: *mut LaneContext,
    call: &BodyCall,
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    (callee, receiver): (Value, Value),
    args: &[Value],
) -> Option<Value> {
    vm.in_place_native_value(code, native, callee, receiver, args)
        .or_else(|| {
            regexp_calls::steady_regexp_in_lane(cx, unsafe { &*call.ip }, native, receiver, args)
                .and_then(Result::ok)
        })
}

/// The outcome of a call of `native` that no place answers: a returning call leaves the body at the
/// call, any other is the native's, called out of line (`body_native_out_in_lane`).
fn body_native_unanswered(
    cx: *mut LaneContext,
    call: &BodyCall,
    vm: &mut Vm,
    native: Native,
    (callee, receiver): (Value, Value),
    args: &[Value],
) -> (u64, bool) {
    if call.site.returns {
        return (
            lane_body_stats::miss(vm, lane_body_stats::Miss::Returning),
            false,
        );
    }
    (
        body_native_out_in_lane(cx, call, native, (callee, receiver), args),
        false,
    )
}

/// A lane body's call of a native: one that completes in place (`Vm::in_place_native_value`: no
/// guest code, no raised error, no frame observed) writes its value to the call's register, which
/// the body reads as it reads a completed script call's, so the body stays native across
/// `Math.imul`, a string method or a collection read. Any other native is called out
/// (`body_native_out_in_lane`). A call that returns its result is a miss, which leaves the body at the call.
/// And whether the native answered in place, which pushed no frame (`body_calls::body_call_status`).
pub(crate) fn body_native_call_in_lane(
    cx: *mut LaneContext,
    call: &BodyCall,
    callee: Value,
    receiver: Value,
) -> (u64, bool) {
    use crate::compiled::LANE_CALL_COMPLETED;
    let vm = unsafe { vm(cx) };
    let Some(native) = callee_native(vm, callee) else {
        return (
            lane_body_stats::miss(vm, lane_body_stats::Miss::NativeNotNative),
            false,
        );
    };
    // SAFETY: the context's program outlives the lane run; the values are registers of the
    // running function, which the native reads before anything can move them. A RegExp method takes the interpreter's steady call (`steady_regexp_in_lane`).
    let (code, args) = unsafe { (&*(*cx).code, call.values()) };
    if quench_runtime::fallback::on() {
        crate::dispatch_fast::fallback_sites::opaque_native(cx, call, code, native);
    }
    let Some(value) = native_value_in_place(cx, call, vm, code, native, (callee, receiver), &args)
    else {
        return body_native_unanswered(cx, call, vm, native, (callee, receiver), &args);
    };
    // A returning call's value completes the body: it reads the call's register, as it does a
    // returning script call's (`Lowering::return_register`, `steps::completing`).
    note_allocation(vm);
    concrete_write_call_result(
        call.registers.0.expose_provenance() as u64,
        call.site.result,
        value,
    );
    (LANE_CALL_COMPLETED, true)
}

/// `body_native_call_in_lane` of a native that is not in place: the lane's own call of it
/// (`call_native_in_lane`), beside the body's activations where the native allows, else from the
/// frame, so the callbacks it makes run as activations of the lane above the body
/// (`Vm::deferred_callback_in_lane`, `Vm::native_callback_in_lane`) and their returns go back to the
/// native, which returns to the body. `LANE_CALL_COMPLETED` with the value in the call's
/// register; `LANE_CALL_LEFT` where the native made the body's activations frames, whose
/// registers then hold it and which continue at the next record; `LANE_CALL_MISSED` where the
/// native is not one the lane calls or raised (the error stashed in `Vm::lane_raised` for the
/// general path, as `lane_body_value_step`'s).
fn body_native_out_in_lane(
    cx: *mut LaneContext,
    call: &super::body_forms::BodyCall,
    native: Native,
    (callee, receiver): (Value, Value),
    args: &[Value],
) -> u64 {
    use crate::compiled::LANE_CALL_COMPLETED;
    let ip = call.ip;
    // An array callback method's callbacks are activations of the lane (`begin_array_iteration_in_lane`).
    if native.is_array_callback()
        && let Some(status) = body_array_iteration_in_lane(cx, ip, native, receiver, args)
    {
        return status;
    }
    let Some(value) = call_native_in_lane(cx, ip, native, callee, receiver, args) else {
        return lane_body_stats::miss(unsafe { vm(cx) }, lane_body_stats::Miss::NativeNotCompleted);
    };
    // Guest code the native ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    concrete_write_call_result(after.0.expose_provenance() as u64, call.site.result, value);
    if after.0 == call.registers.0 {
        return LANE_CALL_COMPLETED;
    }
    body_calls::left_at(cx, following(ip), value)
}
