//! dispatch_fast: frame calls and construction.
#![allow(unused_imports)]
use super::*;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

/// Whether `args` lie in the running function's registers, as its call record's window does:
/// the frame parked at the call (the lane's own, or the one the innermost activation becomes,
/// which a collection makes first) holds them live at the call's pc, where the collector scans
/// a parked frame (`Frame::source_instruction_pc`). Values a call made of others (an `apply`'s
/// array elements, a bound prefix) lie elsewhere. Only addresses are compared.
#[inline(always)]
pub(super) fn arguments_in_window(cx: *mut LaneContext, args: &[Value]) -> bool {
    if args.is_empty() {
        return true;
    }
    let count = usize::from(running_body_in_lane(cx).registers);
    let registers = unsafe { (*cx).registers.0 }.cast_const();
    let first = args.as_ptr();
    registers <= first && first.wrapping_add(args.len()) <= registers.wrapping_add(count)
}

/// Whether the lane's registers are its frame's register file, which stays where it is while
/// the frame is parked at a call.
#[inline(always)]
pub(super) fn registers_are_frames(vm: &Vm, cx: *mut LaneContext) -> bool {
    // SAFETY: the lane runs, so its context lives.
    unsafe {
        (*cx).has_frame()
            && vm.frames[(*cx).frame()].registers.as_ptr() == (*cx).registers.0.cast_const()
    }
}

/// A native call at the lane `Call` record `ip` made from the running frame: the callee
/// observes the frame stack, so lane activations become frames first, as leaving the lane
/// would make them, and `call` runs from the innermost one. `None` leaves the error it raised
/// in `Vm::lane_raised`.
#[inline(always)]
pub(super) fn call_from_frame_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    call: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<Value, JsError>,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: `ip` is a record of the active view, which is the running function's.
    let call_pc = unsafe { record_pc(cx, ip) };
    // SAFETY: the lane context is live while its run materializes.
    unsafe { vm.materialize_lane_activations(cx) };
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // active view, which is the running frame's.
    let (code, frame) = unsafe { (&*(*cx).code, (*cx).frame()) };
    vm.frames[frame].pc = call_pc + 1;
    vm.frames[frame].pc_is_resume = true;
    run_native_call_from_frame(vm, cx, ip, code, call)
}

/// The native call of `call_from_frame_in_lane`, once the frames hold the call's pc: the lane's
/// native site is set for the call's duration, and the call's error is raised in the lane.
fn run_native_call_from_frame(
    vm: &mut Vm,
    cx: *mut LaneContext,
    ip: Ip,
    code: &ResidualProgram,
    call: impl FnOnce(&mut Vm, &ResidualProgram) -> Result<Value, JsError>,
) -> Option<Value> {
    // The native branch of `Vm::call_value_with_target_inner`, whose callee this is; its
    // calls of JavaScript run in this lane while it runs from this frame.
    let site = LaneNativeCall {
        cx: cx.cast(),
        call: ip,
        frames: vm.frames.len(),
    };
    let outer = vm.lane.native.replace(site);
    let result = call(vm, code);
    vm.lane.native = outer;
    // The native's allocations may make a collection due, which the lane's safepoints take.
    note_allocation(vm);
    // A host edge can change the thread's guest-call allowance. Rebind the
    // capacity certificate here, before any lane/native entry consumes it.
    vm.lane_stack.refresh_activation_limit();
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            vm.lane.completion.raise(error);
            None
        }
    }
}

/// A lane `new` of a native that `Native::constructs_from_lane` admits, made as the general
/// path makes it (`Vm::construct_value_with_new_target`) from the running frame, after
/// activations become frames, as `call_native_in_lane` makes a call. `None` exits to the general
/// path, which raises the error the construction stashed in `Vm::lane_raised` or makes one
/// this does not admit.
#[inline(never)]
pub(super) fn construct_native_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    callee: Value,
    new_target: Value,
    args: &[Value],
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if !unsafe { (*cx).script_calls } || vm.call.construct_target.is_some() {
        return None;
    }
    // The values are copied before activations become frames, which moves the registers
    // they may lie in; the frames then root what the construction passes.
    let arguments = quench_runtime::vm::call_arguments::CallArguments::from_slice(args);
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // running function's view.
    let call_pc = unsafe { record_pc(cx, ip) };
    let beside = enter_construction_in_lane(vm, cx, callee, call_pc);
    // SAFETY: as above; the construction runs from the running function's program.
    let code = unsafe { &*(*cx).code };
    let result = vm.construct_value_with_new_target(code, callee, new_target, arguments.as_slice());
    // The construction's allocations may make a collection due, which the lane's safepoints
    // take.
    note_allocation(vm);
    finish_construction_in_lane(vm, cx, call_pc, beside, result)
}

/// Where a native construction of the lane runs at `call_pc`: beside the activations when the
/// callee's native admits it, observing no frames (`Vm::lane_deferred`), else from the frames the
/// activations become. Returns whether it runs beside them.
fn enter_construction_in_lane(
    vm: &mut Vm,
    cx: *mut LaneContext,
    callee: Value,
    call_pc: usize,
) -> bool {
    // A native's construction runs beside the activations, as a native call beside them
    // runs (`call_native_in_lane`): the first point that observes frames makes them frames.
    let beside = vm.lane_stack.has_frames() && vm.constructs_beside_activations(callee);
    if beside {
        vm.lane.deferred = Some(DeferredLaneCall {
            cx: cx.cast(),
            call_pc,
            frames: vm.frames.len(),
        });
    } else {
        // SAFETY: the lane context is live while its run materializes.
        unsafe { vm.materialize_lane_activations(cx) };
        let frame = unsafe { (*cx).frame() };
        vm.frames[frame].pc = call_pc + 1;
        vm.frames[frame].pc_is_resume = true;
    }
    beside
}

/// The lane's result of a native construction made by `construct_native_in_lane`. An error from
/// a construction that ran beside the activations is raised from the frames they become, which
/// the general path raises it from.
fn finish_construction_in_lane(
    vm: &mut Vm,
    cx: *mut LaneContext,
    call_pc: usize,
    beside: bool,
    result: Result<Value, JsError>,
) -> Option<Value> {
    let unobserved = beside && vm.lane.deferred.take().is_some();
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            // The general path raises it from the frames the activations become.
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

/// The native parent a `new` of `callee` constructs in its place: `callee`'s own parent
/// (`[[GetPrototypeOf]]`) when its constructor only constructs it
/// (`Function::super_forwarding`) and that parent is a native the lane constructs other
/// than an error constructor, with what the constructor passes on.
#[inline(never)]
pub(super) fn super_forwarded_parent_in_lane(
    vm: &Vm,
    callee: Value,
) -> Option<(Value, quench_runtime::bytecode::SuperForwarded)> {
    // A plan with a recorded user parent (`super_construction`) is no native forwarding: its
    // construction goes straight to that plan, not decoding the constructor's body each time.
    if holding_construct_plan_index(vm, callee)
        .is_some_and(|index| vm.lane_stack.construct_plans[index].super_parent != Value::UNDEFINED)
    {
        return None;
    }
    let Some(FunctionRecord {
        kind: FunctionKind::User(program, function),
        ..
    }) = vm.function_record(callee)
    else {
        return None;
    };
    let code = vm.programs.residual(*program)?;
    let body = code.function_get(*function as usize)?;
    if !body.derived_constructor {
        return None;
    }
    // The parent first: a class whose parent is no native the lane constructs, as every
    // user class hierarchy's, declines here without decoding its constructor's body
    // (`Function::super_forwarding`, ~900 Ir), which every `new` of it would otherwise pay.
    let parent = vm.object_data(callee)?.proto();
    if !native_parent_constructed_in_lane(vm, parent) {
        return None;
    }
    Some((parent, body.super_forwarding(&code.atoms, &code.constants)?))
}

/// Whether `parent` is a native that a forwarding `super(...)` constructs in the lane: one the
/// lane constructs other than an error constructor (an error's stack starts past its
/// constructors' frames, which this construction would not make), or an array.
fn native_parent_constructed_in_lane(vm: &Vm, parent: Value) -> bool {
    matches!(
        vm.function_record(parent),
        Some(FunctionRecord {
            kind: FunctionKind::Native(native),
            ..
        }) if (native.constructs_from_lane() && !native.is_error_constructor())
            || *native == Native::Array
    )
}

/// `new callee(...)` of a class whose constructor only constructs its native `parent`
/// (`super_forwarded_parent_in_lane`): the parent's construction with what the constructor
/// passes on (every value, or its parameters with missing ones `undefined`) and `callee`
/// as `new.target`, as the body's `super(...)` makes it; its receiver is the construction's
/// value.
#[inline(never)]
pub(super) fn construct_forwarded_parent_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    (parent, forwarded): (Value, quench_runtime::bytecode::SuperForwarded),
) -> Resumed {
    let passed = forwarded_arguments_in_lane(r, i, forwarded);
    let vm = unsafe { vm(cx) };
    // An array subclass's `super(...)`: the intrinsic's array with the class's `prototype`,
    // made in place and named as the general path names it (`capture_constructed_value`).
    if vm.call.construct_target.is_none()
        && matches!(
            vm.function_record(parent),
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::Array),
                ..
            })
        )
        && let Some(array) = vm.array_construction_by(callee, &passed)
    {
        vm.capture_constructed_value(array, parent, false);
        note_allocation(vm);
        return native_complete_in_lane(cx, ip, i, Some(array));
    }
    let value = construct_native_in_lane(cx, ip, parent, callee, &passed);
    native_complete_in_lane(cx, ip, i, value)
}

/// The values a forwarding `super(...)` passes on from the constructor's call record `i`: every
/// value passed to the constructor, or its parameters with the missing ones `undefined`.
#[inline(always)]
fn forwarded_arguments_in_lane(
    r: Registers,
    i: &LaneInstruction,
    forwarded: quench_runtime::bytecode::SuperForwarded,
) -> smallvec::SmallVec<[Value; INLINE_ARGUMENTS]> {
    let argc = usize::from(ImmediateLayout::argument_count(i.imm()));
    let count = match forwarded {
        quench_runtime::bytecode::SuperForwarded::Passed => argc,
        quench_runtime::bytecode::SuperForwarded::Parameters(count) => usize::from(count),
    };
    (0..count)
        .map(|index| {
            if index < argc {
                r.get(i.c + index as u16)
            } else {
                Value::UNDEFINED
            }
        })
        .collect()
}

/// A forwarding target's staged activation (`step_activation_of`): its window's own
/// (`LaneWindowCall`), or a keeping activation's (`LaneKeepingCall`).
pub(super) enum ForwardingCall<'a> {
    Window(LaneWindowCall<'a, false>),
    Keeping(LaneKeepingCall<'a>),
}

/// `script_call_keeping_miss`'s binding: the activation of a callee whose target forwards its
/// window, which gathers or keeps it; the record to continue at; or `None` for a callee whose target
/// keeps nothing, which the full form calls. The site's linked entry is read in place, as
/// `script_call_environment_miss` reads it, unless its activation allocates (a rest array): then,
/// as for a target the general lookup resolves, `slot` holds a copy. Inline in its one handler, which
/// is itself out of line.
#[inline(always)]
pub(super) fn keeping_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    slot: &'a mut Option<ScriptCallTarget>,
) -> Result<ForwardingCall<'a>, Option<Ip>> {
    if !unsafe { (*cx).script_calls } {
        return Err(Some(exit(ip)));
    }
    let target = forwarding_target_in_lane(cx, r.get(i.b), i, slot).ok_or(None)?;
    if !target.forwards() {
        return Err(None);
    }
    let this =
        call_this_in_lane(unsafe { vm(cx) }, target, r.get(i.c)).ok_or_else(|| Some(exit(ip)))?;
    Ok(forwarding_call(cx, (r, ip), i, target, this))
}

/// The staged activation of a forwarding `target` (`keeping_binding_in_lane`) with receiver `this`:
/// its gathering or keeping window, else a keeping activation.
#[inline(always)]
fn forwarding_call<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    target: &'a ScriptCallTarget,
    this: Value,
) -> ForwardingCall<'a> {
    let window = ImmediateLayout::call_window_base(i.imm());
    if gathers_window(target) {
        // SAFETY: the call's window of `r` holds its `argc` values.
        let passed = unsafe { r.0.add(usize::from(window)).cast_const() };
        let argc = ImmediateLayout::argument_count(i.imm());
        return ForwardingCall::Window(LaneWindowCall::gathering(
            cx,
            (r, ip),
            target,
            (passed, argc),
            this,
        ));
    }
    if target.entry == CallEntry::Keeps {
        return ForwardingCall::Window(LaneWindowCall::keeping(cx, (r, ip), target, window, this));
    }
    let arguments = ActivationArguments::Window(window);
    ForwardingCall::Keeping(LaneKeepingCall::new::<false>(
        cx,
        (r, ip),
        target,
        arguments,
        (this, false),
        None,
    ))
}

/// The target of `callee` a forwarding call activates (`keeping_binding_in_lane`): the site's linked
/// entry in place, or a copy in `slot` of it or of the general lookup's.
#[inline(always)]
fn forwarding_target_in_lane<'a>(
    cx: *mut LaneContext,
    callee: Value,
    i: &LaneInstruction,
    slot: &'a mut Option<ScriptCallTarget>,
) -> Option<&'a ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // SAFETY: as `Vm::script_call_entry`; nothing before the activation resolves a target.
    let linked = (!constructing_in_lane(vm, callee))
        .then(|| {
            vm.linked_script_call_entry(callee, &i.call_link)
                .map(|target| unsafe { &*target })
        })
        .flatten()
        .filter(|target| admits_activation_in_lane(target));
    Some(match linked {
        Some(target) if !forwarding_allocates(target) => target,
        Some(target) => slot.insert(*target),
        None => slot.insert(script_target_in_lane(cx, callee)?),
    })
}

/// Whether a forwarding target's window gathers its rest without keeping the values passed.
fn gathers_window(target: &ScriptCallTarget) -> bool {
    target.entry == CallEntry::Gathers && target.forms & TARGET_GATHERS_KEEPING == 0
}

/// Whether a forwarding target's activation allocates before it reads the target: a rest array,
/// which a gathering window makes unless it is a rest view, and a keeping activation may make.
fn forwarding_allocates(target: &ScriptCallTarget) -> bool {
    if gathers_window(target) {
        return target.forms & TARGET_REST_VIEW == 0;
    }
    target.forwards() && target.entry != CallEntry::Keeps
}
