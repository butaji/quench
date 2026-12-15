//! A lane body's call: the callee's activation is pushed and the body leaves for the lane at the
//! callee's first record (`LaneExit::Callee`), so no native frame nests under the body. The
//! callee's return completes the call in the interpreter, as an interpreted call's does
//! (`tiering-model` 2.4, `architecture/bjit-trampoline.md`). Array iteration still runs its
//! callbacks nested (`finish_array_iteration`).
use super::body_forms::BodyCall;
use super::lane_body_stats::{Miss, miss};
use super::*;
use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_LEFT, LANE_CALL_RETIRED};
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
#[inline(always)]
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
    Some(Resumed::Exit(exit(frame.call())))
}

/// Whether `resume`, the record a body's callee left at, is where the lane left for the
/// general path (`finish`), not a record the lane continues at.
#[inline(always)]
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
        left_at(cx, exit(left), Value::UNDEFINED)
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
    let cx = context as usize as *mut LaneContext;
    let vm = unsafe { vm(cx) };
    // `in_innermost_frame`'s own steps: link the native frames, materialize a running leaf, and install the
    // innermost native frame's caller state where one stands (any depth, not only the top).
    vm.link_natives(cx);
    super::leaf_calls::materialize_running_leaf_in_lane(cx);
    let calling = calling_invalidation(cx);
    // SAFETY: the caller's contract.
    let (status, in_place) = unsafe { body_call_in_frame(cx, call_pc) };
    // SAFETY: `context` is the running lane's.
    unsafe { refresh_body_bases(context) };
    let vm = unsafe { self::vm(cx) };
    // A completed call leaves the running body's frames as it found them: its run's direct calls are bound again,
    // once its own activation stands (a body entered through its cell is a leaf until its first helper call).
    if status == LANE_CALL_COMPLETED && unsafe { (*cx).leaf.call }.is_null() {
        vm.rearm_direct_calls();
    }
    // A call that completed while the body it was called from retired ends the body: the lane resumes the
    // caller after the call with the value the call wrote (`LaneExit::Retired`, `retired_left_in_lane`).
    if status == LANE_CALL_COMPLETED && invalidation_set(calling) {
        // SAFETY: `call_pc` is a record of the running body's function, as `body_call_in_lane` takes it.
        unsafe { retired_value_into_acc(cx, call_pc) };
        return (LANE_CALL_RETIRED, in_place);
    }
    (status, in_place)
}

/// The invalidation word (`LaneMethod::invalidation`) of the body a helper call is made from: the innermost native
/// frame's body where one stands (a body entered by a direct call), else the body the lane entered
/// (`LaneContext::running_invalidation`). Zero for none.
fn calling_invalidation(cx: *mut LaneContext) -> usize {
    // SAFETY: the context is the running lane's; a native frame's body is the live `LaneMethod` its header names.
    unsafe {
        match vm(cx).lane_stack.top_native() {
            Some(frame) => (*(frame.body as *const crate::compiled::LaneMethod)).invalidation.address(),
            None => (*cx).running_invalidation,
        }
    }
}

/// Whether the invalidation word `word` is set: the body it belongs to retired (zero names no body).
fn invalidation_set(word: usize) -> bool {
    // SAFETY: a running body's word outlives its run (`LaneMethod::invalidation`).
    word != 0 && unsafe { *(word as *const u64) } != 0
}

/// Stores the value a completed call at record `call_pc` wrote to its register in `callee_acc`, the value a
/// `Retired` leave carries (`leave_by`).
///
/// # Safety
/// `cx` is the running lane's, and `call_pc` a record of its running function.
unsafe fn retired_value_into_acc(cx: *mut LaneContext, call_pc: u64) {
    // SAFETY: as the caller's contract; the call's register is one of the window's.
    unsafe {
        let call = (*cx).base.add(call_pc as usize);
        let register = usize::from((*call).a & quench_runtime::bytecode::REGISTER_MASK);
        (*cx).callee.callee_acc = (*cx).registers.0.add(register).read();
    }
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
    body_activate_in_lane(cx, call, target, this, false, how)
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
        base: 0,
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
            Some(FunctionRecord {
                kind: FunctionKind::Native(_),
                ..
            })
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
