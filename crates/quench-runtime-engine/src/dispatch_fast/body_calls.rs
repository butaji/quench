//! A lane body's call: the callee's activation is pushed and the body leaves for the lane at the
//! callee's first record (`LaneExit::Callee`), so no native frame nests under the body. The
//! callee's return completes the call in the interpreter, as an interpreted call's does
//! (`tiering-model` 2.4, `architecture/bjit-trampoline.md`). Array iteration still runs its
//! callbacks nested (`finish_array_iteration`).
use super::body_forms::BodyCall;
use super::lane_body_stats::{Miss, miss};
use super::*;
use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_LEFT};
use quench_runtime::staged::Arguments;
use quench_runtime::staged::call_body::{CallActivation, concrete_admits_target_program};

#[path = "body_calls/activation.rs"]
mod activation;
#[path = "body_calls/construct.rs"]
mod construct;
#[path = "body_calls/published_entry.rs"]
mod published_entry;

pub(crate) use activation::activation_form;
use activation::body_activate_in_lane;
pub(crate) use construct::{body_construct_helper, construct_target_in_lane};
pub(crate) use published_entry::{
    Entering, enter_frame_body, enter_published_body, enter_suspended_in_lane, resume_frame_in_lane,
    resumed_start_in_lane,
};

/// The end of a nested run at the return with `value` of `frame` (its return words), popped with its
/// caller's state restored: a native's callback's (`Completion::ReturnsToNative`), whose
/// native takes the value, or a job's (`Completion::ResumesJob`), whose run ends with it for the
/// job to deliver. `None` for any other completion.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn ends_run(
    cx: *mut LaneContext,
    frame: &ActivationView,
    completion: Completion,
    value: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    match completion {
        Completion::ReturnsToNative | Completion::ResumesJob => {}
        _ => return None,
    }
    vm.lane
        .completion
        .set(LaneCompletion::NativeReturned(value));
    Some(Resumed::Exit(exit(cx, LaneExit::At((frame.call()) as usize))))
}

/// Whether `resume`, the record a body's callee left at, is where the lane left for the
/// general path (`finish`), not a record the lane continues at.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn left_lane(resume: Ip) -> bool {
    resume.addr() & EXIT_TAG != 0
}

/// Leaves the body for the lane at `resume` (`LaneExit::Callee`), a record of the activation the lane runs
/// next, which reads `acc` as its carried accumulator: the value a step that left wrote to its result
/// register, which the record after a producer may read instead of the register.
pub(super) fn left_at(cx: *mut LaneContext, resume: Ip, acc: Value) -> u64 {
    unsafe {
        (*cx).callee.callee_resume = resume;
        (*cx).callee.callee_entry = resume;
        (*cx).callee.callee_acc = acc;
    }
    LANE_CALL_LEFT
}

/// The status of a body's call whose nested run ended as `run_nested` says.
fn ended(cx: *mut LaneContext, left: Option<Ip>) -> u64 {
    left.map_or(LANE_CALL_COMPLETED, |left| {
        left_at(cx, exit(cx, LaneExit::At((left) as usize)), Value::UNDEFINED)
    })
}

/// The lane run from `resume` with accumulator `acc`, nested under the running body: `None`
/// where it ended with a value for the body's call (`ends_run`), else the record the lane
/// left at.
fn run_nested(cx: *mut LaneContext, resume: Ip, acc: Value) -> Option<Ip> {
    let vm = unsafe { vm(cx) };
    unsafe {
        (*cx).resumed_acc = Slot::of(acc);
        (*cx).memory = MemoryView::script(cx);
    }
    let left = dispatch_in_lane(cx, resume);
    vm.lane
        .completion
        .take_native_returned()
        .is_none()
        .then_some(left)
}

/// A body's call of an array callback method whose first callback's activation the body made
/// (`array_steps::body_array_iteration_in_lane`), its record `resume`: run in the lane until the
/// iteration completes the call (`LANE_CALL_COMPLETED`); a run that leaves the lane for the
/// general path leaves the body at the record it left at.
pub(crate) fn finish_array_iteration(cx: *mut LaneContext, resume: Ip) -> u64 {
    // Execution-only support runs no record: the iteration leaves for the general loop.
    if !cfg!(feature = "lane") {
        return left_at(cx, resume, Value::UNDEFINED);
    }
    ended(cx, run_nested(cx, resume, Value::UNDEFINED))
}

/// A lane body's call, by the call's decoded form (`BodyCall`: a register call, a known call or a
/// method call): the callee that completes in its own body returns its value to the caller's native
/// code; one that leaves continues in the lane in its own activation; a native that completes in
/// place (`native_calls::body_native_call_in_lane`) does so too. A callee loaded from a method site's
/// caches is the one the interpreter would call. Any other callee or case is a miss, which leaves
/// the body at the call, before any effect.
#[unsafe(export_name = "quench_lane_body_call_helper")]
pub(crate) unsafe extern "C" fn body_call_helper(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    // SAFETY: the caller's contract.
    let (status, _) = unsafe { body_call_status(context, call_pc) };
    status
}

/// `body_call_helper`'s call and its bases refresh, and whether the call was a native's answered in place
/// (`in_place_native_call`), which pushed no frame: a region's helper then leaves the stacks as they stand
/// (`region_call_in_lane`).
///
/// # Safety
/// As `body_call_helper`.
pub(crate) unsafe fn body_call_status(context: u64, call_pc: u64) -> (u64, bool) {
    let mut in_place = false;
    // `complete` runs `in_innermost_frame`'s own steps first (link the native frames, materialize a running leaf),
    // so the call below starts on the frames as they stand.
    let status = super::helper_return::complete(context, call_pc, || {
        let cx = context as usize as *mut LaneContext;
        // SAFETY: the caller's contract.
        let (status, native) = unsafe { body_call_in_frame(cx, call_pc) };
        in_place = native;
        // SAFETY: `context` is the running lane's.
        unsafe { refresh_body_bases(context) };
        let vm = unsafe { self::vm(cx) };
        // A completed call leaves the running body's frames as it found them: its run's direct calls are bound again,
        // once its own activation stands (a body entered through its cell is a leaf until its first helper call).
        if status == LANE_CALL_COMPLETED && unsafe { (*cx).leaf.call }.is_null() {
            vm.rearm_direct_calls();
        }
        status
    });
    (status, in_place)
}

/// `body_call_status`'s call of the running body: in the innermost native frame where one stands, else
/// as the body's own call, and whether a native answered it in place.
///
/// # Safety
/// As `body_call_status`.
unsafe fn body_call_in_frame(cx: *mut LaneContext, call_pc: u64) -> (u64, bool) {
    if unsafe { vm(cx) }.lane_stack.top_native().is_some() {
        let status =
            native_frames::in_innermost_frame(cx, || unsafe { body_call_in_lane(cx, call_pc) });
        return (status, false);
    }
    // No native frame stands: `in_innermost_frame` would install none, and the call says whether a
    // native answered it in place.
    // SAFETY: the caller's contract.
    match unsafe { BodyCall::at(cx, call_pc) } {
        Some(call) => body_call(cx, &call),
        None => (miss(unsafe { vm(cx) }, Miss::Form), false),
    }
}

/// `body_call_helper` with the context of the running body, which a native callee's frame made the
/// innermost (`native_frames::in_innermost_frame`).
///
/// # Safety
/// As `body_call_helper`; `call_pc` is a record of the running body's function.
unsafe fn body_call_in_lane(cx: *mut LaneContext, call_pc: u64) -> u64 {
    // SAFETY: the caller's contract.
    match unsafe { BodyCall::at(cx, call_pc) } {
        Some(call) => body_call(cx, &call).0,
        None => miss(unsafe { vm(cx) }, Miss::Form),
    }
}

/// `body_call_helper` of the decoded `call`, and whether a native answered it in place (pushing no frame).
fn body_call(cx: *mut LaneContext, call: &BodyCall) -> (u64, bool) {
    let vm = unsafe { vm(cx) };
    let Some(receiver) = call.receiver(vm) else {
        return (miss(vm, Miss::Receiver), false);
    };
    let Some(callee) = call.callee(vm, receiver) else {
        return (miss(vm, Miss::Callee), false);
    };
    if let Err(refused) = call_admitted(cx, vm, call) {
        return (refused, false);
    }
    let Some(target) = body_call_target_in_lane(cx, vm, callee, call.link()) else {
        return super::native_calls::body_native_call_in_lane(cx, call, callee, receiver);
    };
    // SAFETY: the context is the running lane's.
    if unsafe { (*cx).ahead_rebinds } {
        super::proven_callees::rebind_body_call(cx, vm, call.argc(), target);
    }
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
    unsafe {
        crate::compiled::direct_callee::rebind_region_call(cx, vm, call.ip, call.argc(), &*target)
    };
    // SAFETY: as above.
    (
        body_script_call(cx, call, unsafe { &*target }, receiver),
        false,
    )
}

/// Whether the lane admits a body's call of `callee` at all: it may activate script calls, the
/// callee is not being constructed, no `with` scope is open, and a returning call may complete.
fn call_admitted(cx: *mut LaneContext, vm: &Vm, call: &BodyCall) -> Result<(), u64> {
    // One compare of the admission word; the miss names which condition refused.
    if !vm.lane_stack.admits_program(vm.active.program) {
        let reason = if !vm.lane_stack.hosts_script_calls_allowed() {
            Miss::NoScriptHost
        } else {
            Miss::CallConstructing
        };
        return Err(miss(vm, reason));
    }
    if vm.scope.with_entered {
        return Err(miss(vm, Miss::WithScope));
    }
    if call.site.returns && !returning_call_admitted(cx) {
        return Err(miss(vm, Miss::CallReturningNotAdmitted));
    }
    Ok(())
}

/// The miss of a call of `target` whose body is retired to `Declined`: it has no body to run, so the body leaves at the
/// call before any activation is pushed, and the interpreter makes the call. `body_run_in_lane` would push the
/// activation and then leave with it. `None` where the callee has a body, or no view.
fn declined_callee_miss(cx: *mut LaneContext, target: &ScriptCallTarget) -> Option<u64> {
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(target.function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)?;
    if !own.declined_in_lane() {
        return None;
    }
    // The demand a native caller makes of a declined callee, as `body_run_in_lane` makes it.
    let rest_view = unsafe { &*(*cx).code }
        .function_get(target.function as usize)
        .is_some_and(|function| function.rest_view());
    if !rest_view && !calling_body_in_lane(cx) {
        own.note_native_caller();
    }
    Some(miss(unsafe { vm(cx) }, Miss::CalleeDeclined))
}

/// Whether the running body's caller has a body of its own (`body_site`), which planned the call already (`bind_callees`).
fn calling_body_in_lane(cx: *mut LaneContext) -> bool {
    unsafe { (*cx).callee.body_site }
        .and_then(|(_, function, _, _)| unsafe { &*(*cx).views }.get(function as usize))
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .is_some_and(|caller| caller.body_view_in_lane().is_some())
}

/// A body's call of the script function `target`, binding `receiver`: answered by its read, else
/// activated as the lane's own call would.
fn body_script_call(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    receiver: Value,
) -> u64 {
    let vm = unsafe { vm(cx) };
    let Some(this) = direct_call_this_in_lane(vm, target, receiver) else {
        return miss(vm, Miss::Receiver);
    };
    if target.entry.answered_by_read() {
        let copied = *target;
        return body_read_call(cx, call, &copied, this);
    }
    let Some(how) = activation_form(target, call.argc()) else {
        return miss(vm, Miss::EntryNotActivation);
    };
    enter_if_admitted(cx, call, target, this, how)
}

/// Enters `target` as `how` where the lane admits it (`body_activate_in_lane` makes the
/// activation): a plain activation needs room on the lane stack, and a callee whose body is
/// declined leaves at the call (`declined_callee_miss`).
fn enter_if_admitted(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
    how: CallActivation<bool>,
) -> u64 {
    if how.plain && !activation_room_in_lane(unsafe { vm(cx) }, target) {
        return miss(unsafe { vm(cx) }, Miss::NoActivationRoom);
    }
    if let Some(missed) = declined_callee_miss(cx, target) {
        return missed;
    }
    if how.plain
        && !call.site.returns
        && let Some(status) = enter_compiled_callee(cx, call, target, this)
    {
        return status;
    }
    body_activate_in_lane(cx, call, target, this, false, how)
}

/// A plain call of `target` from a lane body, where its entry cell holds a published compiled body
/// (`entered_cell_body`): the callee's body runs from the caller body's native code and returns to it
/// (one call ABI, TOD-2838 F3 step B), so a return completes the call with `LANE_CALL_COMPLETED`; a
/// leave continues in the callee's activation, as the trampoline (`body_activate_in_lane`) did. `None`,
/// which leaves the call to `body_activate_in_lane`, where the callee has no compiled body or the body
/// did not run (`enter_cell_body_in_lane`).
fn enter_compiled_callee(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
) -> Option<u64> {
    // SAFETY: the target's view outlives the lane run.
    let method = unsafe { (*target.view).entered_cell_body() }?;
    // A late callee misses before any effect, as `body_activate_in_lane` makes it.
    if record_late_call(cx, call.ip, target, call.argc()) {
        return Some(miss(unsafe { vm(cx) }, Miss::Callee));
    }
    // SAFETY: the call's values are registers of the running function, which do not move while the body runs.
    let args = unsafe { call.values() };
    let resumed = enter_cell_body_in_lane(
        cx,
        call.registers,
        call.ip,
        target,
        method,
        args.as_ptr(),
        call.argc(),
        this,
    );
    let Some(resumed) = resumed else {
        // A declined body may have made the plain activations records (`body_run_in_lane` refreshes
        // the push's bound the same way).
        let vm = unsafe { vm(cx) };
        if vm.lane_stack.plain.depth.get() == 0 {
            vm.lane_stack
                .refresh_plain_bound(vm.lane_stack.values.top().addr());
        }
        return None;
    };
    Some(match resumed {
        // The callee returned into the caller's registers: its value is in the call's result register.
        Resumed::At(registers, _, _) if registers.0 == call.registers.0 => LANE_CALL_COMPLETED,
        // The callee left its body: its activation is the lane's, entered at the record it left at.
        Resumed::At(_, record, _) => left_at(cx, record, Value::UNDEFINED),
        Resumed::Exit(marker) => left_at(cx, marker, Value::UNDEFINED),
    })
}

/// A body's call of a target whose entry is answered by its read (`answered_by_read`): the read's value
/// completes the call; a read that missed (a receiver its layout does not name) runs the body as the
/// registers-only activation such an entry makes then (`CallEntry::activates_registers_only`), not a leave.
fn body_read_call(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
) -> u64 {
    let vm = unsafe { vm(cx) };
    // SAFETY: as `call_read_in_lane`.
    if let Some(value) = unsafe { body_read_answer(cx, call, target, this) } {
        call.registers.set(call.site.result, value);
        return LANE_CALL_COMPLETED;
    }
    let fixed = call.argc() <= target.params.min(FIXED_ARGUMENT_COPIES);
    let how = quench_runtime::staged::call_body::concrete_activation(
        target.entry.activates_registers_only(),
        target.forwards(),
        fixed,
        false,
    );
    if !how.plain {
        return miss(vm, Miss::CallReadAnswer);
    }
    enter_if_admitted(cx, call, target, this, how)
}

/// The value `target`'s read answers `call` with: memoized at the record where its layout has a
/// memo form (a register call's window), else read from the values it passes.
///
/// # Safety
/// As `call_read_in_lane`.
unsafe fn body_read_answer(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
) -> Option<Value> {
    if let (true, Arguments::Window { first, count }) = (call.memoizes(), call.site.arguments) {
        let passed = ReadArguments {
            registers: call.registers,
            base: first,
            passed: count,
        };
        return unsafe { answered_call_in_lane(cx, call.ip, target, passed, this) };
    }
    // SAFETY: the registers do not move while the read runs.
    let values = unsafe { call.values() };
    let passed = ReadArguments {
        registers: Registers(values.as_ptr().cast_mut()),
        base: Register::from_raw(0),
        passed: call.argc(),
    };
    unsafe { read_answer_in_lane(cx, target, passed, this) }
}

/// The target a lane body's call of `callee` activates: the site's linked entry, else the one
/// the lane's call resolves for a script function of the running program
/// (`resolved_call_form`: `Vm::resolve_script_call_target`), which links the site.
fn body_call_target_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee: Value,
    link: &std::cell::Cell<u16>,
) -> Option<*const ScriptCallTarget> {
    // The linked entry is the admission (`linked_script_call_entry`); its miss resolves through
    // the VM and admits a target of the running program (`staged::call_body::admits_target_program`).
    vm.linked_script_call_entry(callee, link).or_else(|| {
        if matches!(
            vm.function_record(callee),
            Some(record) if matches!(record.kind(), FunctionKind::Native(_))
        ) || vm.cross_call_entry(callee).is_some()
        {
            return None;
        }
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let resolved = vm.resolve_script_call_target(code, callee)?;
        if !concrete_admits_target_program(resolved.program().raw(), vm.active.program.raw()) {
            return None;
        }
        vm.linked_script_call_entry(callee, link)
    })
}
