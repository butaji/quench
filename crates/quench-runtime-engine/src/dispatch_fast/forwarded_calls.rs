//! dispatch_fast: forwarded calls.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

#[path = "forwarded_calls/linked_calls.rs"]
mod linked_calls;
pub(super) use linked_calls::{
    LinkedCall, passed_linked_binding_in_lane, spread_linked_binding_in_lane,
};

/// Notes the function a forwarded call calls as the site's callee, through its native `through`, for a body that
/// inlines it (`lane_unit::Planner::through_call`).
pub(super) fn note_forwarded_in_lane(
    vm: &mut Vm,
    i: &LaneInstruction,
    through: Value,
    callee: Value,
) {
    if let Some((program, function, _, false)) = vm.same_realm_script_target(callee)
        && program == vm.active.program
    {
        vm.note_site_callee(
            &i.call_link,
            crate::compiled::CallTarget {
                callee: crate::compiled::CalleeBinding::Forwarded { through, callee },
                function,
            },
        );
    }
}

/// Remembers `callee` for `function_call_miss`'s bound fast paths (`LaneStack::callees.bound_call`)
/// when it is a bound function of a user function: its words, with an empty list of bound
/// arguments kept as `undefined`, so the window alone is what such a call passes.
#[inline(never)]
pub(super) fn remember_bound_call_in_lane(vm: &mut Vm, callee: Value) {
    let Some(FunctionRecord {
        kind: FunctionKind::Native(Native::FunctionBoundCall),
        env,
        ..
    }) = vm.function_record(callee)
    else {
        return;
    };
    let Some((target, this, list)) = vm.bound_function_words(*env) else {
        return;
    };
    let list = if vm
        .heap_reads()
        .array_elements(list)
        .is_some_and(|elements| !elements.is_empty())
    {
        list
    } else {
        Value::UNDEFINED
    };
    if matches!(
        vm.function_record(target),
        Some(FunctionRecord {
            kind: FunctionKind::User(..),
            ..
        })
    ) {
        vm.lane_stack.callees.bound_call = Some((callee, target, this, list));
    }
}

/// `function_call_miss` of a bound function with bound arguments, which lead the values the
/// call passes (ECMA-262 10.4.1.1): the forwarded call with the values copied out
/// (`Vm::forwarded_call`), a user function's activation or frame call
/// (`FrameCallArguments::List`), else the general path.
#[inline(never)]
pub(super) fn bound_arguments_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: as in `function_call_miss`; the values are copied before anything runs.
    let window = unsafe { call_window_in_lane(r, i) };
    let Some((callee, receiver, args)) = remembered_bound_call_in_lane(vm, r, i, window)
        .or_else(|| walked_bound_call_in_lane(vm, r, i, window))
    else {
        return Resumed::Exit(exit(ip));
    };
    let Some(target) = passed_target_in_lane(cx, callee, args.len()) else {
        return passed_frame_call_in_lane(
            cx,
            r,
            ip,
            i,
            callee,
            receiver,
            FrameCallArguments::List(&args),
        );
    };
    let Some(this) = call_this_in_lane(vm, &target, receiver) else {
        return Resumed::Exit(exit(ip));
    };
    match activate_passed_in_lane(cx, r, ip, &target, &args, this) {
        Ok((registers, base)) => Resumed::At(registers, base, Carried::script(cx)),
        Err(next) => Resumed::Exit(next),
    }
}

/// The callee, receiver and passed values of a bound call the lane last made (`LaneStack::callees.bound_call`):
/// its target, a user function, and its receiver as remembered, and the passed values filled once,
/// the bound list's elements then the window, with no walk of its parts.
fn remembered_bound_call_in_lane(
    vm: &mut Vm,
    r: Registers,
    i: &LaneInstruction,
    window: &[Value],
) -> Option<(Value, Value, smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>)> {
    match vm.lane_stack.callees.bound_call {
        Some((bound, target, this, list)) if bound == r.get(i.b) && !list.is_undefined() => {
            vm.heap_reads().array_elements(list).map(|elements| {
                let bound = elements.as_slice();
                let mut args = smallvec::SmallVec::<[Value; INLINE_ARGUMENTS]>::with_capacity(
                    bound.len() + window.len(),
                );
                args.extend_from_slice(&bound);
                args.extend_from_slice(window);
                (target, this, args)
            })
        }
        _ => None,
    }
}

/// The callee, receiver and passed values of a bound call the lane has not remembered: the bound
/// function's forwarded call with the window read in place by the walk and copied once, behind the
/// bound prefix that leads it (`WindowArgs`). A user function's call is remembered for the next one.
fn walked_bound_call_in_lane(
    vm: &mut Vm,
    r: Registers,
    i: &LaneInstruction,
    window: &[Value],
) -> Option<(Value, Value, smallvec::SmallVec<[Value; INLINE_ARGUMENTS]>)> {
    let walked = vm.forwarded_call(
        r.get(i.b),
        r.get(i.c),
        quench_runtime::vm::function::WindowArgs::<INLINE_ARGUMENTS>::Window(window),
    );
    let quench_runtime::vm::function::Forwarded {
        callee,
        receiver,
        args,
        kind,
        ..
    } = walked?;
    if !matches!(kind, Some(FunctionKind::User(..))) {
        return None;
    }
    let args = args.into_owned();
    remember_bound_call_in_lane(vm, r.get(i.b));
    Some((callee, receiver, args))
}

/// The binding of `function_call_miss`'s activation of the frameless `callee` with the forwarded
/// `receiver` and `args`: its target (resolved into `resolved` where the site's link misses) and
/// receiver, or the outcome of a frame call or a cell entry the binding made instead.
#[inline(never)]
pub(super) fn forwarded_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (callee, receiver): (Value, Value),
    args: &[Value],
    resolved: &'a mut Option<ScriptCallTarget>,
) -> Result<(&'a ScriptCallTarget, Value), Resumed> {
    let vm = unsafe { vm(cx) };
    let Some(target) = forwarded_target_in_lane(cx, ip, callee, args.len(), resolved) else {
        return Err(Resumed::Exit(forwarded_frame_call_in_lane(
            cx, r, ip, i, callee, receiver, args,
        )));
    };
    // `call_this_value` without its boxing of primitives, which allocates.
    let Some(this) = call_this_in_lane(vm, target, receiver) else {
        return Err(Resumed::Exit(exit(ip)));
    };
    if let Some(resumed) = forwarded_cell_entry_in_lane(cx, r, ip, i, target, args, this) {
        return Err(resumed);
    }
    Ok((target, this))
}

/// `passed_target_in_lane` of a forwarded call's `callee` at the call record `ip`, whose read
/// memo slot links the callee's cache entry, as an array callback method's call links its
/// callback's (`callback_target_in_lane`): the link, tested first, skips the set's hash and the
/// cross-program and environment lookups for a callee the running program activates.
#[inline(always)]
pub(super) fn forwarded_target_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    callee: Value,
    passed: usize,
    resolved: &mut Option<ScriptCallTarget>,
) -> Option<&ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // SAFETY: a call record's operand is `call`.
    let link = unsafe { (*ip).operand.call.memo } as usize;
    if vm.script_call_holds(link, callee) && !constructing_in_lane(vm, callee) {
        // SAFETY: `script_call_holds` found the entry within the cache, which nothing
        // resolves into before the caller reads it; read in place, not copied.
        let target = unsafe {
            &*std::ptr::from_ref(
                vm.lane_stack
                    .resolved
                    .script_targets
                    .entries
                    .get_unchecked(link),
            )
        };
        if admits_activation_in_lane(target) {
            return Some(target);
        }
    }
    let target = resolved.insert(passed_target_in_lane(cx, callee, passed)?);
    if let Some(index) = vm.script_call_index(callee) {
        // SAFETY: as `requicken`: the record's operand is the call's, written in place.
        unsafe { (*ip.cast_mut()).operand.call.memo = index as u32 };
    }
    Some(target)
}

/// `enter_cell_body_in_lane` of a forwarded call of a plain target of the running program, passed
/// at most its parameters and not completing its caller, whose entry cell holds a body.
#[inline(always)]
pub(super) fn forwarded_cell_entry_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    args: &[Value],
    this: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let argc = u16::try_from(args.len())
        .ok()
        .filter(|argc| *argc <= target.params)?;
    (target.entry == CallEntry::Activates
        && !crosses_in_lane::<true>(cx, target)
        && i.a & quench_runtime::bytecode::RETURN_REGISTER == 0
        && !vm.scope.with_entered
        && activation_room_in_lane(vm, target))
    .then_some(())?;
    let method = unsafe { (*target.view).entered_cell_body() }?;
    enter_cell_body_in_lane(cx, r, ip, target, method, args.as_ptr(), argc, this)
}

/// The frameless target a forwarded or applied call of `callee` with `passed` values
/// activates: one of the running program (`script_target_in_lane`), another program's plain,
/// keeping or environment activation (`cross_call_entry`), or the running program's
/// environment target, which `script_target_in_lane` leaves to plain calls; an environment
/// target only when it binds each value to a parameter (`activate_environment_in_lane`).
#[inline(never)]
pub(super) fn passed_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    passed: usize,
) -> Option<ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // Matched in turn rather than chained: the combinators moved the target through copies.
    let target = match script_target_in_lane(cx, callee) {
        Some(target) => target,
        None => cross_or_own_target_in_lane(cx, callee)?,
    };
    if target.entry == CallEntry::Environment
        && passed > usize::from(target.params)
        && !vm
            .programs
            .residual(target.program())?
            .function(target.function as usize)
            .rest
    {
        return None;
    }
    Some(target)
}

/// The target `passed_target_in_lane` takes when the running program has no plain target of
/// `callee`: another program's activating or environment entry (`cross_call_entry`), else the
/// running program's environment entry.
fn cross_or_own_target_in_lane(cx: *mut LaneContext, callee: Value) -> Option<ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
    let cross = (!constructing_in_lane(vm, callee))
        .then(|| vm.cross_call_entry(callee))
        .flatten()
        .map(|entry| unsafe { &*entry })
        .filter(|target| target.entry.activates_across() || target.entry == CallEntry::Environment);
    // SAFETY: as above.
    let own = || {
        vm.script_call_entry(callee)
            .map(|entry| unsafe { &*entry })
            .filter(|target| {
                target.entry == CallEntry::Environment && target.program() == vm.active.program
            })
    };
    match cross {
        Some(target) => Some(*target),
        None => Some(*own()?),
    }
}

/// The activation of `target`, of the running program unless `MAY_CROSS`, for the record at
/// `ip` with receiver `this` and the `passed` values, which lie outside the caller's call
/// window (a forwarded or applied call's, a getter's none): a callee that keeps no passed
/// values (`ScriptCallTarget::forwards`) and is passed at most its parameters, or drops the
/// rest, takes the plain call's push (`activate_in_lane`); any other, a keeping activation.
#[inline(always)]
pub(super) fn activate_kept_in_lane<const MAY_CROSS: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    let argc = u16::try_from(passed.len()).unwrap_or(u16::MAX);
    // SAFETY: `ip` is a record of the running view.
    let returns = unsafe { (*ip).a } & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if !target.forwards()
        && (argc <= target.params || target.drops_extra_arguments())
        && (!returns || returning_call_admitted(cx))
        && !vm.scope.with_entered
        && activation_room_in_lane(vm, target)
    {
        let entry = LanePlainEntry::<MAY_CROSS, false>::new(
            cx,
            (r, ip),
            target,
            passed.as_ptr(),
            (this, false),
        );
        return Ok(entry.enter(argc.min(target.params)));
    }
    let arguments = ActivationArguments::Kept(passed.as_ptr(), passed.len());
    activate_keeping_in_lane::<MAY_CROSS>(cx, r, ip, target, arguments, this, false, None)
}

/// `function_call_miss` of a forwarded `callee` with no frameless target: a user function
/// the general loop pushes in place (`Vm::in_loop_call_target`) takes its frame as
/// `frame_call_in_lane` makes it, with the forwarded `receiver` and `args`, the call window's
/// tail. Any other takes the general path.
#[inline(never)]
pub(super) fn forwarded_frame_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Ip {
    let skip = usize::from(ImmediateLayout::argument_count(i.imm())) - args.len();
    passed_frame_call_in_lane(
        cx,
        r,
        ip,
        i,
        callee,
        receiver,
        FrameCallArguments::Window(skip),
    )
    .into_loop()
}

/// The frame call of `callee` with `receiver` and `passed` that `forwarded_frame_call_in_lane`
/// and an applied call (`apply_binding_in_lane`) make.
pub(super) fn passed_frame_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    receiver: Value,
    passed: FrameCallArguments<'_>,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if !unsafe { (*cx).script_calls } || returns && !returning_call_admitted(cx) {
        return Resumed::Exit(exit(ip));
    }
    let Some(target) = vm.in_loop_call_target(code, callee) else {
        return Resumed::Exit(exit(ip));
    };
    push_frame_call_in_lane(cx, r, ip, i, target, callee, receiver, passed)
}

/// Activates `target` with `passed` values and `this` in place, tail-replacing a returning call when required.
#[inline(always)]
pub(super) fn activate_passed_target_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    // SAFETY: `ip` is a call record of the active lane view.
    let returns = unsafe { (*ip).a } & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if returns && !returning_call_admitted(cx) {
        let vm = unsafe { vm(cx) };
        let replaced = if target.entry == CallEntry::Environment {
            tail_call_environment_in_lane(cx, vm, r, ip, target, passed, this)
        } else {
            u16::try_from(passed.len()).ok().and_then(|argc| {
                tail_call_plain_in_lane(cx, vm, r, target, passed.as_ptr(), argc, this)
            })
        };
        return replaced.ok_or_else(|| exit(ip));
    }
    if target.entry == CallEntry::Environment {
        return quench_runtime::staged::call_activation::step_activation_of(
            &mut Concrete::new(std::ptr::null()),
            &mut LaneEnvironmentCall {
                cx,
                r,
                ip,
                target,
                passed,
                this,
                constructs: false,
            },
            (),
        );
    }
    activate_kept_in_lane::<true>(cx, r, ip, target, passed, this)
}

/// A returning call of a native the lane answers in place (a host intrinsic such as Lua's multiple
/// return): it runs no guest code and keeps no frame, so it needs neither the generator resumption nor
/// the native call's layers, and the caller retiring before or after it is the same. A returning call
/// the lane does not admit leaves it; `None` makes any other admitted call.
#[inline]
fn returning_native_in_place(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    native: Native,
    args: &[Value],
) -> Option<Result<Option<Value>, Resumed>> {
    if let Some(value) =
        lane_native_calls::in_place_lane_native(cx, native, r.get(i.b), r.get(i.c), args)
    {
        return Some(Ok(Some(value)));
    }
    (!returning_call_admitted(cx)).then(|| Err(Resumed::Exit(exit(ip))))
}

/// The value of the native call `native_call_miss` makes in place (`native_value_in_lane`), which
/// its caller completes (`native_complete_in_lane`); `Err` where the call went on otherwise.
#[inline(always)]
pub(super) fn native_call_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    native: Native,
) -> Result<Option<Value>, Resumed> {
    // SAFETY: the call's window is registers of the running function, which the native
    // call copies before anything can move them.
    let args = unsafe { call_window_in_lane(r, i) };
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if returns && let Some(completed) = returning_native_in_place(cx, r, ip, i, native, args) {
        return completed;
    }
    if let Some(value) = in_place_lane_native(cx, native, r.get(i.b), r.get(i.c), args) {
        return Ok(Some(value));
    }
    if let Some((registers, start)) =
        generator_windows::resume_called_generator(cx, r, ip, i, native)
    {
        return Err(Resumed::At(registers, start, Carried::script(cx)));
    }
    Ok(non_in_place_native_value_in_lane(
        cx,
        ip,
        i,
        native,
        r.get(i.b),
        r.get(i.c),
        args,
    ))
}
