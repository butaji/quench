//! dispatch_fast: kept arguments.
#![allow(unused_imports)]
use super::*;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

/// The values the running function kept for its forwarded `arguments`: a forwarding
/// activation's, after its registers, or a frame's `original_arguments`.
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn kept_arguments_in_lane(cx: *mut LaneContext) -> Option<ActivationArguments> {
    let vm = unsafe { vm(cx) };
    if unsafe { (*cx).registers }.env().is_deleted() {
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        return Some(ActivationArguments::Kept(
            frame.original_arguments.as_ptr(),
            frame.original_arguments.len(),
        ));
    }
    let activation = vm.lane_stack.top_frame()?;
    let script = activation.script().filter(|script| script.forwards)?;
    let registers = usize::from(
        unsafe { &*(*cx).code }
            .function(activation.function() as usize)
            .registers,
    );
    // SAFETY: the activation's window holds its registers, then its kept values.
    let values = unsafe { activation.window_ptr().add(registers) };
    Some(ActivationArguments::Kept(values, usize::from(script.argc)))
}

/// The running keeping activation's kept-value count and its function, when the lane runs
/// one (`ScriptActivation::forwards`): its values follow its registers in its window, which
/// `r` names. `None` for a frame or any other activation.
///
/// # Safety
/// `cx` is the running lane's context.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn keeping_activation_in_lane(cx: *mut LaneContext) -> Option<(u16, u32)> {
    if unsafe { (*cx).registers }.env().is_deleted() {
        return None;
    }
    let activation = unsafe { vm(cx) }.lane_stack.top_frame()?;
    let script = activation.script().filter(|script| script.forwards)?;
    Some((script.argc, activation.function()))
}

/// The count of the running function's `arguments` binding in local `slot`, for the
/// `ArgumentsLength` row (`EnvironmentFrame::arguments_length`): a keeping activation's kept-value count.
/// `KEPT`: the view proved `slot` its function's kept arguments (`Function::kept_arguments`).
/// `None` leaves the count to the row's general step, which reads the frame's or window's binding.
///
/// # Safety
/// `cx` is the running lane's context, and `slot` its function's validated local slot.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn arguments_count<const KEPT: bool>(
    cx: *mut LaneContext,
    slot: u16,
) -> Option<Value> {
    if unsafe { (*cx).registers }.env().is_deleted() {
        return unsafe { frame_arguments_count(cx, slot) };
    }
    if let Some((argc, function)) = unsafe { keeping_activation_in_lane(cx) }
        // SAFETY: the context's program outlives the lane run.
        && (KEPT || unsafe { &*(*cx).code }.function(function as usize).arguments_slot == Some(slot))
    {
        return Some(Value::integer(i32::from(argc)));
    }
    None
}

/// The count of an environment window's `arguments` binding (`FLAG_WINDOW`), whose function reads only the
/// values passed (`Function::reads_passed_arguments_only`): its activation keeps every one (`arguments_local`), so
/// the count is the activation's; a frame run's is its binding's (`frame_arguments_count`).
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn window_arguments_count(cx: *mut LaneContext, slot: u16) -> Option<Value> {
    if unsafe { (*cx).registers }.env().is_deleted() {
        return unsafe { frame_arguments_count(cx, slot) };
    }
    let script = unsafe { vm(cx) }.lane_stack.top_frame()?.script()?;
    Some(Value::integer(i32::from(script.argc)))
}

/// The count of a frame run's `arguments` binding in local `slot`, as the general path reads it
/// (`Vm::owner_arguments_read`): the values the frame was passed while the binding is unmaterialized,
/// else the own `length` of the arguments object it holds (`Vm::arguments_object_length`). `None`
/// for a binding the frame does not hold, or an object whose `length` is no longer its own data.
///
/// # Safety
/// `cx` is the running lane's context over a frame, and `slot` its function's validated local slot.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn frame_arguments_count(cx: *mut LaneContext, slot: u16) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let frame = unsafe { (*cx).frame() };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // Only the frame's own registers: a body entered beside it runs with none of its own (`kept_values`).
    if !std::ptr::eq(vm.frames[frame].registers.as_ptr(), unsafe { (*cx).registers }.0.cast_const())
        || code.function(vm.frames[frame].function as usize).arguments_slot != Some(slot)
    {
        return None;
    }
    // SAFETY: as the caller guarantees.
    let binding = unsafe { vm.read_validated_local(frame, usize::from(slot)) };
    if binding == Value::UNMATERIALIZED_ARGUMENTS {
        let passed = vm.frames[frame].original_arguments.len();
        return Some(Value::integer(i32::try_from(passed).ok()?));
    }
    vm.arguments_object_length(binding)
}

/// The value at `index` of a frame run's `arguments` binding in local `slot`, as the general path reads
/// it while the binding is unmaterialized: the frame's passed value there, `undefined` past them. `None`
/// for a binding the frame does not hold or has materialized, whose element reads are the object's.
///
/// # Safety
/// `cx` is the running lane's context over a frame, and `slot` its function's validated local slot.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn frame_argument_at(cx: *mut LaneContext, slot: u16, index: u16) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let frame = unsafe { (*cx).frame() };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if !std::ptr::eq(vm.frames[frame].registers.as_ptr(), unsafe { (*cx).registers }.0.cast_const())
        || code.function(vm.frames[frame].function as usize).arguments_slot != Some(slot)
        || unsafe { vm.read_validated_local(frame, usize::from(slot)) } != Value::UNMATERIALIZED_ARGUMENTS
    {
        return None;
    }
    Some(vm.frames[frame].original_arguments.get(usize::from(index)).copied().unwrap_or(Value::UNDEFINED))
}

/// The keeping activation's `arguments` binding a local read of its slot takes (`EnvironmentFrame::arguments_binding`): a
/// frame run reads its own binding as the general path does (`Vm::read_validated_local`, which materializes it);
/// a frameless activation's is the unmaterialized marker a forwarding read passes on (`OBJECT` false), or the
/// object made from the values it kept (`OBJECT` true, `Vm::activation_arguments_object`), which the keeping
/// activation's last read makes. `None` where the object cannot be made: the row leaves to its miss.
/// Subsumes the hand loads `lane_load_forwarded_arguments` and `lane_load_kept_arguments_object` of the lane.
///
/// # Safety
/// `cx` is the running lane's context, and `r` its register file.
pub(super) unsafe fn kept_arguments_binding<const OBJECT: bool>(
    cx: *mut LaneContext,
    r: Registers,
    slot: u16,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // The forwarding check: a frame run's registers hold the deleted environment marker.
    if unsafe { (*cx).registers }.env().is_deleted() {
        // SAFETY: validated bytecode bounds the slot by Function.locals, and the frame is the running one.
        return Some(unsafe { vm.read_validated_local((*cx).frame(), usize::from(slot)) });
    }
    if !OBJECT {
        return Some(Value::UNMATERIALIZED_ARGUMENTS);
    }
    unsafe { keeping_activation_arguments_object(vm, cx, r) }
}

/// The object a keeping activation's last read makes from the values it kept
/// (`Vm::activation_arguments_object`), or `None` where the object cannot be made.
///
/// # Safety
/// `cx` is the running lane's context, and `r` its register file.
unsafe fn keeping_activation_arguments_object(
    vm: &mut Vm,
    cx: *mut LaneContext,
    r: Registers,
) -> Option<Value> {
    let Some((function, Some(script))) = vm
        .lane_stack
        .top_frame()
        .map(|activation| (activation.function(), activation.script()))
    else {
        return None;
    };
    // SAFETY: the context's program outlives the lane run.
    let body = unsafe { &*(*cx).code }.function(function as usize);
    // A keeping activation's values follow its registers (`activate_keeping_in_lane`).
    let kept = (0..script.argc)
        .map(|index| r.get(Register::from_raw(body.registers + index)))
        .collect::<SmallVec<[Value; INLINE_ARGUMENTS]>>();
    let context = CallOrigin::user_function(function, script.callee);
    let arguments = vm.activation_arguments_object(body, context, &kept).ok()?;
    note_allocation(vm);
    Some(arguments)
}

/// The frameless target of a lane call to `callee`, resolved on first use.
/// Whether `callee` is the target of a `new` whose `new.target` the general path still
/// holds (`Vm::construct_target`): a lane activation would not bind it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn constructing_in_lane(vm: &Vm, callee: Value) -> bool {
    vm.call
        .construct_target
        .is_some_and(|target| target.callee == callee)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn script_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
) -> Option<ScriptCallTarget> {
    script_target_in_in_lane(cx, callee, &mut None).copied()
}

/// `script_target_in_lane`'s target, read in place where the cache holds it, else resolved
/// into `resolved`. The cache's entry holds until the next resolution or collection.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn script_target_in_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    resolved: &mut Option<ScriptCallTarget>,
) -> Option<&ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // The paths besides a plain call (constructions, getters, forwarded and applied calls)
    // activate callees of the running program alone. Another program's callee, once
    // resolved, is held apart (`cross_call_entry`) for the callers that activate across
    // programs; resolving it again would only find it so.
    // The cached entry is tested and used in place; `script_call_holds` admitted it for the
    // active program already.
    if let Some(entry) = vm.script_call_entry(callee) {
        // SAFETY: the entry is read before anything else touches the cache.
        let target = unsafe { &*entry };
        return admits_activation_in_lane(target).then_some(target);
    }
    // A cached entry or cross entry is admitted by its link's compare, which refuses under
    // any condition (no script calls, a construction pending); a resolve makes no compare, so
    // the conditions refuse it here, once, for every unlinked caller.
    if vm.lane_stack.refuses_any() || vm.cross_call_entry(callee).is_some() {
        return None;
    }
    // Resolving remembers the target first in its set, which moves (or, as the table grows,
    // frees) the entry a running leaf names (`LeafCall::target`): the leaf becomes its
    // activation first, as a getter's or a trap's activation makes it.
    materialize_running_leaf_in_lane(cx);
    let active = vm.active.program;
    *resolved = vm
        .resolve_script_call_target(unsafe { &*(*cx).code }, callee)
        .filter(|target| target.program() == active && admits_activation_in_lane(target));
    resolved.as_ref()
}

/// The instance environment the running Wasm function reads its bindings from: the
/// export's (`LaneContext::instance`) above a JavaScript call of it, else its frame's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn instance_env_in_lane(cx: *mut LaneContext) -> Value {
    // SAFETY: the context outlives the lane run.
    let instance = unsafe { (*cx).instance };
    if !instance.is_deleted() {
        return instance;
    }
    unsafe { vm(cx).frames[(*cx).frame()].env }
}

/// Make `program` the lane's running program, as a call into or a return to one of its
/// functions makes it the general loop's executing one: the residual, lane views and
/// constants its records read, and the VM's active program, whose cache layout its sites
/// index.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn enter_program_in_lane(cx: *mut LaneContext, program: ProgramId) {
    let vm = unsafe { vm(cx) };
    let context = vm.program_context_in_lane(program);
    // SAFETY: `program_context_in_lane` of this VM.
    unsafe { vm.activate_context(program, context) };
    // The innermost plain activation's caller program (`PlainFrames::program`) is the program
    // the next plain push runs under. An emitted direct call bumps the plain depth without
    // writing it, so after a crossing push (whose side record keeps its own caller program)
    // the word must name the entered program, or a plain frame pushed above it by emitted
    // code reads its caller as the crossing frame's caller program.
    vm.lane_stack.plain.program.set(program);
    // SAFETY: the context outlives the lane run; the store keeps the program's residual,
    // views and constants for it, and its context names them.
    unsafe {
        (*cx).code = (*context).code;
        (*cx).program = program;
        (*cx).views = (*context).views;
        (*cx).constants = (*context).constants;
    }
}
