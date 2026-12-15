//! The values a completed frame yields: its innermost `then`, its result and the value a native caller reads.

use super::*;

#[inline]
pub(super) fn innermost_then(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    top: &ActivationView,
    completion: Option<Completion>,
    value: Value,
) -> Result<Value, Resumed> {
    if completion == Some(Completion::ToWasm) {
        return Err(lane_complete_to_wasm(cx, ip, value));
    }
    if is_derived_construct(cx, top) {
        return Err(Resumed::Exit(frame_return(vm, ip, value)));
    }
    if proxy_traps::trap_result_needs_general_path(vm, top.payload(), value) {
        return Err(Resumed::Exit(frame_return(vm, ip, value)));
    }
    if completion != Some(Completion::SettlesPromise) {
        return Ok(Value::UNDEFINED);
    }
    match settled_then_in_lane(vm, value) {
        Some(then) => Ok(then),
        None => Err(Resumed::Exit(frame_return(vm, ip, value))),
    }
}

/// The value a popped frame hands its caller (`Ok`), or the resumption that ends the run instead (`Err`).
#[inline]
pub(super) fn frame_result(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: &ActivationView,
    this: Value,
    caller_memory: MemoryView,
    value: Value,
    then: Value,
) -> Result<Value, Resumed> {
    let Some(completion) = frame.completion() else {
        return Ok(export_frame_value(cx, vm, frame, value));
    };
    if let Some(ended) = native_completion_resumption(cx, frame, completion, caller_memory, value) {
        return Err(ended);
    }
    Ok(completed_frame_value(
        cx, vm, frame, completion, this, value, then,
    ))
}

/// The resumption a native's completion ends the run with (a callback's end, an array step, a generator's return, a
/// request's), whatever the native's own call record is. `None` for any other completion.
#[inline]
pub(super) fn native_completion_resumption(
    cx: *mut LaneContext,
    frame: &ActivationView,
    completion: Completion,
    caller_memory: MemoryView,
    value: Value,
) -> Option<Resumed> {
    if let Some(ended) = body_calls::ends_run(cx, frame, completion, value) {
        return Some(ended);
    }
    if completion == Completion::ArrayStep {
        return Some(step_array_iteration_in_lane(cx, frame, value));
    }
    if completion.is_generator() {
        return Some(generator_returned_in_lane(cx, frame, caller_memory, value));
    }
    if completion == Completion::AsyncRequest {
        return Some(async_requests::request_returned_in_lane(
            cx,
            frame,
            caller_memory,
            value,
        ));
    }
    None
}

/// The value a script frame's completion hands its caller: the caller's program entered where it differs, the
/// completed value, and a settling call's resolution.
#[inline]
pub(super) fn completed_frame_value(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: &ActivationView,
    completion: Completion,
    this: Value,
    mut value: Value,
    then: Value,
) -> Value {
    // [[Construct]] of an ordinary constructor yields its returned object, otherwise the receiver it allocated. A
    // trap of another program (`AccessorCall::trap_target`) completes as a trap and leaves its program the same way.
    if completion.crosses() || frame.caller_program() != unsafe { (*cx).program } {
        enter_program_in_lane(cx, frame.caller_program());
    }
    value = setters::completed_value(vm, frame, completion, this, value);
    if completion == Completion::Forwarder {
        value = Value::from_bits(
            quench_runtime::staged::call_construct::concrete_forwarder_value(
                value.to_bits(),
                this.to_bits(),
            ),
        );
    }
    if completion == Completion::SettlesPromise {
        value = settle_promise_in_lane(cx, value, then, frame.payload().settles());
    }
    value
}

/// The value a frame without a completion hands its caller: the export's result, which its caller's program runs
/// again as the run's JavaScript (`export_result`), else the value as it is.
#[inline]
pub(super) fn export_frame_value(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: &ActivationView,
    value: Value,
) -> Value {
    let Some(result) = frame.export_result() else {
        return value;
    };
    enter_program_in_lane(cx, frame.caller_program());
    unsafe {
        (*cx).inline_calls = false;
        set_hosts_script_calls_in_lane(cx, true);
        (*cx).instance = Value::DELETED;
    }
    vm.wasm_export_result(value, result)
}
