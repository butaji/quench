//! dispatch_fast: cell bodies and windows.
#![allow(unused_imports)]
use super::*;

/// `activate_in_lane` past its checks: the call passes at most `target`'s parameters, the lane
/// stack has room (`activation_room_in_lane`), and the call may complete its caller. Pushes
/// the activation and returns its registers and the callee's first record; it makes no
/// call, so a handler activating through it keeps its registers. Without `GENERAL` its
/// callers (the fast call forms) have sent another program's target to the general form
/// (`crosses_in_lane`).
#[inline(always)]
pub(super) fn push_activation_in_lane<const GENERAL: bool, const SETTLES: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: u16,
    this: Value,
    constructs: bool,
) -> (Registers, Ip) {
    // SAFETY: `ip` is a record of the running view, whose window of `r` holds its values.
    let (passed, argc) = unsafe {
        (
            r.0.add(usize::from(arguments)).cast_const(),
            ImmediateLayout::argument_count((*ip).imm()),
        )
    };
    push_passed_in_lane::<GENERAL, SETTLES>(cx, r, ip, target, passed, argc, this, constructs)
}

/// `push_activation_in_lane` of the `argc` values at `passed`, at most `target`'s parameters
/// and `FIXED_ARGUMENT_COPIES`, for the call record at `ip`; `SETTLES` for a settling
/// target's call (`Completion::SettlesPromise`).
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn push_passed_in_lane<const GENERAL: bool, const SETTLES: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
    constructs: bool,
) -> (Registers, Ip) {
    // Only `script_call_settles_miss` activates a settling target, and it says so statically,
    // so the other call forms decide the completion without reading the target's entry.
    debug_assert_eq!(
        SETTLES,
        target.settles(),
        "a settling target activates through its own call form"
    );
    let vm = unsafe { vm(cx) };
    let callee_registers = fill_window_in_lane(vm, target, passed, argc);
    enter_window_of_in_lane::<GENERAL, SETTLES, true>(
        cx,
        vm,
        r,
        ip,
        target,
        callee_registers,
        argc,
        this,
        constructs,
        None,
        None,
    )
}

/// A plain call of `target`, of the running program, passed the `argc` values at `passed` (at
/// most its parameters) and not completing its caller, whose entry cell holds a published body
/// (`LaneView::cell_method`): the body runs on the activation's window before the activation
/// exists. The call is a leaf the context holds (`CONTEXT_LEAF`: the caller's receiver and
/// environment are the leaf's to restore), so a body that returns completes the call with the
/// caller's registers and the next record, nothing pushed and nothing to pop; a leave, and any
/// helper that observes activations (`materialize_running_leaf_in_lane`), make the activation the
/// push would have made, in the room the run reserved for it (`CALLEE_ACTIVATION_PENDING`),
/// and resume as the body's prologue would (`body_concluded_in_lane`). `None`, which changes
/// nothing, where the body does not run: the lane cannot make the activations a leave inside
/// its inlined calls would (`body_admits_in_lane`).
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
    let window = admit_cell_window(cx, method, target, passed, argc)?;
    begin_cell_leaf_in_lane(cx, ip, r, target, argc, this, window);
    let direct_calls = direct_calls_in_lane(cx);
    let materialized = direct_calls && !method.direct.is_empty();
    if materialized {
        super::leaf_calls::materialize_running_leaf_in_lane(cx);
    }
    let run = cell_body_run(cx, method, window, target, own, direct_calls, materialized);
    let exit = unsafe { vm(cx) }.run_lane_body(&run);
    Some(cell_body_ended_in_lane(
        cx,
        window,
        own,
        target.function,
        method,
        exit,
    ))
}

/// The window of the plain call of `target` that `enter_cell_body_in_lane` runs its body on, with
/// the `argc` values at `passed` as its parameters; `None`, which leaves the stack as it found it,
/// where the lane cannot make the activations a leave inside the body's inlined calls would.
fn admit_cell_window(
    cx: *mut LaneContext,
    method: &crate::compiled::LaneMethod,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
) -> Option<Registers> {
    let window = fill_window_in_lane(unsafe { vm(cx) }, target, passed, argc);
    if body_admits_in_lane(cx, method, CALLEE_ACTIVATION_PENDING) {
        return Some(window);
    }
    // SAFETY: the window starts at the stack's top, which the fill moved.
    unsafe { vm(cx).lane_stack.values.set_top(window.0) };
    None
}

/// The run of `method`'s body over the activation `window` of `target` (`enter_cell_body_in_lane`).
fn cell_body_run<'a>(
    cx: *mut LaneContext,
    method: &'a crate::compiled::LaneMethod,
    window: Registers,
    target: &ScriptCallTarget,
    own: &LaneView,
    direct_calls: bool,
    materialized: bool,
) -> crate::compiled::BodyRun<'a> {
    crate::compiled::BodyRun {
        method,
        direct_calls,
        program: unsafe { (*cx).program },
        residual: unsafe { &*(*cx).code },
        registers: window.0,
        receiver: entry_receiver_in_lane(cx, own.binds_this()),
        captures: capture_reads(target.capture),
        lane_context: cx.cast(),
        pending: if materialized {
            crate::compiled::NO_PENDING_ACTIVATIONS
        } else {
            CALLEE_ACTIVATION_PENDING
        },
        bases_stand: false,
    }
}

/// Makes the call of `target` the context's running leaf (`CONTEXT_LEAF`), which holds what its
/// activation would (`materialize_leaf_in_lane`): the callee's receiver, environment, captures,
/// registers and records are the context's, the caller's are the leaf's; the entry is counted.
#[inline(always)]
pub(super) fn begin_cell_leaf_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    r: Registers,
    target: &ScriptCallTarget,
    argc: u16,
    this: Value,
    window: Registers,
) {
    unsafe { vm(cx) }
        .programs
        .record_js_jit_lane_entry(target.program(), target.function);
    unsafe { vm(cx) }
        .programs
        .tier_events()
        .record(Event::CellCrossed);
    // SAFETY: the running lane's context, and the callee's view outlives its program.
    // The staged leaf row (`call_leaf::enter_leaf`) writes the record, the receiver and the
    // environment, all the callee's in `CONTEXT_LEAF`.
    unsafe {
        lane_enter_leaf(
            cx,
            leaf_calls::FilledWindow,
            window,
            ip,
            r,
            target,
            CONTEXT_LEAF,
            argc,
            this,
            None,
            false,
        );
    }
}

/// Where the lane continues after the body `enter_cell_body_in_lane` ran on `window` ended at
/// `exit`: the caller, past the call, where the body returned and the leaf still runs; else
/// the leave, in the activation made now. A helper that pushed it resolved targets since the
/// call, so the callee is `own` and `function`, not the call's target.
#[inline(always)]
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
        record_end_in_lane(cx, own, method, exit);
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
#[inline(always)]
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

/// `push_passed_in_lane` past its window, which the stack's values cover from `window` on and
/// which holds the callee's registers: the activation, and the context made the callee's.
/// A native frame's materialization enters its window here too (`native_frames::advance_into_frames`).
#[inline(always)]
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
#[inline(always)]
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
    push_script_activation(
        cx,
        vm,
        r,
        ip,
        target,
        callee_registers,
        record,
        completion,
        skipped,
    );
    let base = enter_script_context::<COUNTED>(cx, vm, callee_registers, target, cross);
    // A construction runs its body from the first record; the tier enters plain calls.
    let start = if constructs {
        base
    } else {
        unsafe { (*target.view).start() }
    };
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
/// completing as `completion`, with the forwarder `skipped` (`enter_window_of_in_lane`).
#[inline]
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
    skipped: Option<SkippedForwarder>,
) {
    let activation = Activation::of_parts(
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
    );
    // SAFETY: the capacity check above leaves room for the activation.
    unsafe {
        vm.lane_stack
            .push_activation(activation, callee_registers.0)
    };
    if let Some(skipped) = skipped {
        vm.lane_stack
            .attach_payload(SidePayload::Forwarder(skipped));
    }
}

/// Makes `callee_registers` the running context's, with `target`'s environment and captures, and
/// returns the records its activation starts from. A cross-program callee switches the lane to its
/// program; a `COUNTED` entry is counted here (`PLAIN_LINK` skips the count of a proved call).
#[inline]
fn enter_script_context<const COUNTED: bool>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee_registers: Registers,
    target: &ScriptCallTarget,
    cross: bool,
) -> Ip {
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = callee_registers;
        (*cx).base = base;
    }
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
    base
}

/// Counts a proved call's entry, which only the tier's diagnostics make (`enter_plain_window`).
#[cold]
#[inline(never)]
pub(super) fn count_proved_entry_in_lane(vm: &mut Vm, target: &ScriptCallTarget) {
    let (program, function) = (target.program(), target.function);
    vm.programs.record_js_jit_lane_entry(program, function);
}

/// `enter_window_of_in_lane` of a proved plain call (`plain_call_activation` past `PLAIN_LINK`):
/// the record it would build is always plain (no general form, so no crossing; no
/// construction, settling, keeping or forwarding; an empty native prefix; a lane stack
/// window), so its header goes below the window straight from the call's words
/// (`protocol::push_plain_at`), with no `Activation` value and no `LaneStack::header_flags`
/// test. `depth` is the plain depth `LaneStack::plain_room` admitted it at.
/// The tier's entry count (`record_js_jit_lane_entry`) is made here only under diagnostics.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn enter_plain_window(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    depth: usize,
    argc: u16,
    this: Value,
    checked: bool,
) -> (Registers, Ip) {
    push_plain_activation(cx, vm, ip, r, target, callee_registers, depth, argc);
    enter_plain_context(cx, vm, callee_registers, target, this, checked);
    // A proved call skips the tier entry count (`enter_window_of_in_lane`'s `COUNTED`) unless the
    // tier's diagnostics count entries: then this cold branch does, so they observe the same path.
    if vm.programs.js_jit_diagnostics_enabled() {
        count_proved_entry_in_lane(vm, target);
    }
    (callee_registers, unsafe { (*target.view).start() })
}

/// Pushes the header of the proved plain activation of `target` below its window, `callee_registers`
/// (`enter_plain_window`), which the lane stack's plain frames hold at `depth`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn push_plain_activation(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    r: Registers,
    target: &ScriptCallTarget,
    callee_registers: Registers,
    depth: usize,
    argc: u16,
) {
    use quench_runtime::staged::protocol::{PlainHeader, push_plain_at};
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // SAFETY: the running lane's context.
    let (caller_base, program) = unsafe { ((*cx).base, (*cx).program) };
    debug_assert!(depth == stack.plain.depth.get());
    debug_assert!(stack.plain_program_holds(program));
    debug_assert!(
        callee_registers.0.addr() & HEAP_WINDOW == 0,
        "a lane stack window"
    );
    // The record `enter_window_of_in_lane` builds here keeps `argc` (`KeepingRecord::of_kept`
    // without kept values) and completes `Completion::of(false, false, false)`, `Plain`.
    let header = PlainHeader::new(
        ip.expose_provenance() as u64,
        r.0.expose_provenance() as u64,
        caller_base.expose_provenance() as u64,
        target.function,
        argc,
        0,
        target.callee.to_bits(),
    );
    push_plain_at(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        stack.plain_frames_word() as u64,
        callee_registers.0.expose_provenance() as u64,
        header,
        u64::from(program.raw()),
        depth as u64,
    );
}

/// Makes `callee_registers` the running context's of a proved plain call of `target` (`enter_plain_window`):
/// its records, environment and captures, with the receiver `this` the call row bound where `checked` is not set.
#[inline]
fn enter_plain_context(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee_registers: Registers,
    target: &ScriptCallTarget,
    this: Value,
    checked: bool,
) {
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = callee_registers;
        (*cx).base = base;
    }
    // A call row's hand-off checked `this` where it bound it (`checked`, `call_hand_over`).
    if !checked {
        note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    }
    quench_runtime::staged::call_keeping::enter_context(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        callee_registers.0.expose_provenance() as u64,
        this.to_bits(),
        target.env.to_bits(),
        target.capture.expose_provenance() as u64,
    );
}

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
