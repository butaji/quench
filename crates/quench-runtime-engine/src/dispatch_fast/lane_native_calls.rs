//! dispatch_fast: lane native calls.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::Concrete;

/// The values a lane `Call` record passes: its window of the running function's registers.
///
/// # Safety
/// `r` is the registers of the activation `i` belongs to; the slice is valid until they move.
#[inline(always)]
pub(super) unsafe fn call_window_in_lane<'a>(r: Registers, i: &LaneInstruction) -> &'a [Value] {
    unsafe { window_in_lane(r, ImmediateLayout::call_window_base(i.imm()), i) }
}

/// The `argument_count` values of the record `i` at register `window` of the running function.
///
/// # Safety
/// As `call_window_in_lane`.
#[inline(always)]
pub(super) unsafe fn window_in_lane<'a>(
    r: Registers,
    window: u16,
    i: &LaneInstruction,
) -> &'a [Value] {
    unsafe {
        std::slice::from_raw_parts(
            r.0.add(usize::from(window)),
            usize::from(ImmediateLayout::argument_count(i.imm())),
        )
    }
}

/// The value of the lane `Call` record `i` of the native `callee`, of `kind`, with
/// `receiver` and `args`: the in-place cases every tier shares (`Vm::in_place_native_value`),
/// the lane's own, else `string_or_native_call_in_lane`. `None` leaves the call to the general path,
/// which raises an error the call stashed in `Vm::lane_raised`. Out of line: its calls take
/// stack temporaries, which a handler inlining them would hold on its common path.
#[inline(never)]
pub(super) fn native_value_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    // The Native argument carries the caller's function-kind proof. Each operation uses
    // its semantic fallback; the remaining natives try `string_or_native_call_in_lane`.
    if let Some(value) = in_place_lane_native(cx, native, receiver, args) {
        return Some(value);
    }
    match native {
        Native::RegExpExec | Native::RegExpTest | Native::StringReplace | Native::StringMatch => {
            regexp_calls::regexp_call_in_lane(cx, ip, i, native, callee, receiver, args)
        }
        // A generator's resumption runs its body, and a Wasm export its function: guest code
        // that no in-place shortcut of `string_or_native_call_in_lane` makes.
        Native::GeneratorNext
        | Native::GeneratorReturn
        | Native::GeneratorThrow
        | Native::WasmExportedFunction => {
            call_native_in_lane(cx, ip, native, callee, receiver, args)
        }
        // Neither a string method nor a pure native: the promise shortcut, else the native.
        Native::PromiseThen | Native::PromiseCatch | Native::PromiseResolve => {
            promise_native_call_in_lane(cx, ip, native, callee, receiver, args)
        }
        _ => string_or_native_call_in_lane(cx, ip, native, callee, receiver, args),
    }
}

/// The in-place value of a `DataView` Float64 access or of a `with` scope step, where the
/// lane answers without a call; `None` leaves the native to the general route.
fn in_place_lane_native(
    cx: *mut LaneContext,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    match native {
        // The DataView Float64 lane, in every mode: one read of the view and one of its
        // buffer; a miss takes the native, which coerces and throws.
        Native::DataViewGetFloat64 | Native::DataViewSetFloat64 => {
            let vm = unsafe { vm(cx) };
            let value = vm.data_view_access_of(native, receiver, args)?;
            if vm.execution.mode.compiles() {
                vm.programs
                    .note_js_jit_dataview_float64(native == Native::DataViewSetFloat64);
            }
            Some(value)
        }
        // `with (object)` and its exit, in a frameless activation: its scope chain is the lane stack's.
        Native::WithEnter | Native::WithExit => with_scopes::native_with_scope(cx, native, args),
        _ => None,
    }
}

/// The value of a promise native call: the lane's shortcut where it makes one, else the native.
pub(super) fn promise_native_call_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if let Some(value) = promise_native_in_lane(vm, code, native, callee, receiver, args) {
        note_allocation(vm);
        return Some(value);
    }
    call_native_in_lane(cx, ip, native, callee, receiver, args)
}

/// Whether a compiled loop may call `native` in place and go on (`in_place_natives::in_place_in_loop`).
pub(crate) const fn in_place_in_loop(native: Native) -> bool {
    in_place_natives::in_place_in_loop(native)
}

/// Whether liveness proves the result register of the running function's call record `i`
/// at `ip` dead once the call completes (`liveness::register_dead` before the next PC), so
/// its value is never read: what the call writes there is unobservable.
#[cold]
pub(super) fn call_result_dead_in_lane(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // A leaf makes no call, so the innermost activation, or else the frame, runs `i`.
    let function = running_function_in_lane(cx);
    // SAFETY: `ip` is a record of the running view, which starts at the context's base.
    let pc = unsafe { record_pc(cx, ip) } as usize;
    code.register_root_masks(function)
        .and_then(|masks| masks.get(pc + 1))
        .is_some_and(|after| {
            quench_runtime::compile::liveness::register_dead(
                after,
                usize::from(i.a & quench_runtime::bytecode::REGISTER_MASK),
            )
        })
}

/// Whether `callee` is a function whose behavior is the native `native`'s.
#[inline(always)]
pub(super) fn callee_is_native(vm: &Vm, callee: Value, native: Native) -> bool {
    matches!(vm.function_record(callee), Some(FunctionRecord { kind: FunctionKind::Native(found), .. }) if *found == native)
}

/// The lane's side of a call record's completion (`call_complete::CallCompleted`, `native_complete_in_lane`).
/// The call may have made the lane's activations frames, so the running function's registers and
/// caller are read again.
pub(super) struct LaneCompleted {
    pub(super) cx: *mut LaneContext,
    pub(super) ip: Ip,
}

impl quench_runtime::staged::call_complete::CallCompleted<Concrete> for LaneCompleted {
    type Out = Resumed;

    fn registers(&mut self, _: &mut Concrete) -> u64 {
        // SAFETY: the running lane's context.
        unsafe { (*self.cx).registers }.0.expose_provenance() as u64
    }

    fn returned(&mut self, _: &mut Concrete, value: u64) -> Resumed {
        let (cx, ip, value) = (self.cx, self.ip, Value::from_bits(value));
        let Some(resumed) = complete_activation_in_lane(cx, ip, value) else {
            // A frame of a script run retires in place, as its `Return` would.
            if unsafe { !(*cx).inline_calls && (*cx).script_calls } {
                return Resumed::Exit(return_script_frame_in_lane(cx, ip, value, true));
            }
            return Resumed::Exit(frame_return(unsafe { vm(cx) }, ip, value));
        };
        resumed
    }

    fn following(&mut self, _: &mut Concrete) -> Resumed {
        // SAFETY: the running lane's context.
        Resumed::At(unsafe { (*self.cx).registers }, following(self.ip), Carried::script(self.cx))
    }
}

/// A lane native call that `native_call_miss` does not make inline: a pure string method or
/// a pure native in place, else the native through `call_native_in_lane`. Inline into its two callers: a native
/// call otherwise pays this layer's own frame.
#[inline(always)]
pub(super) fn string_or_native_call_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if let Some(value) = vm.in_place_native_value_inline(code, native, callee, receiver, args) {
        // An in-place case may allocate; a due collection runs at the lane's next safepoint.
        note_allocation(vm);
        return Some(value);
    }
    call_native_in_lane(cx, ip, native, callee, receiver, args)
}

/// A lane call of a promise native whose steps provably observe nothing, answered in place
/// so the lane's activations need not become frames (`call_native_in_lane`): `then` and
/// `catch` of a receiver with intrinsic species (`Vm::promise_then_in_lane`) and the intrinsic
/// `Promise.resolve` (`Vm::promise_resolve_in_lane`). A resolving function (one with an
/// environment), any other shape, or a lifecycle-observing host takes the general call.
#[inline(never)]
pub(super) fn promise_native_in_lane(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    if !matches!(
        native,
        Native::PromiseThen | Native::PromiseCatch | Native::PromiseResolve
    ) || !vm
        .function_record(callee)
        .is_some_and(|function| function.env.is_null())
    {
        return None;
    }
    let argument = |index: usize| args.get(index).copied().unwrap_or(Value::UNDEFINED);
    match native {
        Native::PromiseThen => vm.promise_then_in_lane(code, receiver, argument(0), argument(1)),
        Native::PromiseCatch => promise_catch_in_lane(vm, code, receiver, argument(0)),
        Native::PromiseResolve => vm.promise_resolve_in_lane(code, receiver, argument(0)),
        _ => unreachable!("only promise shortcut natives reach here"),
    }
}

/// `catch` of `receiver` answered in place: `catch` reads `then` of its receiver and calls it,
/// so only the intrinsic `then`, read as plain data, is the shortcut's to make.
fn promise_catch_in_lane(
    vm: &mut Vm,
    code: &ResidualProgram,
    receiver: Value,
    on_rejected: Value,
) -> Option<Value> {
    let then_atom = vm.atom.runtime.then;
    let then = vm.plain_named_load(receiver, then_atom)?;
    if !matches!(
        vm.function_record(then),
        Some(FunctionRecord {
            kind: FunctionKind::Native(Native::PromiseThen),
            ..
        })
    ) {
        return None;
    }
    vm.promise_then_in_lane(code, receiver, Value::UNDEFINED, on_rejected)
}

/// A lane `Call` of a native that `Native::runs_from_lane` admits, made as the general path
/// makes it from the running frame: with the frame's resume PC published and the arguments
/// read from its registers, which the frame keeps live at the call. Only a frame's own lane run
/// calls out, so the frame stack the native and its nested calls observe is the general
/// path's. `None` exits to the general path, which raises the error the call stashed in
/// `Vm::lane_raised` or makes a call this does not admit.
#[inline(never)]
pub(super) fn call_native_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    if !native.runs_from_lane() {
        return None;
    }
    call_native_out_in_lane(cx, ip, native, callee, receiver, args)
}

/// `call_native_in_lane` past its admission: the native's call out of the lane,
/// beside its activations where the native admits it, else from its frame
/// (`call_from_frame_in_lane`), as `call_array_callback_miss` calls an array's callback method,
/// which no shortcut answers.
#[inline(always)]
pub(super) fn call_native_out_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if !unsafe { (*cx).script_calls } {
        return None;
    }
    // Arguments in the call's window are held by the frame parked at the call, so the native
    // roots only its receiver; any others (an `apply`'s elements) are rooted with it.
    let in_window = arguments_in_window(cx, args);
    // Without activations the window lies in the lane's frame's register file, which nothing
    // moves or writes while the frame is parked at the call: the native reads it in place.
    if in_window && !vm.lane_stack.has_frames() && registers_are_frames(vm, cx) {
        return call_from_frame_in_lane(cx, ip, |vm, code| {
            vm.call_native_from_lane_arguments_held(code, native, receiver, args, callee)
        });
    }
    // With activations the innermost one's frame holds the window once they become frames.
    let held = in_window && vm.lane_stack.has_frames();
    call_native_copied_out(cx, ip, native, callee, receiver, args, held)
}

/// `call_native_out_in_lane` for a window it cannot hold in place: the values are copied before
/// activations become frames, which moves the registers they may lie in; the frames then hold
/// what the call passes. A native that observes frames only through the points
/// `materialize_deferred_lane` guards runs beside the activations; the first such point makes
/// them frames, and a collection takes that point before it scans (`Vm::collect_inner`).
fn call_native_copied_out(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    callee: Value,
    receiver: Value,
    args: &[Value],
    held: bool,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: `ip` is a record of the active view, which is the running function's.
    let call_pc = unsafe { record_pc(cx, ip) } as usize;
    let arguments = quench_runtime::vm::call_arguments::CallArguments::from_slice(args);
    let call = |vm: &mut Vm, code: &ResidualProgram| {
        call_native_with_arguments(vm, code, native, receiver, &arguments, callee, held)
    };
    if vm.lane_stack.has_frames()
        && (vm.runs_beside_activations(native, callee)
            || vm.steps_beside_activations(native, receiver))
    {
        return call_deferred_native_in_lane(cx, call_pc, call);
    }
    call_from_frame_in_lane(cx, ip, call)
}

/// The native's call out of the lane with the copied `arguments`, which the parked frame holds
/// when `held`, else the lane's activations (`call_native_from_lane`).
fn call_native_with_arguments(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    arguments: &quench_runtime::vm::call_arguments::CallArguments,
    callee: Value,
    held: bool,
) -> Result<Value, JsError> {
    if held {
        vm.call_native_from_lane_arguments_held(
            code,
            native,
            receiver,
            arguments.as_slice(),
            callee,
        )
    } else {
        vm.call_native_from_lane(code, native, receiver, arguments.as_slice(), callee)
    }
}

/// Runs a native call beside the lane's activations as a deferred call (`DeferredLaneCall`),
/// whose frames the first observer makes; an error is raised for the general path as the
/// call's own frames would raise it.
#[cold]
#[inline(never)]
pub(super) fn call_deferred_native_in_lane(
    cx: *mut LaneContext,
    call_pc: usize,
    call: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<Value, JsError>,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    vm.lane.deferred = Some(DeferredLaneCall {
        cx: cx.cast(),
        call_pc,
        frames: vm.frames.len(),
    });
    let result = call(vm, unsafe { &*(*cx).code });
    note_allocation(vm);
    vm.lane_stack.refresh_activation_limit();
    let unobserved = vm.lane.deferred.take().is_some();
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            // The general path raises it from the frames its activations become.
            if unobserved {
                vm.lane.deferred = Some(DeferredLaneCall {
                    cx: cx.cast(),
                    call_pc,
                    frames: vm.frames.len(),
                });
                vm.materialize_deferred_lane();
            }
            vm.lane.completion.raise(error);
            None
        }
    }
}
