//! dispatch_fast: frame calls and construction.
#![allow(unused_imports)]
use super::*;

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
            && vm.call_stack.frames[(*cx).frame()].registers.as_ptr()
                == (*cx).registers.0.cast_const()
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
    let call_pc = unsafe { record_pc(cx, ip) } as usize;
    vm.materialize_lane_activations(cx);
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // active view, which is the running frame's.
    let (code, frame) = unsafe { (&*(*cx).code, (*cx).frame()) };
    vm.call_stack.frames[frame].pc = call_pc + 1;
    vm.call_stack.frames[frame].pc_is_resume = true;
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
        frames: vm.call_stack.frames.len(),
    };
    let outer = vm.lanes.lane_native.replace(site);
    let result = call(vm, code);
    vm.lanes.lane_native = outer;
    // The native's allocations may make a collection due, which the lane's safepoints take.
    note_allocation(vm);
    // A host edge can change the thread's guest-call allowance. Rebind the
    // capacity certificate here, before any lane/native entry consumes it.
    vm.lanes.lane_stack.refresh_activation_limit();
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            vm.lanes.lane_completion.raise(error);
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
    if !unsafe { (*cx).script_calls } || vm.lanes.construct_target.is_some() {
        return None;
    }
    // The values are copied before activations become frames, which moves the registers
    // they may lie in; the frames then root what the construction passes.
    let arguments = quench_runtime::vm::call_arguments::CallArguments::from_slice(args);
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // running function's view.
    let call_pc = unsafe { record_pc(cx, ip) } as usize;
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
    let beside = vm.lanes.lane_stack.has_frames() && vm.constructs_beside_activations(callee);
    if beside {
        vm.lanes.lane_deferred = Some(DeferredLaneCall {
            cx: cx.cast(),
            call_pc,
            frames: vm.call_stack.frames.len(),
        });
    } else {
        vm.materialize_lane_activations(cx);
        let frame = unsafe { (*cx).frame() };
        vm.call_stack.frames[frame].pc = call_pc + 1;
        vm.call_stack.frames[frame].pc_is_resume = true;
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
    let unobserved = beside && vm.lanes.lane_deferred.take().is_some();
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            // The general path raises it from the frames the activations become.
            if unobserved {
                vm.lanes.lane_deferred = Some(DeferredLaneCall {
                    cx: cx.cast(),
                    call_pc,
                    frames: vm.call_stack.frames.len(),
                });
                vm.materialize_deferred_lane();
            }
            vm.lanes.lane_completion.raise(error);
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
    if holding_construct_plan_index(vm, callee).is_some_and(|index| {
        vm.lanes.lane_stack.construct_plans[index].super_parent != Value::UNDEFINED
    }) {
        return None;
    }
    let Some(FunctionRecord {
        kind: FunctionKind::User(program, function),
        ..
    }) = vm.function_record(callee)
    else {
        return None;
    };
    let code = vm.program_state.programs.residual(*program)?;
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
    Some((
        parent,
        body.super_forwarding(&code.atom_state.atoms, &code.constants)?,
    ))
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
    if vm.lanes.construct_target.is_none()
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
fn forwarded_arguments_in_lane(
    r: Registers,
    i: &LaneInstruction,
    forwarded: quench_runtime::bytecode::SuperForwarded,
) -> smallvec::SmallVec<[Value; GATHERED_INLINE_VALUES]> {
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

/// `script_call_keeping_miss`'s activation: the callee's registers and first record, the
/// record to continue at, or `None` for a callee whose target keeps nothing, which the full
/// form calls. Inline in its one handler, which is itself out of line.
#[inline(always)]
pub(super) fn call_keeping_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<(Registers, Ip), Option<Ip>> {
    if !unsafe { (*cx).script_calls } {
        return Err(Some(exit(ip)));
    }
    let vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    // The site's linked entry, as `script_call_environment_miss` reads it, read in place: only
    // an activation that allocates (a rest array) copies it first; any other callee takes the
    // general lookup.
    let linked = if constructing_in_lane(vm, callee) {
        None
    } else {
        // SAFETY: as `Vm::script_call_entry`; nothing before the activation resolves a target.
        vm.linked_script_call_entry(callee, &i.call_link)
            .map(|target| unsafe { &*target })
            .filter(|target| admits_activation_in_lane(target))
    };
    let resolved;
    let target: &ScriptCallTarget = match linked {
        Some(target) => target,
        None => {
            let Some(target) = script_target_in_lane(cx, callee) else {
                return Err(None);
            };
            resolved = target;
            &resolved
        }
    };
    activate_resolved_target_in_lane(vm, cx, r, ip, i, target)
}

/// The activation of a call's resolved `target` (`call_keeping_activation_in_lane`): a target
/// that forwards its window gathers or keeps it, and any other is activated as a plain call's
/// push is, with its rest array allocated from a copy of the target.
#[inline]
fn activate_resolved_target_in_lane(
    vm: &mut Vm,
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
) -> Result<(Registers, Ip), Option<Ip>> {
    if !target.forwards() {
        return Err(None);
    }
    let receiver = r.get(i.c);
    let Some(this) = call_this_in_lane(vm, &target, receiver) else {
        return Err(Some(exit(ip)));
    };
    let window = ImmediateLayout::call_window_base(i.imm());
    if target.entry == CallEntry::Gathers && target.forms & TARGET_GATHERS_KEEPING == 0 {
        return gather_window_in_lane(cx, r, ip, i, target, window, this).map_err(Some);
    }
    if target.entry == CallEntry::Keeps {
        return activate_keeping_window_in_lane::<false>(cx, r, ip, &target, window, this)
            .map_err(Some);
    }
    let arguments = ActivationArguments::Window(window);
    // This activation may allocate its rest array before it reads the target: a copy.
    activate_keeping_in_lane::<false>(cx, r, ip, &{ *target }, arguments, this, false, None)
        .map_err(Some)
}

/// The gathering activation of `target` over the call's window at `window` of `r`, whose
/// `argc` values gather in its frame (`activate_gathering_in_lane`).
#[inline]
fn gather_window_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    window: u16,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    // SAFETY: the call's window of `r` holds its `argc` values.
    let passed = unsafe { r.0.add(usize::from(window)).cast_const() };
    activate_gathering_in_lane(
        cx,
        r,
        ip,
        target,
        passed,
        ImmediateLayout::argument_count(i.imm()),
        this,
    )
}

/// The keeping activation of a target of the running program that keeps the values it was
/// passed (`CallEntry::Keeps`), called with its window at `arguments` of `r`, made as a plain
/// call's push is (`fill_window_in_lane`, `enter_window_in_lane`) with the values kept after its
/// registers, as `activate_keeping_in_lane` keeps them, and the activation marked keeping.
#[inline(always)]
pub(super) fn activate_keeping_window_in_lane<const GENERAL: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: u16,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // SAFETY: `ip` is a record of the running view.
    let i = unsafe { &*ip };
    let argc = ImmediateLayout::argument_count(i.imm());
    let window_size = quench_runtime::staged::call_keeping::keeping_window_words(
        target.registers,
        usize::from(argc),
        true,
    );
    admit_keeping_window_in_lane(vm, cx, ip, i, target, window_size)?;
    let callee_registers = fill_keeping_window_in_lane(vm, r, arguments, target, argc, window_size);
    Ok(enter_window_in_lane::<GENERAL, false>(
        cx,
        r,
        ip,
        target,
        callee_registers,
        argc,
        this,
        false,
        None,
        Some(target.registers),
    ))
}

/// Whether a keeping activation of `target`, whose window is `window_size` words, may start in
/// the lane: its return and scope are admitted and the stack certificate holds its room.
/// Otherwise the call exits to `ip`, or takes the full form.
fn admit_keeping_window_in_lane(
    vm: &Vm,
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    window_size: usize,
) -> Result<(), Ip> {
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if (returns && !returning_call_admitted(cx)) || vm.call_stack.with_scope_entered {
        return Err(exit(ip));
    }
    let room = fill_room::<ACTIVATION_FILL_BLOCK>(window_size).max(usize::from(target.room));
    if !quench_runtime::staged::call_keeping::concrete_admits_keeping(
        vm.lanes.lane_stack.activation_count(),
        vm.lanes.lane_stack.activation_limit.get(),
        vm.lanes.lane_stack.values.room(),
        room,
    ) {
        return Err(script_call_frame_in_lane(ip, room));
    }
    Ok(())
}

/// The callee's registers of a keeping activation: its fill from the call's window at `arguments`
/// (`fill_window_in_lane`), with the `argc` passed values kept after its registers, and the lane's
/// value stack top set past both.
fn fill_keeping_window_in_lane(
    vm: &mut Vm,
    r: Registers,
    arguments: u16,
    target: &ScriptCallTarget,
    argc: u16,
    window_size: usize,
) -> Registers {
    let count = usize::from(target.registers);
    // SAFETY: the call's window of `r` holds its `argc` values; capacity holds the window
    // and the kept values after it, each written before the length covers it. The registers
    // are the admitted fill's (`fill_window_in_lane`), the kept values the keeping row's.
    unsafe {
        let passed = r.0.add(usize::from(arguments)).cast_const();
        let registers = fill_window_in_lane(vm, target, passed, argc.min(target.params));
        quench_runtime::staged::call_keeping::keep_passed(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            registers.0.add(count).expose_provenance() as u64,
            passed.expose_provenance() as u64,
            argc,
        );
        vm.lanes
            .lane_stack
            .values
            .set_top(registers.0.add(window_size + lane_values::CONTEXT));
        registers
    }
}
