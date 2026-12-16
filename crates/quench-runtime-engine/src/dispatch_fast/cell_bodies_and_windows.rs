//! dispatch_fast: cell bodies and windows.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_entry_of;
use crate::compiled::{EntryCall, EntryPath, EntrySite};

/// A plain call of `target`, of the running program, passed the `argc` values at `passed` (at
/// most its parameters) and not completing its caller, whose entry cell holds a published body
/// (`LaneView::cell_method`): the body runs on the activation's window before the activation
/// exists. The call is a leaf the context holds (`CONTEXT_LEAF`: the caller's receiver and
/// environment are the leaf's to restore), so a body that returns completes the call with the
/// caller's registers and the next record, nothing pushed and nothing to pop; a leave, and any
/// helper that observes activations (`materialize_running_leaf_in_lane`), make the activation the
/// push would have made, in the room the run reserved for it (`CALLEE_ACTIVATION_PENDING`),
/// and resume as the body's prologue would (`body_concluded_in_lane`). `None`, which changes
/// nothing, where the body does not run: the stack has no room for the body's recovery demand
/// (`body_entry`'s `room_fits`), so the lane cannot make the activations a leave inside its inlined calls would.
#[inline(never)]
pub(super) fn enter_cell_body_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    method: &crate::compiled::LaneMethod,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> Option<Resumed> {
    // SAFETY: the program store keeps a derived view alive with its program.
    let own = unsafe { &*target.view };
    let (window, receiver) = enter_body_in_lane(cx, r, ip, target, method, passed, argc, this)?;
    begin_cell_leaf_in_lane(cx, target, window, this);
    let receiver = entered_receiver_in_lane(cx, own.binds_this(), receiver);
    Some(run_cell_body_in_lane(cx, target, method, own, window, receiver))
}

/// Runs the body of `target` on its entered leaf `window`, with the call's `receiver`, and completes the call.
fn run_cell_body_in_lane(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    method: &crate::compiled::LaneMethod,
    own: &LaneView,
    window: Registers,
    receiver: Value,
) -> Resumed {
    let (direct_calls, materialized) = cell_direct_calls_in_lane(cx, method);
    let site = cell_entry_site(cx, method, target, window, receiver);
    let exit = unsafe { vm(cx) }.run_lane_method(EntryPath::Cell, site, EntryCall { direct_calls, materialized });
    cell_body_ended_in_lane(cx, window, own, target.function, method, exit)
}

/// The direct-call policy of a cell body, and whether its leaf materialized its activation already.
fn cell_direct_calls_in_lane(
    cx: *mut LaneContext,
    method: &crate::compiled::LaneMethod,
) -> (crate::compiled::region_lend::CalleeEntries, bool) {
    use crate::compiled::region_lend::CalleeEntries;
    // Only a body that names direct callees reads whether the run may make them (`BodyRun::direct_calls`).
    let direct_calls = if method.calls.binds_frames() {
        direct_calls_in_lane(cx)
    } else {
        CalleeEntries::Lane
    };
    let materialized = direct_calls == CalleeEntries::Direct
        && matches!(method.calls, quench_runtime::vm::engine_types::BodyCalls::Direct(_));
    if materialized {
        super::leaf_calls::materialize_running_leaf_in_lane(cx);
    }
    (direct_calls, materialized)
}

/// The entry site of a cell body entered at `window` with `receiver`, its captures read from `target`.
fn cell_entry_site<'a>(
    cx: *mut LaneContext,
    method: &'a crate::compiled::LaneMethod,
    target: &ScriptCallTarget,
    window: Registers,
    receiver: Value,
) -> EntrySite<'a> {
    EntrySite {
        method,
        program: unsafe { (*cx).program },
        residual: unsafe { &*(*cx).code },
        registers: window.0,
        receiver,
        captures: capture_reads(target.capture),
        lane_context: cx.cast(),
        resume: None,
    }
}

/// Makes the call of `target` the context's running leaf on `window` (`CONTEXT_LEAF`), which holds what its
/// activation would (`materialize_leaf_in_lane`), as the row `body_entry` wrote its words: the entry is
/// counted and the tier records it; the receiver is noted, the leaf has no caller program, and the
/// context runs in the callee's window and records.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn begin_cell_leaf_in_lane(cx: *mut LaneContext, target: &ScriptCallTarget, window: Registers, this: Value) {
    unsafe { vm(cx) }
        .programs
        .record_js_jit_lane_entry(target.program(), target.function);
    unsafe { vm(cx) }
        .programs
        .tier_events()
        .record(Event::CellCrossed);
    // SAFETY: the running lane's context, and the callee's view outlives its program.
    unsafe {
        note_lane_this(vm(cx), this, || (*target.view).this_rows);
        (*cx).leaf.caller_program = None;
        enter_callee_frame(cx, target, window);
    }
}

/// Where the lane continues after the body `enter_cell_body_in_lane` ran on `window` ended at
/// `exit`: the caller, past the call, where the body returned and the leaf still runs; else
/// the leave, in the activation made now. A helper that pushed it resolved targets since the
/// call, so the callee is `own` and `function`, not the call's target.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn cell_body_ended_in_lane(
    cx: *mut LaneContext,
    window: Registers,
    own: &LaneView,
    function: u32,
    method: &crate::compiled::LaneMethod,
    exit: crate::compiled::LaneExit,
) -> Resumed {
    if let crate::compiled::LaneExit::Returned { value, .. } = exit
        && !unsafe { (*cx).leaf.call }.is_null()
    {
        // SAFETY: the window held the callee's registers; the completed call leaves the stack as it found it.
        unsafe {
            (*cx).callee_warming = false;
            vm(cx).lane_stack.values.set_top(window.0);
        }
        note_body_end_in_lane(cx, own, exit, |_| {});
        let (registers, next) = complete_leaf_in_lane(cx, value, CONTEXT_LEAF)
            .expect("the leaf runs until it completes or materializes");
        return Resumed::At(registers, next, Carried::script(cx));
    }
    materialize_running_leaf_in_lane(cx);
    body_concluded_in_lane(cx, window, own.start(), own, method, exit, function)
}

/// The window of `target`'s plain activation at the lane stack's top, holding the `argc`
/// values at `passed` as its parameters, which the stack's values cover from here on.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn fill_window_in_lane(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
) -> Registers {
    let count = usize::from(target.registers);
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // SAFETY: capacity holds the window's admitted room (`ScriptCallTarget::room`); the
    // registers live at entry are written before the length covers them, and no activation's
    // window moves. A register past `fill` is written before any instruction reads it, and
    // a collection reads it only where liveness proves it live (`ResidualProgram::entry_fill`).
    // Parameter `k` lives in register `k` of a plain activation (`Vm::place_plain_parameters`).
    unsafe {
        let registers = stack.values.top();
        fill_admitted_window(registers, usize::from(target.fill), count);
        copy_arguments(registers, passed, argc);
        stack
            .values
            .set_top(registers.add(count + lane_values::CONTEXT));
        Registers(registers)
    }
}

/// A plain window's entry (`LanePlainEntry`) past its window, which the stack's values cover from `window` on and
/// which holds the callee's registers: the activation, and the context made the callee's.
/// A native frame's materialization enters its window here too (`native_frames::advance_into_frames`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[allow(clippy::too_many_arguments)]
pub(super) fn enter_window_in_lane<const GENERAL: bool, const SETTLES: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    argc: u16,
    this: Value,
    constructs: bool,
    skipped: Option<SkippedForwarder>,
    kept: Option<u16>,
) -> (Registers, Ip) {
    enter_window_of_in_lane::<GENERAL, SETTLES, true>(
        cx,
        unsafe { vm(cx) },
        r,
        ip,
        target,
        callee_registers,
        argc,
        this,
        constructs,
        skipped,
        kept,
    )
}

/// `enter_window_in_lane` with the VM its caller already holds, so the push reads the lane
/// stack through it rather than through the context again after the window's writes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[allow(clippy::too_many_arguments)]
pub(super) fn enter_window_of_in_lane<
    const GENERAL: bool,
    const SETTLES: bool,
    const COUNTED: bool,
>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    argc: u16,
    this: Value,
    constructs: bool,
    skipped: Option<SkippedForwarder>,
    // The register of the first value a keeping activation kept past its registers
    // (`ScriptActivation::kept`), which marks it forwarding; `None` for any other.
    kept: Option<u16>,
) -> (Registers, Ip) {
    // The receiver goes to its context word first, so it holds no register past the push.
    note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    callee_registers.set_this(this);
    // Only a plain call activates another program's callee (`Vm::resolve_script_call_target`).
    let cross = crosses_in_lane::<GENERAL>(cx, target);
    // The keeping row's record words (`staged::call_keeping::KeepingRecord`).
    let record = quench_runtime::staged::call_keeping::KeepingRecord::of_kept(argc, kept);
    let completion = window_completion::<SETTLES>(constructs, cross, skipped.is_some());
    push_script_activation(cx, vm, r, ip, target, callee_registers, record, completion);
    if let Some(skipped) = skipped {
        vm.lane_stack
            .attach_payload(SidePayload::Forwarder(skipped));
    }
    let start =
        enter_script_context::<COUNTED>(cx, vm, callee_registers, target, cross, constructs);
    (callee_registers, start)
}

/// How the activation of a call completes: as a forwarder where it keeps a forwarder, else as
/// `Completion::of` the call's shape (`enter_window_of_in_lane`).
#[inline]
fn window_completion<const SETTLES: bool>(
    constructs: bool,
    cross: bool,
    forwarder: bool,
) -> Completion {
    if forwarder {
        Completion::Forwarder
    } else {
        Completion::of(constructs, cross, SETTLES)
    }
}

/// Pushes the activation of `target`'s call from `ip` over `callee_registers`, its `record`
/// completing as `completion` (`enter_window_of_in_lane`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[allow(clippy::too_many_arguments)]
fn push_script_activation(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    record: quench_runtime::staged::call_keeping::KeepingRecord,
    completion: Completion,
) {
    let activation = script_activation(cx, r, ip, target, record, completion);
    let stack = &mut vm.lane_stack;
    // SAFETY: the capacity check above leaves room for the activation.
    unsafe { stack.push_activation(activation, callee_registers.0) };
}

/// The activation of `target`'s call from `ip` in the caller's registers `r`, over the script `record` the
/// callee's window holds, completing as `completion`. The callee's base and program are the lane's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn script_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    record: quench_runtime::staged::call_keeping::KeepingRecord,
    completion: Completion,
) -> Activation {
    Activation::of_parts(
        target.function,
        ip,
        unsafe { (*cx).base },
        r,
        unsafe { (*cx).program },
        ActivationKind::Script(ScriptActivation {
            callee: target.callee,
            argc: record.argc,
            completion,
            forwards: record.forwards,
            kept: record.kept,
            environment: false,
            record: std::ptr::null_mut(),
        }),
    )
}

/// Makes `callee_registers` the running context's registers, with the base of `target`'s view, and returns that
/// base (`entry_record` picks the record the callee starts at from it).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn enter_callee_frame(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    callee_registers: Registers,
) -> Ip {
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = callee_registers;
        (*cx).base = base;
    }
    base
}

/// The record a callee starts at: its base for a construction, else its view's start.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn entry_record(target: &ScriptCallTarget, base: Ip, constructs: bool) -> Ip {
    if constructs {
        base
    } else {
        unsafe { (*target.view).start() }
    }
}

/// Makes `callee_registers` the running context's, with `target`'s environment and captures, and
/// returns the record the activation starts from. A cross-program callee switches the lane to its
/// program; a `COUNTED` entry is counted here (`PLAIN_LINK` skips the count of a proved call).
/// A construction runs its body from the first record; the tier enters plain calls.
#[inline]
fn enter_script_context<const COUNTED: bool>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee_registers: Registers,
    target: &ScriptCallTarget,
    cross: bool,
    constructs: bool,
) -> Ip {
    let base = enter_callee_frame(cx, target, callee_registers);
    callee_registers.set_env(target.env);
    callee_registers.set_capture(target.capture);
    if cross {
        enter_program_in_lane(cx, target.program());
    }
    // A proved plain call (`PLAIN_LINK`) skips this per-call count (`COUNTED`); under the tier's
    // diagnostics `enter_plain_window` counts it instead.
    if COUNTED {
        vm.programs
            .record_js_jit_lane_entry(target.program(), target.function);
    }
    entry_record(target, base, constructs)
}

#[path = "cell_bodies_and_windows/plain_windows.rs"]
mod plain_windows;
pub(super) use plain_windows::enter_plain_window;

/// The frameless target of another program's function `callee` a native calls from the
/// lane (`Vm::native_callback_in_lane`), as a trap's (`AccessorCall::trap_target`).
pub(super) fn cross_callback_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
) -> Option<(ScriptCallTarget, bool)> {
    AccessorCall::of(cx)
        .trap_target(callee)
        .filter(|&(_, crosses)| crosses)
}

/// The activation of a native's call of `target` with `args` from the lane's running
/// function (`Vm::native_callback_in_lane`), as the lane's own call would make it from the call
/// record `call`, completing to the native (`Completion::ReturnsToNative`): by its shape
/// (`PreparedShape`), or, for a gathering target, whose rest array it makes, or a call
/// without room, which grows the stack for the general path it takes, as
/// `activate_keeping_in_lane` makes it. Its first record, or `None` where the lane would not
/// activate the call.
pub(super) fn push_callback_in_lane(
    cx: *mut LaneContext,
    call: Ip,
    target: &ScriptCallTarget,
    args: &[Value],
    this: Value,
    crosses: bool,
) -> Option<Ip> {
    debug_assert_eq!(
        crosses,
        crosses_in_lane::<true>(cx, target),
        "a native's lane callee crosses where its program is another"
    );
    if !crosses && let Some(start) = push_prepared_callback(cx, call, target, args, this) {
        return Some(start);
    }
    let (r, arguments) = (
        unsafe { (*cx).registers },
        ActivationArguments::Kept(args.as_ptr(), args.len()),
    );
    let (_, start) = if crosses {
        activate_keeping_in_lane::<true>(cx, r, call, target, arguments, this, false, None).ok()?
    } else {
        activate_keeping_in_lane::<false>(cx, r, call, target, arguments, this, false, None).ok()?
    };
    let vm = unsafe { vm(cx) };
    // Given its completion where it is, a header's side record or the record (no spill).
    vm.lane_stack.recomplete_top(Completion::ReturnsToNative);
    Some(start)
}

/// The first record of the activation of a native's call of `target` with `args` that the lane
/// takes by the call's prepared shape (`push_callback_in_lane`); `None` where the shape does not
/// admit it.
fn push_prepared_callback(
    cx: *mut LaneContext,
    call: Ip,
    target: &ScriptCallTarget,
    args: &[Value],
    this: Value,
) -> Option<Ip> {
    // SAFETY: the running lane's context, which nothing else accesses.
    let shape = PreparedShape::of(unsafe { &*cx }, call, target, args.len());
    let shape = shape.as_ref()?;
    push_prepared_in_lane(cx, shape, &shape.entry(target, this), args)
}
