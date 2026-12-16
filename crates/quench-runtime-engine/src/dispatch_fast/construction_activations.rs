//! dispatch_fast: construction activations.
#![allow(unused_imports)]
use super::*;
#[path = "construction_activations/forwarded_fields.rs"]
mod forwarded_fields;
#[path = "construction_activations/forwarded_methods.rs"]
mod forwarded_methods;
pub(super) use forwarded_fields::{forwarded_fields_in_lane, record_forwarded_fields_in_lane};
use forwarded_methods::{forwarded_resolution, resolved_forwarding_in_lane};

/// Whether the lane admits a script construction of the running program (`concrete_admits_construct`).
#[inline]
pub(super) fn script_construct_admitted_in_lane(cx: *mut LaneContext, vm: &Vm) -> bool {
    quench_runtime::staged::call_construct::concrete_admits_construct(
        unsafe { hosts_script_calls_in_lane(cx) },
        unsafe { (*cx).script_constructs },
        vm.call.construct_target.is_some(),
    )
}

/// Whether a construction at `i` may complete in the lane with a receiver its body finished
/// without an activation: into a register, into the activation that returns it, or from the
/// frame's own returning construct where `returning_call_admitted` admits it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn finishes_construction_in_lane(cx: *mut LaneContext, i: &LaneInstruction) -> bool {
    !i.returns_from_frame()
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
    if !script_construct_admitted_in_lane(cx, vm) || !finishes_construction_in_lane(cx, i) {
        return None;
    }
    let this = forwarded_fields_in_lane(vm, r.get(Register::from_raw(i.b)), construct_argument_in_lane(r, i))?;
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    Some(this)
}

/// `script_construct_keeping_miss`'s binding, under `script_construct_miss`'s admission: the
/// callee's keeping activation, its target and any forwarded one held in `slots`, or the receiver its
/// body finished; the record to continue at, or `None` for a construction of any target but a
/// forwarding one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn construct_keeping_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (slot, forwarded): (
        &'a mut Option<ScriptCallTarget>,
        &'a mut Option<ScriptCallTarget>,
    ),
) -> Result<KeepingConstruction<'a>, Option<Ip>> {
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    if !script_construct_admitted_in_lane(cx, vm) {
        return Err(Some(exit(cx, LaneExit::At((ip) as usize))));
    }
    let finishes = finishes_construction_in_lane(cx, i);
    if let Some(this) = plan_finished_in_lane(vm, r, i, callee, finishes) {
        return Ok(KeepingConstruction::Finished(this));
    }
    let target = constructing_forwarder_in_lane(cx, callee, slot).ok_or(None)?;
    let (plan, this) = planned_construction_in_lane(vm, callee).ok_or_else(|| Some(exit(cx, LaneExit::At((ip) as usize))))?;
    constructed_entry_in_lane(
        cx,
        (r, ip),
        i,
        (callee, target, plan),
        this,
        finishes,
        forwarded,
    )
}

/// The receiver a plan holding for `callee` finishes alone, when the construction finishes in the lane:
/// the plan fixes its function, so it answers before its target is resolved.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plan_finished_in_lane(
    vm: &mut Vm,
    r: Registers,
    i: &LaneInstruction,
    callee: Value,
    finishes: bool,
) -> Option<Value> {
    let this = finishes
        .then(|| forwarded_fields_in_lane(vm, callee, construct_argument_in_lane(r, i)))??;
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    Some(this)
}

/// The plan holding for `callee` and the receiver it allocates: one look at the plan serves the
/// receiver and the forwarding, as a plan the receiver's allocation leaves records no resolution yet.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn planned_construction_in_lane(
    vm: &mut Vm,
    callee: Value,
) -> Option<(Option<ConstructPlan>, Value)> {
    let plan = holding_construct_plan(vm, callee);
    let this = planned_receiver_in_lane(vm, callee, plan.as_ref())?;
    note_allocation(vm);
    Some((plan, this))
}

/// The script target `callee` constructs with, held in `slot`, when it constructs and forwards.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn constructing_forwarder_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    slot: &mut Option<ScriptCallTarget>,
) -> Option<&ScriptCallTarget> {
    let target = slot.insert(script_target_in_lane(cx, callee)?);
    (target.constructs() && target.forwards() && !target.derives()).then_some(target)
}

/// The activation of `callee`'s construction with the receiver `this`, from its constructing
/// forwarder `target`: the forwarded method `forwarded_target_in_lane` resolves, held in `slot`, else
/// `target` itself.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn constructed_entry_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (callee, target, plan): (Value, &'a ScriptCallTarget, Option<ConstructPlan>),
    this: Value,
    finishes: bool,
    slot: &'a mut Option<ScriptCallTarget>,
) -> Result<KeepingConstruction<'a>, Option<Ip>> {
    let Some(skipped) = forwarded_target_in_lane(cx, callee, target, this, plan.as_ref()) else {
        let arguments = ActivationArguments::Window(Register::from_raw(i.c));
        let call =
            LaneKeepingCall::new::<false>(cx, (r, ip), target, arguments, (this, true), None);
        return Ok(KeepingConstruction::Activate(call));
    };
    Ok(forwarded_entry_in_lane(
        cx,
        (r, ip),
        i,
        skipped,
        (this, finishes),
        slot,
    ))
}

/// The construction of a forwarding constructor whose forwarded method `forwarded` resolved, held in
/// `slot`: its initializer's adds may finish the receiver alone, else `forwarded` activates in the
/// forwarder's place.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn forwarded_entry_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (forwarded, forwarder): (ScriptCallTarget, SkippedForwarder),
    (this, finishes): (Value, bool),
    slot: &'a mut Option<ScriptCallTarget>,
) -> KeepingConstruction<'a> {
    let vm = unsafe { vm(cx) };
    if finish_forwarded_initializer_in_lane(
        vm,
        cx,
        forwarder.callee,
        &forwarded,
        this,
        finishes,
        construct_argument_in_lane(r, i),
    ) {
        return KeepingConstruction::Finished(this);
    }
    note_construct_site(vm, i, forwarder.callee, &forwarded);
    let arguments = ActivationArguments::Window(Register::from_raw(i.c));
    KeepingConstruction::Activate(LaneKeepingCall::new::<false>(
        cx,
        (r, ip),
        slot.insert(forwarded),
        arguments,
        (this, false),
        Some(forwarder),
    ))
}

/// The method a forwarding constructor's body would call on `this` under `plan` (or read afresh,
/// `forwarded_construction_in_lane`), as the frameless target it activates, with the forwarder that
/// skips the body's own call.
fn forwarded_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    target: &ScriptCallTarget,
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
        None => forwarded_construction_in_lane(cx, *target, method, this)?,
    };
    let forwarder = SkippedForwarder {
        function: target.function,
        callee,
        env: target.env,
        method,
    };
    Some((forwarded, forwarder))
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
        Some(record) if matches!(record.kind(), FunctionKind::Native(Native::FunctionApply))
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

/// `forward_call_miss`'s binding: the callee's target, held in `slot`, the values the running
/// activation or its frame kept, and the receiver; or the record to continue at.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn forward_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    slot: &'a mut Option<ScriptCallTarget>,
) -> Result<(&'a ScriptCallTarget, ActivationArguments, Value), Ip> {
    let window = ImmediateLayout::call_window_base(i.imm());
    if !unsafe { hosts_script_calls_in_lane(cx) }
        || ImmediateLayout::argument_count(i.imm()) != FORWARDED_APPLY_ARGUMENTS
        || r.get(window.offset(1)) != Value::UNMATERIALIZED_ARGUMENTS
    {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    }
    let vm = unsafe { vm(cx) };
    if !matches!(
        vm.function_record(r.get(Register::from_raw(i.b))),
        Some(record) if matches!(record.kind(), FunctionKind::Native(Native::FunctionApply))
    ) {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    }
    let Some(kept) = (unsafe { kept_arguments_in_lane(cx) }) else {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    };
    let Some(target) = script_target_in_lane(cx, r.get(Register::from_raw(i.c))) else {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    };
    let target = slot.insert(target);
    let receiver = r.get(window);
    let Some(this) = call_this_in_lane(vm, target, receiver) else {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    };
    Ok((target, kept, this))
}
