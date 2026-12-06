//! dispatch_fast: keeping activations.
#![allow(unused_imports)]
use super::*;

/// `activate_in_lane` for a target that keeps its passed values, or for values a forwarding
/// activation or frame kept: the activation's registers and the callee's first record, or
/// the record to continue at when the call takes the general path. Out of line, so the
/// common activation keeps its code. Without `MAY_CROSS` its callers route the running
/// program's targets, as every path but a plain call's makes them (`script_target_in_lane`),
/// so it takes that fact as proven.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn activate_keeping_in_lane<const MAY_CROSS: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: ActivationArguments,
    this: Value,
    constructs: bool,
    forwarder: Option<SkippedForwarder>,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // SAFETY: `ip` is a record of the running view.
    let i = unsafe { &*ip };
    // A plain call passed more values than its parameters activates another program's callee
    // here too (`activate_in_lane`).
    let cross = crosses_in_lane::<MAY_CROSS>(cx, target);
    debug_assert!(!(cross && forwarder.is_some()));
    let plan = KeepingPlan::of(target, passed_count(arguments, i), forwarder.is_some());
    let rest = keeping_rest_array(vm, r, arguments, target, &plan);
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    admit_keeping_window(cx, vm, ip, &plan, returns)?;
    let callee_registers = fill_keeping_window(&mut vm.lanes.lane_stack, r, arguments, &plan, rest);
    let completion = keeping_completion(forwarder.is_some(), constructs, cross);
    let activation = keeping_activation(cx, target, ip, r, &plan, completion);
    push_keeping_activation(
        &mut vm.lanes.lane_stack,
        activation,
        callee_registers,
        forwarder,
    );
    let start = enter_keeping_callee(vm, cx, target, this, callee_registers, constructs, cross);
    Ok((callee_registers, start))
}

/// The count of values a call passes: its instruction's argument count for a window, or the kept count.
fn passed_count(arguments: ActivationArguments, i: &LaneInstruction) -> usize {
    match arguments {
        ActivationArguments::Window(_) => usize::from(ImmediateLayout::argument_count(i.imm())),
        ActivationArguments::Kept(_, count) => count,
    }
}

/// The window a keeping activation takes for `argc` values passed to `target`: its registers,
/// then the values it keeps (`KeepingWindow`).
#[derive(Clone, Copy)]
struct KeepingPlan {
    argc: usize,
    window_size: usize,
    shape: quench_runtime::staged::call_keeping::KeepingWindow,
}

impl KeepingPlan {
    fn of(target: &ScriptCallTarget, argc: usize, forwarded: bool) -> Self {
        // A forwarding activation keeps every value passed after its registers, as does one for
        // a skipped forwarding constructor, whose frame passed them on, and one passed more values
        // than it has parameters.
        // A rest body keeps nothing its rest array holds, unless a kept `arguments` or legacy
        // reflection reads them (`TARGET_GATHERS_KEEPING`).
        let gathers = target.entry == CallEntry::Gathers;
        // A rest view keeps them too, as `activate_gathering_in_lane` keeps them: its reads and
        // its frame, once materialized, take the values passed, never a rest array.
        let keeps = forwarded
            || if gathers {
                target.forms & (TARGET_GATHERS_KEEPING | TARGET_REST_VIEW) != 0
            } else {
                target.forwards() || argc > usize::from(target.params)
            };
        let count = usize::from(target.registers);
        Self {
            argc,
            window_size: if keeps { count + argc } else { count },
            shape: quench_runtime::staged::call_keeping::KeepingWindow {
                registers: target.registers,
                params: target.params,
                keeps,
                gathers,
            },
        }
    }
}

/// The rest array a rest body takes, made before its window is: the values past its other
/// parameters, read in place from the caller's window or the kept values. A rest view that
/// keeps the values reads them in place (`LaneFrame::rest_view`), so makes none.
fn keeping_rest_array(
    vm: &mut Vm,
    r: Registers,
    arguments: ActivationArguments,
    target: &ScriptCallTarget,
    plan: &KeepingPlan,
) -> Option<Value> {
    let keeps = plan.shape.keeps;
    (plan.shape.gathers && !(keeps && target.forms & TARGET_REST_VIEW != 0)).then(|| {
        let fixed = usize::from(target.params) - 1;
        let passed: &[Value] = match arguments {
            // SAFETY: the window holds `argc` registers of the caller.
            ActivationArguments::Window(base) => unsafe {
                std::slice::from_raw_parts(r.0.add(usize::from(base)), plan.argc)
            },
            // SAFETY: kept values hold `argc` values.
            ActivationArguments::Kept(values, _) => unsafe {
                std::slice::from_raw_parts(values, plan.argc)
            },
        };
        vm.rest_parameter_array(passed.get(fixed..).unwrap_or_default())
    })
}

/// Whether a keeping call may take the lane: a returning call the lane admits, an argument count the
/// window holds, and room on the lane stack under its activation limit and the guest-call budget
/// (`staged::call_keeping::admit_keeping`). Else it exits to the general path, after growing the stack.
fn admit_keeping_window(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    plan: &KeepingPlan,
    returns: bool,
) -> Result<(), Ip> {
    // A call that returns its callee's completion completes its caller too, which only an
    // activation's return does in the lane. A host permitting proper tail calls
    // sends strict terminal calls to the general dispatch path instead.
    if returns && !returning_call_admitted(cx) {
        return Err(exit(ip));
    }
    if plan.argc > usize::from(u16::MAX) || vm.call_stack.with_scope_entered {
        return Err(exit(ip));
    }
    let needed = fill_room::<ACTIVATION_FILL_BLOCK>(plan.window_size);
    if quench_runtime::staged::call_keeping::concrete_admits_keeping(
        vm.lanes.lane_stack.activation_count(),
        vm.lanes.lane_stack.activation_limit.get(),
        vm.lanes.lane_stack.values.room(),
        needed,
    ) {
        return Ok(());
    }
    Err(script_call_frame_in_lane(ip, needed))
}

/// Fills the window a keeping activation takes on the lane stack: its parameters, its kept values
/// and its rest register, whose `undefined` in a rest view makes its reads take the kept values.
/// Returns the callee's registers.
fn fill_keeping_window(
    stack: &mut LaneStack,
    r: Registers,
    arguments: ActivationArguments,
    plan: &KeepingPlan,
    rest: Option<Value>,
) -> Registers {
    // SAFETY: capacity holds the window; each slot is written before the length covers
    // it, and no activation's window moves. Parameter `k` lives in register `k` of a
    // plain activation (`Vm::place_plain_parameters`). The passed values lie in the caller's
    // window or where they were kept, below the new window or in a frame, outside it.
    unsafe {
        let registers = stack.values.top();
        let passed = match arguments {
            ActivationArguments::Window(base) => r.0.add(usize::from(base)).cast_const(),
            ActivationArguments::Kept(values, _) => values,
        };
        quench_runtime::staged::call_keeping::fill_keeping(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            registers.expose_provenance() as u64,
            passed.expose_provenance() as u64,
            plan.argc as u16,
            plan.shape,
            rest.unwrap_or(Value::UNDEFINED).to_bits(),
        );
        stack
            .values
            .set_top(registers.add(plan.window_size + lane_values::CONTEXT));
        Registers(registers)
    }
}

/// How a keeping call completes in its caller: a forwarder's, else the call's own.
fn keeping_completion(forwarded: bool, constructs: bool, cross: bool) -> Completion {
    if forwarded {
        Completion::Forwarder
    } else {
        Completion::of(constructs, cross, false)
    }
}

/// The activation a keeping call pushes, with the script record its window's shape derives.
fn keeping_activation(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    ip: Ip,
    r: Registers,
    plan: &KeepingPlan,
    completion: Completion,
) -> Activation {
    // An activation keeping nothing passed its parameters alone, which its window holds
    // (a rest body's rest array among them): its materialization reads them there.
    let record = quench_runtime::staged::call_keeping::KeepingRecord::of(plan.shape, plan.argc);
    Activation::of_parts(
        target.function,
        ip,
        unsafe { (*cx).base },
        r,
        unsafe { (*cx).program },
        ActivationKind::Script(ScriptActivation {
            callee: target.callee,
            argc: record.argc,
            completion,
            forwards: record.forwards,
            kept: record.kept,
            environment: false,
            record: std::ptr::null_mut(),
        }),
    )
}

/// Pushes the keeping activation with its window at `callee_registers`, and the forwarder's payload
/// it carries.
fn push_keeping_activation(
    stack: &mut LaneStack,
    activation: Activation,
    callee_registers: Registers,
    forwarder: Option<SkippedForwarder>,
) {
    // SAFETY: the capacity check above leaves room for the activation.
    unsafe { stack.push_activation(activation, callee_registers.0) };
    if let Some(forwarder) = forwarder {
        stack.attach_payload(SidePayload::Forwarder(forwarder));
    }
}

/// Enters the callee a keeping call pushed: its base and registers, its `this` and context, and its
/// program where the call crosses into another one. Returns the record the callee starts at.
fn enter_keeping_callee(
    vm: &mut Vm,
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    this: Value,
    callee_registers: Registers,
    constructs: bool,
    cross: bool,
) -> Ip {
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*target.view).records() };
    unsafe {
        (*cx).registers = callee_registers;
        (*cx).base = base;
    }
    note_lane_this(vm, this, || unsafe { (*target.view).this_rows });
    quench_runtime::staged::call_keeping::enter_context(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        callee_registers.0.expose_provenance() as u64,
        this.to_bits(),
        target.env.to_bits(),
        target.capture.expose_provenance() as u64,
    );
    if cross {
        enter_program_in_lane(cx, target.program());
    }
    vm.program_state
        .programs
        .record_js_jit_lane_entry(target.program(), target.function);
    if constructs {
        base
    } else {
        unsafe { (*target.view).start() }
    }
}

/// A frameless call without room on the lane stack: grow the stack, then take the
/// general path, which pushes a frame. Out of line so the activation path saves no
/// registers.
#[cold]
#[inline(never)]
pub(super) fn script_call_frame_in_lane(ip: Ip, room: usize) -> Ip {
    let cx = context_in_lane();
    let vm = unsafe { vm(cx) };
    let stack = &vm.lanes.lane_stack;
    // The callee's own room, which a function of many registers makes larger than a common
    // window: reserving less would send each of its calls at this depth here again.
    let room = room.max(LANE_SCRIPT_WINDOW);
    let full = stack.full(room);
    vm.materialize_lane_activations(cx);
    vm.lanes.lane_stack.grow(full, room);
    exit(ip)
}

/// A Wasm view's handler for `op` where it differs from a JavaScript view's: a reference call
/// enters Wasm functions and a return completes a Wasm activation; a value row (a capture
/// access, `this`) reads the context a Wasm view lacks.
pub(super) fn wasm_lane_handler(instruction: WideInstruction) -> Option<Option<LaneHandler>> {
    let call = LaneHandler {
        handler: reference_call_handler(),
        produces: false,
    };
    let ret = LaneHandler {
        handler: lane_return_wasm,
        produces: false,
    };
    if matches!(
        instruction.op().staged(),
        Some(quench_runtime::bytecode::Decoder::Value)
    ) {
        // A value row reads the receiver and the captures from the context, which a Wasm view lacks.
        return Some(None);
    }
    let op = instruction.op();
    match op {
        _ if quench_runtime::staged::call_family(op) => Some(Some(call)),
        _ if quench_runtime::staged::return_family(op) => Some(Some(ret)),
        _ => None,
    }
}
