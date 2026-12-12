//! dispatch_fast: environment activation.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{ActivationCall, EntersCall, EntersWindow};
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

impl ActivationCall<Concrete> for LaneEnvironmentCall<'_> {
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

    fn room(&mut self, _stage: &mut Concrete, argc: u16) -> [(u64, u64); 2] {
        lane_room(unsafe { vm(self.cx) }, environment_room(self.target, argc))
    }

    fn no_room(&mut self, argc: u16) -> Ip {
        script_call_frame_in_lane(self.ip, environment_room(self.target, argc))
    }

    fn entry(&mut self) -> &mut Self {
        self
    }
}

impl EntersCall<Concrete> for LaneEnvironmentCall<'_> {
    type Out = (Registers, Ip);
    type Bound = Option<(u16, Value)>;
    type Window = environment_row::EnvironmentEntry<u64>;

    fn window(&mut self, _stage: &mut Concrete, argc: u16) -> (u64, Self::Window) {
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
                context: environment_row::WindowContext {
                    this: self.this.to_bits(),
                    env: target.env.to_bits(),
                    capture: target.capture.expose_provenance() as u64,
                },
            },
        )
    }

    fn entered(
        &mut self,
        _stage: &mut Concrete,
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
#[inline(always)]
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
#[inline(always)]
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
#[inline(always)]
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
#[inline(always)]
fn environment_room(target: &ScriptCallTarget, argc: u16) -> usize {
    let extra = usize::from(argc.saturating_sub(target.params));
    usize::from(target.room) + extra
}

/// The rest parameter's array, gathered from the values past the other parameters. A plain branch: `bool::then`
/// with this closure stayed an out-of-line call on every activation.
#[inline(always)]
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
#[inline(always)]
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
#[inline(always)]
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
#[inline(always)]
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
#[inline(always)]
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

#[inline(always)]
fn write_tail_environment_window(
    r: Registers,
    target: &ScriptCallTarget,
    layout: EnvironmentWindow,
    shape: environment_row::EnvironmentShape,
    saved: &[Value],
    this: Value,
) {
    let argc = saved.len() as u16;
    let entry = environment_row::EnvironmentEntry {
        shape,
        passed: window_arguments(target, layout, saved, argc, None),
        context: environment_row::WindowContext {
            this: this.to_bits(),
            env: target.env.to_bits(),
            capture: target.capture.expose_provenance() as u64,
        },
    };
    <environment_row::EnvironmentEntry<u64> as EntersWindow<Concrete>>::enter(
        entry,
        &mut Concrete::new(std::ptr::null()),
        r.0.expose_provenance() as u64,
    );
    let held_end = shape.held() + usize::from(argc);
    // SAFETY: `r.0` holds the admitted tail window up to `held_end + lane_values::CONTEXT`.
    unsafe {
        for slot in usize::from(shape.live)..usize::from(shape.registers) {
            r.0.add(slot).write(Value::UNDEFINED);
        }
        for slot in held_end..held_end + lane_values::CONTEXT {
            r.0.add(slot).write(Value::UNDEFINED);
        }
    }
}

#[inline(always)]
fn finish_tail_environment_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    caller: TailCaller,
    target: &ScriptCallTarget,
    kept_argc: u16,
    new_top: *mut Value,
    this: Value,
) -> (Registers, Ip) {
    // SAFETY: `new_top` fits within `lane_stack.values` and holds the laid-out window.
    unsafe { vm.lane_stack.values.set_top(new_top) };
    commit_tail_header(cx, vm, r, caller, target, kept_argc, true);
    // SAFETY: `target.view` is a live lane view and `r` is the updated current window.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = r;
        (*cx).base = base;
    }
    note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    (r, unsafe { (*target.view).start() })
}

/// Replaces the running plain header in place for an in-lane proper tail call to an environment target.
#[inline]
pub(in crate::dispatch_fast) fn tail_call_environment_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: &[Value],
    this: Value,
) -> Option<(Registers, Ip)> {
    let caller = replaceable_tail_caller(cx, vm, r)?;
    // SAFETY: `target.view` is kept alive by the program store for this lane run.
    let layout = unsafe { (*target.view).environment_window }?;
    if layout.rest || layout.arguments.is_some() {
        return None;
    }
    let argc = u16::try_from(passed.len()).ok()?;
    let drop_extra = extra_arguments_kept(vm, ip, target, argc, false).ok()?;
    let kept_argc = if drop_extra { target.params } else { argc };
    if kept_argc > TAIL_CALL_MAX_ARGS {
        return None;
    }
    let shape = environment_shape(target, layout);
    let new_top = tail_window_top(vm, r, shape.held() + usize::from(kept_argc) + lane_values::CONTEXT)?;
    let mut saved = [Value::UNDEFINED; TAIL_CALL_MAX_ARGS as usize];
    let kept = &mut saved[..usize::from(kept_argc)];
    kept.copy_from_slice(&passed[..usize::from(kept_argc)]);
    write_tail_environment_window(r, target, layout, shape, kept, this);
    Some(finish_tail_environment_in_lane(cx, vm, r, caller, target, kept_argc, new_top, this))
}
