//! dispatch_fast: async and frame calls.
#![allow(unused_imports)]
use super::*;

#[path = "async_and_frame_calls/frame_calls.rs"]
mod frame_calls;
#[path = "async_and_frame_calls/frame_construct.rs"]
mod frame_construct;
pub(super) use frame_calls::push_frame_call_in_lane;
pub(super) use frame_construct::frame_construct_in_lane;

/// The caller depth a wasm export's return checks (`return_frame_in_lane`): the export's caller frame sits two below.
const EXPORT_CALLER_GAP: usize = 2;

/// `frame_call_in_lane` of an async function the general loop would push as a settling call
/// (`Vm::in_loop_settling_target`): the callee starts as a job (`Vm::start_async_call`) beside
/// the caller's activations, as a native that runs beside them does (`call_native_out_in_lane`),
/// so its first `await` suspends its window in place and the caller continues in the lane with
/// the promise. `None` leaves the call to the general path: a call that completes its caller,
/// or a callee of another program or not yet derived.
#[inline(never)]
pub(super) fn start_async_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if !unsafe { (*cx).script_calls } || i.a & quench_runtime::bytecode::RETURN_REGISTER != 0 {
        return None;
    }
    let (program, function, env) = vm.in_loop_settling_target(code, callee)?;
    if program != unsafe { (*cx).program } || !vm.call_may_derive_in_lane(program, function) {
        return None;
    }
    let arguments = window_arguments(r, i);
    let this = r.get(i.c);
    // SAFETY: `ip` is a record of the active view, which is the running function's.
    let call_pc = unsafe { record_pc(cx, ip) } as usize;
    let beside = park_async_caller_in_lane(vm, cx, call_pc);
    let context = CallContext::user_function(function, callee);
    let result = vm.start_async_call(code, function, env, this, arguments.as_slice(), context);
    note_allocation(vm);
    vm.lanes.lane_stack.refresh_activation_limit();
    Some(async_call_resumed_in_lane(
        vm, cx, ip, i, call_pc, beside, result,
    ))
}

/// The first register and the argument count of the call window `i` names.
fn call_window(i: &LaneInstruction) -> (usize, usize) {
    (
        usize::from(ImmediateLayout::call_window_base(i.imm())),
        usize::from(ImmediateLayout::argument_count(i.imm())),
    )
}

/// The arguments of the call window `i` names, copied out of the running registers before any
/// activation becomes a frame.
fn window_arguments(
    r: Registers,
    i: &LaneInstruction,
) -> quench_runtime::vm::call_arguments::CallArguments {
    let (window, argc) = call_window(i);
    // SAFETY: the call's window is registers of the running function; the values are copied
    // before any activation becomes a frame.
    quench_runtime::vm::call_arguments::CallArguments::from_slice(unsafe {
        std::slice::from_raw_parts(r.0.add(window), argc)
    })
}

/// Where the lane goes once `start_async_call_in_lane`'s job has run its first step: on with the
/// promise in the call's register, or out with the error, materializing the deferred caller
/// the job left unobserved so the error has a frame to unwind.
pub(super) fn async_call_resumed_in_lane(
    vm: &mut Vm,
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    call_pc: usize,
    beside: bool,
    result: Result<Value, JsError>,
) -> Resumed {
    let unobserved = beside && vm.lanes.lane_deferred.take().is_some();
    match result {
        Ok(promise) => {
            // The activations may have become frames, whose registers the context now names.
            let r = unsafe { (*cx).registers };
            r.set(i.a, promise);
            Resumed::At(r, following(ip), Carried::script(cx))
        }
        Err(error) => {
            if unobserved {
                vm.lanes.lane_deferred = Some(DeferredLaneCall {
                    cx: cx.cast(),
                    call_pc,
                    frames: vm.call_stack.frames.len(),
                });
                vm.materialize_deferred_lane();
            }
            vm.lanes.lane_completion.raise(error);
            Resumed::Exit(exit(ip))
        }
    }
}

/// Where `start_async_call_in_lane`'s caller resumes once the callee's job settles its first
/// step: beside other activations, a deferred lane call the job materializes only if it
/// observes the caller (true); otherwise the caller's own frame, resuming past the call.
pub(super) fn park_async_caller_in_lane(vm: &mut Vm, cx: *mut LaneContext, call_pc: usize) -> bool {
    let beside = vm.lanes.lane_stack.has_frames();
    if beside {
        vm.lanes.lane_deferred = Some(DeferredLaneCall {
            cx: cx.cast(),
            call_pc,
            frames: vm.call_stack.frames.len(),
        });
    } else {
        // SAFETY: the context outlives the lane run.
        let frame = unsafe { (*cx).frame() };
        vm.call_stack.frames[frame].pc = call_pc + 1;
        vm.call_stack.frames[frame].pc_is_resume = true;
    }
    beside
}

/// A JavaScript `Call` of an exported Wasm function that `Vm::wasm_export_frame_call`
/// admits: its frame, over the instance environment, pushed with the pending
/// call that converts its result (`CallCompletion::WasmExport`) and entered in this lane, as a Wasm
/// call's frame is (`wasm_calls`'s `push_frame`), so the call nests no native frame and no
/// run of the general loop. Lane activations become frames first, as for any frame call.
/// `None` leaves the call to the native: a run that is not a frame's own JavaScript run
/// (`LaneContext::script_calls`), a callee native code may run, a call completing a caller
/// the lane does not complete (`returning_call_admitted`), or another program the lane
/// does not admit.
#[inline(never)]
pub(super) fn lane_wasm_export_frame(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Option<Resumed> {
    quench_runtime::staged::wasm_activation::step_export_call_of(&mut LaneExportCall {
        cx,
        r,
        ip,
        i: std::ptr::from_ref(i),
        call: None,
    })
}

/// Continue in JavaScript frame `frame` at its resume point, with the lane's per-frame
/// facts for it: `new` activates in place only from an ordinary body
/// (`LaneContext::script_constructs`).
#[inline(always)]
pub(super) fn enter_script_frame_in_lane(cx: *mut LaneContext, frame: usize) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let function = vm.call_stack.frames[frame].function;
    unsafe {
        (*cx).script_constructs = code
            .function_get(function as usize)
            .is_some_and(|function| {
                function.dispatch == quench_runtime::bytecode::DispatchClass::General
            });
    }
    enter_frame_in_lane(cx, frame, vm.call_stack.frames[frame].pc)
}

/// The return of the running JavaScript frame with `value` to the caller frame the general
/// loop's pending call names, made in place as that loop makes it: the frame retires, an
/// in-loop `new` substitutes its receiver for a non-object result, and the caller continues
/// with the value in the call's register. A call that returns its callee's completion
/// completes its caller in turn: another pending caller here, or the loop's own frame,
/// which the general loop returns from at that call (`frame_return`). A call into
/// another program returns to the caller's, as the loop's return restores it.
#[inline(never)]
pub(super) fn return_script_frame_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    mut value: Value,
    mut retired: bool,
) -> Ip {
    let vm = unsafe { vm(cx) };
    let pending = unsafe { &mut *(*cx).pending };
    let mut frame = unsafe { (*cx).frame() };
    let mut exit_ip = ip;
    while returns_pending_call_here(cx, vm, pending, frame, value, retired) {
        let mut call = pending
            .pop()
            .expect("a pending call names the returning frame");
        value = retire_returned_frame_in_lane(cx, vm, &mut call, value);
        retired = true;
        frame = call.caller;
        value = caller_completion_value(vm, &call, value);
        if !call.returns {
            vm.write(frame, call.destination, value);
            return enter_script_frame_in_lane(cx, frame).into_loop();
        }
        // The caller completes too, at its call record.
        exit_ip = frame_state_in_lane(cx, frame, call.call_pc as usize).1;
    }
    // A record that has not run yet runs again on the general path; one that ran (a
    // call made, `retired`) completes the loop's own frame with the value there.
    if !retired {
        return exit(exit_ip);
    }
    frame_return(vm, exit_ip, value)
}

/// Whether the running frame's return completes the top pending call here rather than on the
/// general path. An async callee's promise settles on the general path (`PendingGeneralCall::completion`);
/// a generator whose activation became a frame finishes here as there (`PendingGeneralCall::completion`).
/// A derived constructor's construction completes here only where it throws nothing
/// (`Vm::derived_construct_completes`); its errors are raised at the call on the general path.
fn returns_pending_call_here(
    cx: *mut LaneContext,
    vm: &Vm,
    pending: &[PendingGeneralCall],
    frame: usize,
    value: Value,
    retired: bool,
) -> bool {
    pending.last().is_some_and(|call| {
        lane_completes_return(cx, call, frame, retired)
            && (!matches!(call.completion, CallCompletion::DerivedConstructor)
                || vm.derived_construct_completes(value, vm.call_stack.frames[frame].this))
    })
}

/// Retires the innermost frame, which `call` returns from, as the general loop's return does
/// (`Vm::retire_returned_frame`), and makes the caller's program executing again when the call
/// entered another program. Returns the value the frame completes with.
fn retire_returned_frame_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    call: &mut PendingGeneralCall,
    value: Value,
) -> Value {
    let completed = vm
        .frames
        .pop()
        .expect("the returning frame is the innermost");
    // Checked above: the returned object, else the `this` binding `super(...)` made.
    let value = if matches!(call.completion, CallCompletion::DerivedConstructor)
        && !vm.is_object_like(value)
    {
        completed.this
    } else {
        value
    };
    let (value, generator) = vm.retire_returned_frame(completed, &mut call.completion, value, None);
    if generator {
        note_allocation(vm);
    }
    if let Some(saved) = call.caller_program.take() {
        // SAFETY: the general loop's executing program outlives the lane run.
        let executing = unsafe { &mut *(*cx).executing };
        executing.id = saved.id;
        executing.retained = saved.retained;
        enter_program_in_lane(cx, saved.id);
    }
    drop(call.call_guard.take());
    value
}

/// The value a returning call's caller takes: the caller's registers become the active ones,
/// which the completion may read (`CallCompletion::Assigned`).
fn caller_completion_value(vm: &mut Vm, call: &PendingGeneralCall, value: Value) -> Value {
    vm.call_stack.active_registers = vm.call_stack.frames[call.caller].registers.as_mut_ptr();
    vm.completed_call_value(&call.completion, call.caller, call.destination, value)
}

/// Return from a frame the general loop or a frame push made. Out of line
/// so the activation return saves no registers.
#[cold]
#[inline(never)]
pub(super) fn return_frame_in_lane(r: Registers, ip: Ip) -> Resumed {
    let cx = context_in_lane();
    // SAFETY: called only while a lane runs, from its return handler.
    let i = unsafe { &*ip };
    let vm = unsafe { vm(cx) };
    if unsafe { (*cx).returns_script_frame } {
        return Resumed::Exit(return_script_frame_in_lane(cx, ip, r.get(i.a), false));
    }
    let pending = unsafe { &mut *(*cx).pending };
    #[cfg(feature = "wasm")]
    if unsafe { (*cx).inline_calls }
        && pending.last().is_some_and(|call| {
            matches!(call.completion, CallCompletion::WasmExport(_))
                && call.caller + EXPORT_CALLER_GAP == vm.call_stack.frames.len()
        })
    {
        return lane_return_wasm_export(cx, r.get(i.a));
    }
    if !plain_return_admitted(cx, pending) {
        return Resumed::Exit(exit(ip));
    }
    let value = r.get(i.a);
    let Some(call) = pending.pop() else {
        return Resumed::Exit(exit(ip));
    };
    vm.retire_wasm_frame();
    vm.call_stack.active_registers = vm.call_stack.frames[call.caller].registers.as_mut_ptr();
    vm.write(call.caller, call.destination, value);
    drop(call.call_guard);
    let pc = vm.call_stack.frames[call.caller].pc;
    enter_frame_in_lane(cx, call.caller, pc)
}

/// Whether a frame's return completes its top pending call in the lane: a plain call's value into
/// a caller of the same program. An in-loop `new` substitutes its receiver for a non-object result,
/// which the general path's [[Construct]] step owns; a call into another program returns to the
/// caller's, as the loop's return restores it.
fn plain_return_admitted(cx: *mut LaneContext, pending: &[PendingGeneralCall]) -> bool {
    (unsafe { (*cx).inline_calls })
        && pending.last().is_some_and(|call| {
            matches!(call.completion, CallCompletion::Value) && call.caller_program.is_none()
        })
}

/// The return of an exported function's frame a JavaScript call pushed
/// (`lane_wasm_export_frame`) with its encoded `value`: the frame retires, its caller's
/// program runs again as the run's JavaScript (`LaneContext::script_calls`), and the call's
/// register takes the value's JavaScript form (`CallCompletion::WasmExport`), or, for a call
/// that completes its caller, the caller returns it.
#[cold]
#[inline(never)]
pub(super) fn lane_return_wasm_export(cx: *mut LaneContext, value: Value) -> Resumed {
    // The record is unused: a frame's return reads only its pending call.
    quench_runtime::staged::wasm_activation::step_export_frame_return_of(
        &mut LaneExportCall {
            cx,
            r: Registers(std::ptr::null_mut()),
            ip: std::ptr::null(),
            i: std::ptr::null(),
            call: None,
        },
        value,
    )
}
