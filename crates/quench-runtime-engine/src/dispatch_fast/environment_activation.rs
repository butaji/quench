//! dispatch_fast: environment activation.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::call_environment as environment_row;

/// `activate_in_lane` of an environment target (`CallEntry::Environment`): its window holds
/// its registers, then its environment, made now as the frame's promotion would make it
/// (each captured slot its parameter's argument or `undefined`, every other slot owned
/// elsewhere), then its frame locals (each parameter its argument, a captured slot owned
/// by the environment, every other local `undefined`), then the values passed. A parameter
/// promoted in place (`EnvironmentWindow::parameter_registers`) starts in its register and
/// leaves its local `undefined`, as a frame's promoted parameter does. The
/// environment is reachable only from the window until the lane leaves, which makes the
/// activation a frame holding it.
#[inline(always)]
pub(super) fn activate_environment_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    (this, constructs): (Value, bool),
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // Another program's callee enters its program and completes across (`Completion::Cross`).
    let cross = target.program() != unsafe { (*cx).program };
    // SAFETY: an environment target's view keeps its window (`ScriptCallTarget::entry`).
    let layout = unsafe { (*target.view).environment_window.unwrap_unchecked() };
    let (kept, argc) = environment_arguments(cx, vm, ip, target, layout.rest, passed)?;
    let arguments = arguments_local(vm, ip, target, layout, passed)?;
    admit_environment_room(vm, ip, target, argc)?;
    let callee_registers =
        enter_environment_window(vm, target, layout, (kept, argc), this, arguments);
    let base = push_environment_activation(
        cx,
        vm,
        r,
        ip,
        target,
        (argc, constructs, cross),
        callee_registers,
    );
    Ok((callee_registers, base))
}

/// The values an environment activation binds and their count, or the decline `activate_environment_in_lane`
/// takes where the general path must run the call (a `return` the lane cannot finish, a scope entered).
fn environment_arguments<'a>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    target: &ScriptCallTarget,
    rest: bool,
    passed: &'a [Value],
) -> Result<(&'a [Value], u16), Ip> {
    let Ok(argc) = u16::try_from(passed.len()) else {
        return Err(exit(ip));
    };
    // SAFETY: `ip` is a record of the running view.
    let i = unsafe { &*ip };
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if returns && !returning_call_admitted(cx) {
        return Err(exit(ip));
    }
    let extra = extra_arguments_kept(vm, ip, target, argc, rest)?;
    if vm.scope.with_entered {
        return Err(exit(ip));
    }
    Ok(if extra {
        (&passed[..usize::from(target.params)], target.params)
    } else {
        (passed, argc)
    })
}

/// The `arguments` local's binding (`EnvironmentWindow::arguments`): the unmade marker where the window answers from
/// its kept values, else the object made from every value passed (cold, and only for a function that has an
/// `arguments` local). The decline where the object cannot be made leaves the call to the general path.
#[inline(never)]
fn arguments_local(
    vm: &mut Vm,
    ip: Ip,
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    every_passed: &[Value],
) -> Result<Option<(u16, Value)>, Ip> {
    let Some((slot, kept)) = layout.arguments else {
        return Ok(None);
    };
    if kept {
        return Ok(Some((slot, Value::UNMATERIALIZED_ARGUMENTS)));
    }
    let Some(code) = vm.programs.residual(target.program()) else {
        return Err(exit(ip));
    };
    let context = CallContext::user_function(target.function, target.callee);
    // The program store outlives the entry; the record is borrowed only for the object's make.
    let body = std::ptr::from_ref(code.function(target.function as usize));
    // SAFETY: as above.
    let Ok(object) = vm.activation_arguments_object(unsafe { &*body }, context, every_passed)
    else {
        return Err(exit(ip));
    };
    note_allocation(vm);
    Ok(Some((slot, object)))
}

/// Whether a call passing more values than the parameters keeps them past those parameters. A body reading its
/// `arguments` does; elsewhere nothing observes them, and the window keeps only those its parameters bind. Only a
/// call passing more values than the parameters reads the body's plan.
fn extra_arguments_kept(
    vm: &mut Vm,
    ip: Ip,
    target: &ScriptCallTarget,
    argc: u16,
    rest: bool,
) -> Result<bool, Ip> {
    if argc <= target.params || rest {
        return Ok(false);
    }
    let Some(code) = vm.programs.residual(target.program()) else {
        return Err(exit(ip));
    };
    let plan = code.function(target.function as usize).call_plan(code);
    if !plan.reads_passed_arguments && plan.legacy_reflection {
        return Err(exit(ip));
    }
    Ok(!plan.reads_passed_arguments)
}

/// The room the window needs: the target's reserved room and, for a rest body, every value kept past its
/// parameters (the rest array's values).
fn environment_room(target: &ScriptCallTarget, argc: u16) -> usize {
    let extra = usize::from(argc.saturating_sub(target.params));
    usize::from(target.room) + extra
}

/// Admits the room the window of `target` needs for `argc` values (`environment_room`), or declines the call at
/// `ip` where either stack lacks it.
#[inline(always)]
fn admit_environment_room(vm: &Vm, ip: Ip, target: &ScriptCallTarget, argc: u16) -> Result<(), Ip> {
    let needed = environment_room(target, argc);
    if environment_room_admitted(vm, needed) {
        return Ok(());
    }
    Err(script_call_frame_in_lane(ip, needed))
}

/// Whether both stacks have the room `needed` names (`call_environment::admit_environment`).
fn environment_room_admitted(vm: &Vm, needed: usize) -> bool {
    environment_row::concrete_admit_environment(
        vm.lane_stack.activation_count() as u64,
        vm.lane_stack.activation_limit.get() as u64,
        vm.lane_stack.values.room() as u64,
        needed as u64,
    )
}

/// Lays the environment window over the callee's registers (`call_environment::enter_environment`), the rest
/// array gathered before it is laid out. Returns the callee's registers, past the window.
fn enter_environment_window(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    (passed, argc): (&[Value], u16),
    this: Value,
    arguments: Option<(u16, Value)>,
) -> Registers {
    let passed = gathered_window_arguments(vm, target, layout, passed, argc);
    let shape = environment_shape(target, layout);
    let held = shape.held();
    debug_assert!(fill_room::<SCRIPT_FILL_BLOCK>(held) <= usize::from(target.room));
    note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    let stack: &mut LaneStack = &mut vm.lane_stack;
    // SAFETY: capacity holds the window (`ScriptCallTarget::room`); each slot is written
    // before the length covers it, and no activation's window moves.
    unsafe {
        let registers = stack.values.top();
        environment_row::enter_environment(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            registers.expose_provenance() as u64,
            shape,
            passed,
            environment_row::WindowContext {
                this: this.to_bits(),
                env: target.env.to_bits(),
                capture: target.capture.expose_provenance() as u64,
            },
        );
        if let Some(arguments) = arguments {
            write_arguments_local(registers, target, arguments);
        }
        stack
            .values
            .set_top(registers.add(held + usize::from(argc) + lane_values::CONTEXT));
        Registers(registers)
    }
}

/// Writes the `arguments` local, the marker or the object made before the window, past the `undefined` locals.
///
/// # Safety
/// `registers` is the window of `target` (`ScriptCallTarget::room`), its locals' slots live.
unsafe fn write_arguments_local(
    registers: *mut Value,
    target: &ScriptCallTarget,
    (slot, value): (u16, Value),
) {
    unsafe {
        registers
            .add(usize::from(target.registers) + usize::from(WINDOW_LOCALS) + usize::from(slot))
            .write(value);
    }
}

/// The rest parameter's array, gathered from the values past the other parameters. A plain branch: `bool::then`
/// with this closure stayed an out-of-line call on every activation.
fn rest_array(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    rest: bool,
    passed: &[Value],
) -> Option<Value> {
    if rest {
        let fixed = usize::from(target.params) - 1;
        Some(vm.rest_parameter_array(passed.get(fixed..).unwrap_or_default()))
    } else {
        None
    }
}

/// The shape of the window (`EnvironmentWindow` over the target's registers and live entries). Its layout
/// constants are checked against the row's.
fn environment_shape(
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
) -> environment_row::EnvironmentShape {
    const _: () = assert!(
        environment_row::ENTRY_ENVIRONMENT == WINDOW_ENVIRONMENT
            && environment_row::ENTRY_SLOTS == WINDOW_SLOTS
            && environment_row::ENTRY_CAPTURED == WINDOW_CAPTURED
            && environment_row::ENTRY_STORAGE == WINDOW_STORAGE
            && environment_row::STORAGE_WORDS as usize
                == quench_runtime::tier_surface::IN_PLACE_SLOTS_WORDS
            && environment_row::ENTRY_WORDS == WINDOW_LOCALS
    );
    environment_row::EnvironmentShape {
        registers: target.registers,
        live: target.entry_registers() as u16,
        locals: layout.locals,
        captured: layout.captured,
    }
}

/// The values the window binds, the rest array gathered from those past the parameters first (`rest_array`).
fn gathered_window_arguments(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    passed: &[Value],
    argc: u16,
) -> environment_row::EnvironmentPassed<u64> {
    let gathered = rest_array(vm, target, layout.rest, passed);
    window_arguments(target, layout, passed, argc, gathered)
}

/// The values the window binds: the passed values (the first `in_registers` to registers), the rest array at its
/// parameter's local and the callee at a named function expression's own local.
fn window_arguments(
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    passed: &[Value],
    argc: u16,
    gathered: Option<Value>,
) -> environment_row::EnvironmentPassed<u64> {
    let rest = if let Some(gathered) = gathered {
        Some((target.params - 1, gathered.to_bits()))
    } else {
        None
    };
    let self_binding = if let Some(slot) = layout.self_binding {
        Some((slot, target.callee.to_bits()))
    } else {
        None
    };
    environment_row::EnvironmentPassed {
        arguments: passed.as_ptr().expose_provenance() as u64,
        count: argc,
        bound: argc.min(target.params),
        in_registers: argc.min(layout.parameter_registers),
        rest,
        self_binding,
    }
}

/// The activation record of the environment call at `ip`, over its window: the caller's base and registers `r`
/// return to, and the completion the callee's return makes (across to another program when `cross`).
fn environment_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    (argc, constructs, cross): (u16, bool, bool),
) -> Activation {
    Activation::of_parts(
        target.function,
        ip,
        unsafe { (*cx).base },
        r,
        unsafe { (*cx).program },
        ActivationKind::Script(ScriptActivation {
            callee: target.callee,
            argc,
            completion: Completion::of(constructs, cross, false),
            forwards: false,
            kept: 0,
            environment: true,
            record: std::ptr::null_mut(),
        }),
    )
}

/// Pushes the environment activation over its window at `callee_registers`, keeping the caller's registers and
/// base for its return, and enters the callee's program when it crosses into another. Returns the callee's base.
fn push_environment_activation(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    (argc, constructs, cross): (u16, bool, bool),
    callee_registers: Registers,
) -> Ip {
    let activation = environment_activation(cx, r, ip, target, (argc, constructs, cross));
    // SAFETY: the capacity check above leaves room for the activation.
    unsafe {
        vm.lane_stack
            .push_activation(activation, callee_registers.0)
    };
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = callee_registers;
        (*cx).base = base;
    }
    // The frame context was written with the window (`call_environment::bind_context`).
    if cross {
        enter_program_in_lane(cx, target.program());
    }
    vm.programs
        .record_js_jit_lane_entry(target.program(), target.function);
    base
}
