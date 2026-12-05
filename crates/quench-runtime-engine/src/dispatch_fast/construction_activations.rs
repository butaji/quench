//! dispatch_fast: construction activations.
#![allow(unused_imports)]
use super::*;
#[path = "construction_activations/forwarded_fields.rs"]
mod forwarded_fields;
#[path = "construction_activations/forwarded_methods.rs"]
mod forwarded_methods;
pub(super) use forwarded_fields::{forwarded_fields_in_lane, record_forwarded_fields_in_lane};
use forwarded_methods::{forwarded_resolution, resolved_forwarding_in_lane};

/// The plain activation (`push_passed_in_lane`) of a rest body of the running program that keeps
/// nothing (`TARGET_GATHERS_KEEPING` clear), passed the `argc` values at `passed` (its window
/// of `r`, or the elements of the array a spread call passes): the fixed parameters copied as
/// any call's are, and the rest parameter's register the array of the values past them, read
/// in place, or `undefined` for a rest view that keeps the values after its registers.
#[inline(always)]
pub(super) fn activate_gathering_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let vm = unsafe { vm(cx) };
    // SAFETY: `ip` is a record of the running view.
    let returns = unsafe { (*ip).a } & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if (returns && !returning_call_admitted(cx)) || vm.with_scope_entered {
        return Err(exit(ip));
    }
    let view = target.forms & TARGET_REST_VIEW != 0;
    let room = usize::from(target.room) + if view { usize::from(argc) } else { 0 };
    if !quench_runtime::staged::call_keeping::concrete_admits_keeping(
        vm.lane_stack.activation_count(),
        vm.lane_stack.activation_limit.get(),
        vm.lane_stack.values.room(),
        room,
    ) {
        return Err(script_call_frame_in_lane(ip, room));
    }
    if view {
        return Ok(rest_view_activation_in_lane(
            cx, r, ip, target, passed, argc, this,
        ));
    }
    Ok(rest_array_activation_in_lane(
        cx, r, ip, target, passed, argc, this,
    ))
}

/// `activate_gathering_in_lane` of a rest view: every value passed after the registers is kept, as a
/// keeping activation keeps them, and the rest register holds `undefined` (`LaneFrame::rest_view`).
#[inline(never)]
fn rest_view_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> (Registers, Ip) {
    let vm = unsafe { vm(cx) };
    let fixed = target.params - 1;
    let callee_registers = fill_window_in_lane(vm, target, passed, argc.min(fixed));
    callee_registers.set(fixed, Value::UNDEFINED);
    keep_rest_view_values(vm, callee_registers, usize::from(target.registers), passed, argc);
    enter_window_in_lane::<false, false>(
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
    )
}

/// Keeps the `argc` values at `passed` past the `count` registers of the window `callee_registers`
/// (`keep_passed`), and makes them the top of the lane stack.
fn keep_rest_view_values(
    vm: &mut Vm,
    callee_registers: Registers,
    count: usize,
    passed: *const Value,
    argc: u16,
) {
    // SAFETY: the room `activate_gathering_in_lane` checked holds the kept values past the window.
    unsafe {
        quench_runtime::staged::call_keeping::keep_passed(
            &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
            callee_registers.0.add(count).expose_provenance() as u64,
            passed.expose_provenance() as u64,
            argc,
        );
        vm.lane_stack.values.set_top(
            callee_registers
                .0
                .add(count + usize::from(argc) + lane_values::CONTEXT),
        );
    }
}

/// `activate_gathering_in_lane` of a rest array: the rest parameter's register holds the array of the
/// values past the fixed parameters, read in place.
#[inline]
fn rest_array_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
) -> (Registers, Ip) {
    let vm = unsafe { vm(cx) };
    let fixed = target.params - 1;
    // The entry, which callers read in place, is copied before the rest array allocates.
    let target = &{ *target };
    let rest = vm.rest_parameter_array(unsafe {
        std::slice::from_raw_parts(
            passed.add(usize::from(fixed.min(argc))),
            usize::from(argc.saturating_sub(fixed)),
        )
    });
    let callee_registers = fill_window_in_lane(vm, target, passed, argc.min(fixed));
    callee_registers.set(fixed, rest);
    enter_window_in_lane::<false, false>(
        cx,
        r,
        ip,
        target,
        callee_registers,
        argc.min(target.params),
        this,
        false,
        None,
        None,
    )
}

/// Whether a construction at `i` may complete in the lane with a receiver its body finished
/// without an activation: into a register, into the activation that returns it, or from the
/// frame's own returning construct where `returning_call_admitted` admits it, as
/// `lane_script_construct` completes one.
#[inline(always)]
pub(super) fn finishes_construction_in_lane(cx: *mut LaneContext, i: &LaneInstruction) -> bool {
    i.a & quench_runtime::bytecode::RETURN_REGISTER == 0
        || unsafe { vm(cx) }.lane_stack.has_frames()
        || returning_call_admitted(cx)
}

/// The receiver a forwarding constructor's holding plan finishes with its recorded fields
/// (`forwarded_fields_in_lane`), the first case `construct_keeping_activation_in_lane` tries, in a
/// function of its own: inlined there it ran inside that function's frame (six saved
/// registers and 1.3 KB of stack for the activation paths). `None` for any other case, which
/// that function then decides from the start.
#[inline(never)]
pub(super) fn construct_planned_fields_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    if !quench_runtime::staged::call_construct::concrete_admits_construct(
        unsafe { (*cx).script_calls },
        unsafe { (*cx).script_constructs },
        vm.construct_target.is_some(),
    ) || !finishes_construction_in_lane(cx, i)
    {
        return None;
    }
    let this = forwarded_fields_in_lane(vm, r.get(i.b), construct_argument_in_lane(r, i))?;
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    Some(this)
}

/// `script_construct_keeping_miss`'s activation, under `script_construct_miss`'s admission:
/// the callee's registers and first record, or the receiver its body finished; the record
/// to continue at, or `None` for a construction of any target but a forwarding one. Out of
/// line: the call target it passes on lives in its own frame, not the handler's.
#[inline(never)]
pub(super) fn construct_keeping_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<KeepingConstruction, Option<Ip>> {
    let vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    if !quench_runtime::staged::call_construct::concrete_admits_construct(
        unsafe { (*cx).script_calls },
        unsafe { (*cx).script_constructs },
        vm.construct_target.is_some(),
    ) {
        return Err(Some(exit(ip)));
    }
    let finishes = finishes_construction_in_lane(cx, i);
    // A plan holding for `callee` fixes its function, so the plan alone answers before its
    // target is resolved.
    if finishes
        && let Some(this) = forwarded_fields_in_lane(vm, callee, construct_argument_in_lane(r, i))
    {
        // Allocating the receiver can make a collection due.
        note_allocation(vm);
        return Ok(KeepingConstruction::Finished(this));
    }
    let Some(target) = constructing_forwarder_in_lane(cx, callee) else {
        return Err(None);
    };
    // One look at the plan serves the receiver and the forwarding: a plan the receiver's
    // allocation leaves records no resolution yet.
    let plan = holding_construct_plan(vm, callee);
    let Some(this) = planned_receiver_in_lane(vm, callee, plan.as_ref()) else {
        return Err(Some(exit(ip)));
    };
    note_allocation(vm);
    activate_constructed_in_lane(cx, r, ip, i, callee, target, plan, this, finishes)
}

/// The script target `callee` constructs with, when it constructs and forwards: matched rather than
/// filtered, as the combinators moved the target through copies.
fn constructing_forwarder_in_lane(cx: *mut LaneContext, callee: Value) -> Option<ScriptCallTarget> {
    let target = script_target_in_lane(cx, callee)?;
    (target.constructs() && target.forwards()).then_some(target)
}

/// The activation of `callee`'s construction with the receiver `this`, from its constructing
/// forwarder `target`: the forwarded method `forwarded_target_in_lane` resolves, else `target` itself.
fn activate_constructed_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    target: ScriptCallTarget,
    plan: Option<ConstructPlan>,
    this: Value,
    finishes: bool,
) -> Result<KeepingConstruction, Option<Ip>> {
    match forwarded_target_in_lane(cx, callee, target, this, plan.as_ref()) {
        Some((forwarded, forwarder)) => activate_forwarded_construction_in_lane(
            cx, r, ip, i, forwarder, &forwarded, this, finishes,
        ),
        None => activate_keeping_in_lane::<false>(
            cx,
            r,
            ip,
            &target,
            ActivationArguments::Window(i.c),
            this,
            true,
            None,
        )
        .map(|(registers, base)| KeepingConstruction::Activated(registers, base))
        .map_err(Some),
    }
}

/// The method a forwarding constructor's body would call on `this` under `plan` (or read afresh,
/// `forwarded_construction_in_lane`), as the frameless target it activates, with the forwarder that
/// skips the body's own call.
fn forwarded_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    target: ScriptCallTarget,
    this: Value,
    plan: Option<&ConstructPlan>,
) -> Option<(ScriptCallTarget, SkippedForwarder)> {
    let vm = unsafe { vm(cx) };
    let &method = vm
        .lane_stack
        .forwarded_methods
        .get(target.forwarded_method as usize)?;
    let forwarded = match resolved_forwarding_in_lane(cx, callee, plan) {
        Some(forwarded) => forwarded,
        None => forwarded_construction_in_lane(cx, target, method, this)?,
    };
    let forwarder = SkippedForwarder {
        function: target.function,
        callee,
        env: target.env,
        method,
    };
    Some((forwarded, forwarder))
}

/// The activation of a forwarding construction whose forwarded method `forwarded` resolved: its
/// initializer's adds may finish the receiver alone, else `forwarded` activates in the forwarder's place.
fn activate_forwarded_construction_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    forwarder: SkippedForwarder,
    forwarded: &ScriptCallTarget,
    this: Value,
    finishes: bool,
) -> Result<KeepingConstruction, Option<Ip>> {
    let vm = unsafe { vm(cx) };
    let argument = construct_argument_in_lane(r, i);
    if finish_forwarded_initializer_in_lane(
        vm,
        cx,
        forwarder.callee,
        forwarded,
        this,
        finishes,
        argument,
    ) {
        return Ok(KeepingConstruction::Finished(this));
    }
    note_construct_site(vm, i, forwarder.callee, forwarded);
    activate_keeping_in_lane::<false>(
        cx,
        r,
        ip,
        forwarded,
        ActivationArguments::Window(i.c),
        this,
        false,
        Some(forwarder),
    )
    .map(|(registers, base)| KeepingConstruction::Activated(registers, base))
    .map_err(Some)
}

/// Whether the adds of the forwarded initializer `forwarded` finish `this`, the receiver of `callee`'s
/// construction, when the construction finishes in the lane. A method that only initializes `this`
/// from its parameters is the one forwarded; its body completes with `undefined`, as the forwarding
/// body does, so [[Construct]] yields `this`. The fields the adds gave are recorded in `callee`'s plan.
fn finish_forwarded_initializer_in_lane(
    vm: &mut Vm,
    cx: *mut LaneContext,
    callee: Value,
    forwarded: &ScriptCallTarget,
    this: Value,
    finishes: bool,
    argument: impl Fn(u16) -> Value,
) -> bool {
    if !(finishes && forwarded.initializes()) {
        return false;
    }
    // SAFETY: the context's program outlives the lane run, and the forwarded target is one of its
    // functions (`script_target_in_lane`).
    let code = unsafe { &*(*cx).code };
    let Some(fields) = construct_plan::finish_forwarded_in_lane(
        vm,
        code,
        forwarded.env,
        this,
        forwarded.function,
        argument,
    ) else {
        return false;
    };
    if let Some(fields) = fields {
        record_forwarded_fields_in_lane(
            vm,
            callee,
            (forwarded.program(), forwarded.function),
            this,
            &fields,
        );
    }
    true
}

/// The method a forwarding constructor's body (`ScriptCallTarget::forwarded_method`) would
/// call on the receiver `this`, which a construction may activate in its place: the body's
/// two reads, `this.<method>` and its `apply`, as cached hits that run no guest code, the
/// intrinsic `Function.prototype.apply`, and a frameless target. `None` leaves the
/// construction to the constructor's own activation, which makes the reads itself.
#[inline(never)]
pub(super) fn forwarded_construction_in_lane(
    cx: *mut LaneContext,
    constructor: ScriptCallTarget,
    method: quench_runtime::bytecode::ForwardedThisMethod,
    this: Value,
) -> Option<ScriptCallTarget> {
    // SAFETY: the context's program outlives the lane run, and the constructor belongs to it
    // (`Vm::resolve_script_call_target`), so the body's sites index the run's caches.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let function = forwarded_method_read_in_lane(cx, code, this, method)?;
    let apply = forwarded_apply_read_in_lane(cx, code, function, method)?;
    if !matches!(
        vm.function_record(apply),
        Some(FunctionRecord {
            kind: FunctionKind::Native(Native::FunctionApply),
            ..
        })
    ) || function == constructor.callee
    {
        return None;
    }
    let forwarded = script_target_in_lane(cx, function)?;
    if let Some(resolution) = forwarded_resolution(vm, constructor.callee, method, function, apply)
    {
        let index = construct_plan_index(constructor.callee)?;
        record_forwarded_resolution(vm, index, function, resolution);
    }
    Some(forwarded)
}

/// `this.<method>` of a forwarding body, read as the lane's own reads of its site take it: a
/// constructor every class shares reads its method through the site's megamorphic entries. Any
/// other read takes the general cached one, and a read of `name` or `length` prepares its lookup
/// (`Vm::reads_function_info`), which only the general read does.
fn forwarded_method_read_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
    this: Value,
    method: quench_runtime::bytecode::ForwardedThisMethod,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    match (!vm.reads_function_info(method.method.0))
        .then(|| vm.polymorphic_field_hit(code, this, method.method.1))
        .flatten()
    {
        Some(function) => Some(function),
        None => lane_frame::LaneFrame::<ACC_NONE>::cached_read(
            cx,
            code,
            this,
            method.method.0,
            method.method.1,
            0,
        ),
    }
}

/// The `apply` of the forwarded `function`, read as `forwarded_method_read_in_lane` reads its
/// method: `apply` lives on the method's prototype, `Function.prototype`, where the cached holder
/// hit reads it.
fn forwarded_apply_read_in_lane(
    cx: *mut LaneContext,
    code: &ResidualProgram,
    function: Value,
    method: quench_runtime::bytecode::ForwardedThisMethod,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    match (!vm.reads_function_info(method.apply.0))
        .then(|| vm.cell_holder_field_hit(code, function, method.apply.1))
        .flatten()
    {
        Some(apply) => Some(apply),
        None => lane_frame::LaneFrame::<ACC_NONE>::cached_read(
            cx,
            code,
            function,
            method.apply.0,
            method.apply.1,
            0,
        ),
    }
}

/// `forward_call_miss`'s activation: the callee's registers and first record, or the record
/// to continue at. Out of line: the call target it passes on lives in its own frame, not
/// the handler's.
#[inline(never)]
pub(super) fn forward_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Result<(Registers, Ip), Ip> {
    let window = ImmediateLayout::call_window_base(i.imm());
    if !unsafe { (*cx).script_calls }
        || ImmediateLayout::argument_count(i.imm()) != FORWARDED_APPLY_ARGUMENTS
        || r.get(window + 1) != Value::UNMATERIALIZED_ARGUMENTS
    {
        return Err(exit(ip));
    }
    let vm = unsafe { vm(cx) };
    if !matches!(
        vm.function_record(r.get(i.b)),
        Some(FunctionRecord {
            kind: FunctionKind::Native(Native::FunctionApply),
            ..
        })
    ) {
        return Err(exit(ip));
    }
    let Some(kept) = (unsafe { kept_arguments_in_lane(cx) }) else {
        return Err(exit(ip));
    };
    let Some(target) = script_target_in_lane(cx, r.get(i.c)) else {
        return Err(exit(ip));
    };
    let receiver = r.get(window);
    let Some(this) = call_this_in_lane(vm, &target, receiver) else {
        return Err(exit(ip));
    };
    activate_keeping_in_lane::<false>(cx, r, ip, &target, kept, this, false, None)
}
