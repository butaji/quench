//! dispatch_fast: forwarded calls.
#![allow(unused_imports)]
use super::*;

/// Notes the function a forwarded call calls as the site's callee, through its native `through`, for a body that
/// inlines it (`lane_unit::Planner::through_call`).
pub(super) fn note_forwarded_in_lane(
    vm: &mut Vm,
    i: &LaneInstruction,
    through: Value,
    callee: Value,
) {
    if let Some((program, function, _, false)) = vm.same_realm_script_target(callee)
        && program == vm.active_program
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

/// Remembers `callee` for `function_call_miss`'s bound fast paths (`LaneStack::bound_call`)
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
        .is_some_and(|elements| elements.len() != 0)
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
        vm.lane_stack.bound_call = Some((callee, target, this, list));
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
    // The bound function the lane last called (`LaneStack::bound_call`): its target, a user
    // function, and its receiver as remembered, and the passed values filled once, the bound
    // list's elements then the window, with no walk of its parts.
    let remembered = match vm.lane_stack.bound_call {
        Some((bound, target, this, list)) if bound == r.get(i.b) && !list.is_undefined() => {
            vm.heap_reads().array_elements(list).map(|elements| {
                let bound = elements.as_slice();
                let mut args =
                    smallvec::SmallVec::<[Value; FRAME_CALL_INLINE_ARGUMENTS]>::with_capacity(
                        bound.len() + window.len(),
                    );
                args.extend_from_slice(&bound);
                args.extend_from_slice(window);
                (target, this, args)
            })
        }
        _ => None,
    };
    let (callee, receiver, args) = match remembered {
        Some(call) => call,
        None => {
            // The window is read in place by the walk and copied once, behind the bound
            // prefix that leads it (`WindowArgs`).
            let walked = vm.forwarded_call(
                r.get(i.b),
                r.get(i.c),
                quench_runtime::vm::function::WindowArgs::<FRAME_CALL_INLINE_ARGUMENTS>::Window(
                    window,
                ),
            );
            let Some(quench_runtime::vm::function::Forwarded {
                callee,
                receiver,
                args,
                kind,
                ..
            }) = walked
            else {
                return Resumed::Exit(exit(ip));
            };
            if !matches!(kind, Some(FunctionKind::User(..))) {
                return Resumed::Exit(exit(ip));
            }
            let args = args.into_owned();
            remember_bound_call_in_lane(vm, r.get(i.b));
            (callee, receiver, args)
        }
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

/// `function_call_miss`'s activation of the frameless `callee` with the forwarded `receiver`
/// and `args`: the callee's registers and first record, or the record to continue at. Out of line, as `construct_keeping_activation_in_lane`.
#[inline(never)]
pub(super) fn function_call_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Resumed {
    let vm = unsafe { vm(cx) };
    let mut resolved = None;
    let Some(target) = forwarded_target_in_lane(cx, ip, callee, args.len(), &mut resolved) else {
        return Resumed::Exit(forwarded_frame_call_in_lane(
            cx, r, ip, i, callee, receiver, args,
        ));
    };
    // `call_this_value` without its boxing of primitives, which allocates.
    let Some(this) = call_this_in_lane(vm, target, receiver) else {
        return Resumed::Exit(exit(ip));
    };
    if let Some(resumed) = forwarded_cell_entry_in_lane(cx, r, ip, i, target, args, this) {
        return resumed;
    }
    match activate_passed_in_lane(cx, r, ip, target, args, this) {
        Ok((registers, base)) => Resumed::At(registers, base, Carried::script(cx)),
        Err(next) => Resumed::Exit(next),
    }
}

/// `passed_target_in_lane` of a forwarded call's `callee` at the call record `ip`, whose read
/// memo slot links the callee's cache entry, as an array callback method's call links its
/// callback's (`callback_target_in_lane`): the link, tested first, skips the set's hash and the
/// cross-program and environment lookups for a callee the running program activates.
#[inline(always)]
pub(super) fn forwarded_target_in_lane<'a>(
    cx: *mut LaneContext,
    ip: Ip,
    callee: Value,
    passed: usize,
    resolved: &'a mut Option<ScriptCallTarget>,
) -> Option<&'a ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // SAFETY: a call record's operand is `call`.
    let link = unsafe { (*ip).operand.call.memo } as usize;
    if vm.script_call_holds(link, callee) && !constructing_in_lane(vm, callee) {
        // SAFETY: `script_call_holds` found the entry within the cache, which nothing
        // resolves into before the caller reads it; read in place, not copied.
        let target = unsafe {
            &*std::ptr::from_ref(vm.lane_stack.script_targets.entries.get_unchecked(link))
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
        && !vm.with_scope_entered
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
        None => {
            // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
            let cross = (!constructing_in_lane(vm, callee))
                .then(|| vm.cross_call_entry(callee))
                .flatten()
                .map(|entry| unsafe { &*entry })
                .filter(|target| {
                    target.entry.activates_across() || target.entry == CallEntry::Environment
                });
            // SAFETY: as above.
            let own = || {
                vm.script_call_entry(callee)
                    .map(|entry| unsafe { &*entry })
                    .filter(|target| {
                        target.entry == CallEntry::Environment
                            && target.program() == vm.active_program
                    })
            };
            match cross {
                Some(target) => *target,
                None => *own()?,
            }
        }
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

/// The activation of a `passed_target_in_lane` with receiver `this` and the `passed` values:
/// an environment activation, a plain call's push where the callee keeps nothing past its
/// parameters, or a keeping one, which keeps them; either may enter another program
/// (`Completion::Cross`).
#[inline(always)]
pub(super) fn activate_passed_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    if target.entry == CallEntry::Environment {
        return activate_environment_in_lane(cx, r, ip, target, passed, (this, false));
    }
    activate_kept_in_lane::<true>(cx, r, ip, target, passed, this)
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
        && !vm.with_scope_entered
        && activation_room_in_lane(vm, target)
    {
        return Ok(push_passed_in_lane::<MAY_CROSS, false>(
            cx,
            r,
            ip,
            target,
            passed.as_ptr(),
            argc.min(target.params),
            this,
            false,
        ));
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
/// and an applied call (`apply_activation_in_lane`) make.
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
        #[cfg(feature = "profile-lane-exits")]
        record_declined_frame_call(vm, callee);
        return Resumed::Exit(exit(ip));
    };
    push_frame_call_in_lane(cx, r, ip, i, target, callee, receiver, passed)
}

/// Records the frame call of `callee` that the loop declined, for the lane exit profile.
#[cfg(feature = "profile-lane-exits")]
fn record_declined_frame_call(vm: &Vm, callee: Value) {
    quench_runtime::vm::lane_exits::record_detail(format!(
        "passed frame call declined kind={:?} realm_matches={} name={:?}",
        vm.function_record(callee).map(|record| match record.kind {
            FunctionKind::Native(Native::HostFunction) => vm
                .host_function_name(callee)
                .unwrap_or_default()
                .to_string(),
            FunctionKind::Native(native) => format!("{native:?}"),
            FunctionKind::User(..) => "user".to_string(),
        }),
        vm.function_record(callee)
            .is_some_and(|record| vm.record_realm(record) == vm.realm.globals),
        vm.function_record(callee)
            .and_then(|record| match record.kind {
                FunctionKind::User(program, function) =>
                    vm.programs.residual(program).and_then(|code| {
                        let body = code.function_get(function as usize)?;
                        Some(format!(
                            "{} @{:?} async={} generator={} in_loop={}",
                            body.name
                                .map(|atom| code.atoms[atom as usize].to_string())
                                .unwrap_or_default(),
                            body.source_span.map(|span| span.start),
                            body.is_async,
                            body.is_generator,
                            body.call_plan(code).in_loop
                        ))
                    }),
                _ => None,
            }),
    ));
}

/// The native call `native_call_miss` makes in place (`native_value_in_lane`), completed in its
/// result register or as its caller's return (`native_complete_in_lane`).
#[inline(always)]
pub(super) fn native_call_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    native: Native,
) -> Resumed {
    // A call that returns its result completes its caller: an activation in the lane, or
    // the frame in the general loop (`frame_return`).
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    // The running function is the same activation or, once the call made activations
    // frames (`lane_call_native`), the frame it became.
    if returns && !returning_call_admitted(cx) {
        return Resumed::Exit(exit(ip));
    }
    // A generator's `next` resumes it as an activation, which makes no frame of the caller's
    // (one-frame-one-call.md, frame switches).
    if let Some((registers, start)) =
        generator_windows::resume_called_generator(cx, r, ip, i, native)
    {
        return Resumed::At(registers, start, Carried::script(cx));
    }
    // SAFETY: the call's window is registers of the running function, which the native
    // call copies before anything can move them.
    let args = unsafe { call_window_in_lane(r, i) };
    let value = native_value_in_lane(cx, ip, i, native, r.get(i.b), r.get(i.c), args);
    native_complete_in_lane(cx, ip, i, value)
}

/// `call_spread_miss` of a callee the site links: the elements of the intact `list`, `length`
/// of them, passed as `passed_linked_call_in_lane` passes values, read in place from a wide
/// backing, decoded from a narrow one. `None` for any other call, which the general spread
/// path makes.
#[inline(always)]
pub(super) fn spread_linked_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    list: Value,
    length: usize,
) -> Option<(Registers, Ip)> {
    let argc = u16::try_from(length).ok()?;
    let elements = unsafe { vm(cx) }.heap_reads().array_elements(list)?;
    let mut decoded = [Value::UNDEFINED; FRAME_CALL_INLINE_ARGUMENTS];
    let (passed, valid) = match elements.wide_values() {
        Some(values) => (values.as_ptr(), argc),
        None => {
            let mut valid = 0;
            for (slot, value) in decoded.iter_mut().zip(elements.iter().take(length)) {
                *slot = value;
                valid += 1;
            }
            (decoded.as_ptr(), valid)
        }
    };
    passed_linked_call_in_lane(cx, r, ip, i, passed, argc, valid)
}

/// A spread call of a callee the site links (`Vm::linked_script_call_entry`, as a plain
/// call's), passed the `argc` values at `passed`, of which the first `valid` may be read: a
/// rest body that keeps nothing as `activate_gathering_in_lane` activates it, else a target
/// keeping nothing (`ScriptCallTarget::forwards`) activated as a plain call is
/// (`push_passed_in_lane`), taking the values as its parameters or dropping those past them.
/// `passed` stays valid until the activation is made: no collection runs inside it. `None`
/// for any other call.
#[inline(always)]
pub(super) fn passed_linked_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    passed: *const Value,
    argc: u16,
    valid: u16,
) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    if constructing_in_lane(vm, callee) {
        return None;
    }
    // SAFETY: as `Vm::script_call_entry`: read in place, not copied (64 bytes a call), since
    // nothing before the activation is made resolves a target or collects; the gathering
    // activation copies it before it allocates the rest array (`activate_gathering_in_lane`).
    let target = vm
        .linked_script_call_entry(callee, &i.call_link)
        .map(|target| unsafe { &*target })?;
    if target.entry == CallEntry::Gathers && target.forms & TARGET_GATHERS_KEEPING == 0 {
        if !admits_activation_in_lane(&target) || valid < argc {
            return None;
        }
        // Refused here, not by the activation: without room it makes the lane's activations
        // frames (`script_call_frame_in_lane`), after which the caller may not go on in the lane.
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        let room = usize::from(target.room)
            + if target.forms & TARGET_REST_VIEW != 0 {
                usize::from(argc)
            } else {
                0
            };
        if (returns && !returning_call_admitted(cx))
            || vm.with_scope_entered
            || !quench_runtime::staged::call_keeping::concrete_admits_keeping(
                vm.lane_stack.activation_count(),
                vm.lane_stack.activation_limit.get(),
                vm.lane_stack.values.room(),
                room,
            )
        {
            return None;
        }
        let this = call_this_in_lane(vm, &target, r.get(i.c))?;
        return activate_gathering_in_lane(cx, r, ip, &target, passed, argc, this).ok();
    }
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if !admits_activation_in_lane(&target)
        || target.forwards()
        || (argc > target.params && !target.drops_extra_arguments())
        || (returns && !returning_call_admitted(cx))
        || vm.with_scope_entered
        || !activation_room_in_lane(vm, &target)
    {
        return None;
    }
    let this = call_this_in_lane(vm, &target, r.get(i.c))?;
    let argc = argc.min(target.params);
    if valid < argc {
        return None;
    }
    Some(push_passed_in_lane::<true, false>(
        cx, r, ip, &target, passed, argc, this, false,
    ))
}
