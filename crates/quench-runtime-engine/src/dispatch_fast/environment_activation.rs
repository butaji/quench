//! dispatch_fast: environment activation.
#![allow(unused_imports)]
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{ActivationCall, EntersCall};
use quench_runtime::staged::call_environment as environment_row;

/// The activation of an environment target (`CallEntry::Environment`): its window holds
/// its registers, then its environment, made now as the frame's promotion would make it
/// (each captured slot its parameter's argument or `undefined`, every other slot owned
/// elsewhere), then its frame locals (each parameter its argument, a captured slot owned
/// by the environment, every other local `undefined`), then the values passed. A parameter
/// promoted in place (`EnvironmentWindow::parameter_registers`) starts in its register and
/// leaves its local `undefined`, as a frame's promoted parameter does. The
/// environment is reachable only from the window until the lane leaves, which makes the
/// activation a frame holding it. The call at `ip` of `target` from registers `r` passes
/// `passed` with receiver `this` (`staged::call_activation::step_activation_of`).
pub(super) struct LaneEnvironmentCall<'a> {
    pub(super) cx: *mut LaneContext,
    pub(super) r: Registers,
    pub(super) ip: Ip,
    pub(super) target: &'a ScriptCallTarget,
    pub(super) passed: &'a [Value],
    pub(super) this: Value,
    pub(super) constructs: bool,
}

impl LaneEnvironmentCall<'_> {
    /// The target's window layout: an environment target's view keeps it (`ScriptCallTarget::entry`).
    fn layout(&self) -> EnvironmentWindow {
        // SAFETY: as above.
        unsafe { (*self.target.view).environment_window.unwrap_unchecked() }
    }

    /// Whether the callee runs in another program, completing across (`Completion::Cross`).
    fn crosses(&self) -> bool {
        self.target.program() != unsafe { (*self.cx).program }
    }
}

impl ActivationCall<Concrete<Arenas>> for LaneEnvironmentCall<'_> {
    type Entry = Self;
    type Declined = Ip;

    fn bind(&mut self) -> Result<(u16, Option<(u16, Value)>), Result<(Registers, Ip), Ip>> {
        let vm = unsafe { vm(self.cx) };
        let layout = self.layout();
        let (_, argc) =
            environment_arguments(self.cx, vm, self.ip, self.target, layout.rest, self.passed)
                .map_err(Err)?;
        let arguments =
            arguments_local(vm, self.ip, self.target, layout, self.passed).map_err(Err)?;
        Ok((argc, arguments))
    }

    lane_room_calls!();

    fn entry(&mut self) -> &mut Self {
        self
    }
}

impl LaneActivation for LaneEnvironmentCall<'_> {
    fn cx(&self) -> *mut LaneContext {
        self.cx
    }

    fn call_ip(&self) -> Ip {
        self.ip
    }

    fn room_words(&self, argc: u16) -> usize {
        environment_room(self.target, argc)
    }
}

impl EntersCall<Concrete<Arenas>> for LaneEnvironmentCall<'_> {
    type Out = (Registers, Ip);
    type Bound = Option<(u16, Value)>;
    type Window = environment_row::EnvironmentEntry<u64>;

    fn window(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> (u64, Self::Window) {
        let vm = unsafe { vm(self.cx) };
        let (target, layout) = (self.target, self.layout());
        let kept = &self.passed[..usize::from(argc)];
        let gathered = rest_array(vm, target, layout.rest, kept);
        let shape = environment_shape(target, layout);
        debug_assert!(fill_room::<SCRIPT_FILL_BLOCK>(shape.held()) <= usize::from(target.room));
        let passed = window_arguments(target, layout, kept, argc, gathered);
        note_lane_this(vm, self.this, || unsafe { (*target.view).this_rows });
        let registers = vm.lane_stack.values.top().expose_provenance() as u64;
        (
            registers,
            environment_row::EnvironmentEntry {
                shape,
                passed,
                context: quench_runtime::staged::protocol::WindowContext {
                    this: self.this.to_bits(),
                    env: target.env.to_bits(),
                    capture: target.capture.expose_provenance() as u64,
                },
            },
        )
    }

    fn entered(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        registers: u64,
        (argc, arguments): (u16, Self::Bound),
    ) -> Self::Out {
        let vm = unsafe { vm(self.cx) };
        let target = self.target;
        let held = environment_shape(target, self.layout()).held();
        let registers = std::ptr::with_exposed_provenance_mut::<Value>(registers as usize);
        // SAFETY: capacity holds the window (`ScriptCallTarget::room`), which `window` laid out.
        unsafe {
            // The `arguments` local: the marker or the object made before the window, written past the `undefined` locals.
            if let Some((slot, value)) = arguments {
                registers
                    .add(
                        usize::from(target.registers)
                            + usize::from(WINDOW_LOCALS)
                            + usize::from(slot),
                    )
                    .write(value);
            }
            vm.lane_stack
                .values
                .set_top(registers.add(held + usize::from(argc) + lane_values::CONTEXT));
        }
        let callee_registers = Registers(registers);
        let base = push_environment_activation(
            self.cx,
            vm,
            self.r,
            self.ip,
            target,
            (argc, self.constructs, self.crosses()),
            callee_registers,
        );
        (callee_registers, base)
    }
}

/// The values an environment activation binds and their count, or the decline `activate_environment_in_lane`
/// takes where the general path must run the call (a `return` the lane cannot finish, a scope entered).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn environment_arguments<'a>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    target: &ScriptCallTarget,
    rest: bool,
    passed: &'a [Value],
) -> Result<(&'a [Value], u16), Ip> {
    let Ok(argc) = u16::try_from(passed.len()) else {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    };
    // SAFETY: `ip` is a record of the running view.
    let i = unsafe { &*ip };
    let returns = i.returns_from_frame();
    if returns && !returning_call_admitted(cx) {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    }
    let extra = extra_arguments_kept(vm, ip, target, argc, rest)?;
    Ok(if extra {
        (&passed[..usize::from(target.params)], target.params)
    } else {
        (passed, argc)
    })
}

/// The `arguments` local's binding (`EnvironmentWindow::arguments`): the unmade marker where the window answers from
/// its kept values, else the object made from every value passed (cold, and only for a function that has an
/// `arguments` local). The decline where the object cannot be made leaves the call to the general path.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn arguments_local(
    vm: &mut Vm,
    ip: Ip,
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    every_passed: &[Value],
) -> Result<Option<(u16, Value)>, Ip> {
    match layout.arguments {
        None => Ok(None),
        Some((slot, true)) => Ok(Some((slot, Value::UNMATERIALIZED_ARGUMENTS))),
        Some((slot, false)) => arguments_object_local(vm, ip, target, slot, every_passed),
    }
}

/// The `arguments` object `arguments_local` binds at `slot`, made from every value passed.
#[cold]
#[inline(never)]
fn arguments_object_local(
    vm: &mut Vm,
    ip: Ip,
    target: &ScriptCallTarget,
    slot: u16,
    every_passed: &[Value],
) -> Result<Option<(u16, Value)>, Ip> {
    let Some(code) = vm.programs.residual(target.program()) else {
        return Err(exit(context_in_lane(), LaneExit::At((ip) as usize)));
    };
    let context = CallOrigin::user_function(target.function, target.callee);
    // The program store outlives the entry; the record is borrowed only for the object's make.
    let body = std::ptr::from_ref(code.function(target.function as usize));
    // SAFETY: as above.
    let Ok(object) = vm.activation_arguments_object(unsafe { &*body }, context, every_passed)
    else {
        return Err(exit(context_in_lane(), LaneExit::At((ip) as usize)));
    };
    note_allocation(vm);
    Ok(Some((slot, object)))
}

/// Whether a call passing more values than the parameters keeps them past those parameters. A body reading its
/// `arguments` does; elsewhere nothing observes them, and the window keeps only those its parameters bind. Only a
/// call passing more values than the parameters reads the body's plan.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
        return Err(exit(context_in_lane(), LaneExit::At((ip) as usize)));
    };
    let plan = code.function(target.function as usize).call_plan(code);
    if !plan.reads_passed_arguments && plan.legacy_reflection {
        return Err(exit(context_in_lane(), LaneExit::At((ip) as usize)));
    }
    Ok(!plan.reads_passed_arguments)
}

/// The room the window needs: the target's reserved room and, for a rest body, every value kept past its
/// parameters (the rest array's values).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn environment_room(target: &ScriptCallTarget, argc: u16) -> usize {
    let extra = usize::from(argc.saturating_sub(target.params));
    usize::from(target.room) + extra
}

/// The rest parameter's array, gathered from the values past the other parameters. A plain branch: `bool::then`
/// with this closure stayed an out-of-line call on every activation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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

/// The values the window binds: the passed values (the first `in_registers` to registers), the rest array at its
/// parameter's local and the callee at a named function expression's own local.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn window_arguments(
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    passed: &[Value],
    argc: u16,
    gathered: Option<Value>,
) -> environment_row::EnvironmentPassed<u64> {
    let rest = gathered.map(|gathered| (target.params - 1, gathered.to_bits()));
    let self_binding = layout
        .self_binding
        .map(|slot| (slot, target.callee.to_bits()));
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
/// base for its return, and enters the callee's program when it crosses into another. Returns the callee's entry (`start()`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    // The frame context was written with the window (`protocol::write_context`).
    if cross {
        enter_program_in_lane(cx, target.program());
    }
    vm.programs
        .record_js_jit_lane_entry(target.program(), target.function);
    // SAFETY: `target.view` outlives the lane run and its `start()` points into `records()`.
    unsafe { (*target.view).start() }
}
