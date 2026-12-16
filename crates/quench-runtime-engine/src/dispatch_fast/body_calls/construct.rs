//! A lane body's construction: `new` by the callee's plan, a forwarding constructor's fields, the
//! receiver its target allocates, or the constructor's activation (`construct_activated`).
use super::activation::{activation_form, body_activate_in_lane};
use quench_runtime::staged::call_body::CallActivation;
use super::*;

/// A lane body's `new`, as the lane's own construction does (`script_construct_miss`): the
/// callee's plan, else the receiver its target allocates and, where its body does more
/// than store fields, its activation, whose completion yields its returned object or the
/// receiver. A returned construction takes the plan only. Its results are `body_call_helper`'s.
#[unsafe(export_name = "quench_lane_body_construct_helper")]
pub(crate) unsafe extern "C" fn body_construct_helper(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    let cx = context as usize as *mut LaneContext;
    let mut moved = true;
    let status = crate::dispatch_fast::helper_return::complete(context, call_pc, || {
        native_frames::in_innermost_frame(cx, || unsafe {
            body_construct_in_lane(cx, call_pc, &mut moved)
        })
    });
    // A quick planned construction claims a free record of a block the bases already name and
    // makes no collection due, so it moves no base; anything else may have.
    // SAFETY: `context` is the running lane's.
    if moved {
        unsafe { refresh_body_bases(context) };
    }
    status
}

/// `body_construct_helper` with the context of the running body (`body_call_in_lane`).
///
/// # Safety
/// As `body_call_in_lane`.
unsafe fn body_construct_in_lane(cx: *mut LaneContext, call_pc: u64, moved: &mut bool) -> u64 {
    // SAFETY: the caller's contract.
    match unsafe { BodyCall::at(cx, call_pc) } {
        Some(call) if call.site.constructs() => body_construct(cx, &call, moved),
        _ => miss(unsafe { vm(cx) }, Miss::Form),
    }
}

/// `body_construct_helper` of the decoded `call`, inlined into its one caller so the decoded form is not copied.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn body_construct(cx: *mut LaneContext, call: &BodyCall, moved: &mut bool) -> u64 {
    let vm = unsafe { vm(cx) };
    // A construction's callee is a register: no receiver loads it.
    let Some(callee) = call.callee(vm, Value::UNDEFINED) else {
        return miss(vm, Miss::Callee);
    };
    if let Err(refused) = construct_admitted(cx, vm) {
        return refused;
    }
    // The quick case, as the lane's own record makes it (`planned_construct_miss`): nothing out of
    // line, no base moved where no collection became due.
    if let Some(this) =
        crate::dispatch_fast::construct_plan::planned_inline_quick(vm, callee, call.argument())
    {
        call.registers.set(call.site.result, this);
        if vm.collection_due() {
            note_allocation(vm);
        } else {
            *moved = false;
        }
        return LANE_CALL_COMPLETED;
    }
    // The callee's plan first, the common `new C(...)`, which needs no call target; a returned
    // construction completes by it alone.
    if let Some(this) = constructed_in_place(vm, call, callee) {
        call.registers.set(call.site.result, this);
        return LANE_CALL_COMPLETED;
    }
    // A returning construction takes the plan only: the lane completes it with its callee's result.
    if call.site.returns {
        return miss(vm, Miss::Returning);
    }
    construct_activated(cx, call, callee)
}

/// Whether the lane admits a body's construction: it activates script calls and constructs in
/// place, no construction is open, and no collection is due.
fn construct_admitted(cx: *mut LaneContext, vm: &Vm) -> Result<(), u64> {
    if !quench_runtime::staged::call_construct::concrete_admits_construct_run(
        unsafe { hosts_script_calls_in_lane(cx) },
        unsafe { (*cx).script_constructs },
    ) {
        return Err(miss(vm, Miss::NoScriptHost));
    }
    if !quench_runtime::staged::call_construct::concrete_unpending(
        vm.call.construct_target.is_some(),
    ) {
        return Err(miss(vm, Miss::Busy));
    }
    if vm.collection_due() {
        return Err(miss(vm, Miss::Busy));
    }
    Ok(())
}

/// The receiver `callee`'s plan finishes (`planned_construction`, or a forwarding constructor's
/// fields), else, for `new Array(...)` of the realm's own `Array`, the array the lane's own
/// construction makes (`Vm::intrinsic_array_construction`: `new Array(n)`'s holes, or the
/// values), which calls nothing; an invalid length is a miss, whose RangeError the VM throws.
fn constructed_in_place(vm: &mut Vm, call: &BodyCall, callee: Value) -> Option<Value> {
    let this = planned_construction(vm, callee, call.argument())
        .or_else(|| forwarded_fields_in_lane(vm, callee, call.argument()))
        .or_else(|| {
            if !vm.realm_array_constructor(callee) {
                return None;
            }
            if call.argc() == 0 {
                return Some(vm.hole_array(0));
            }
            // SAFETY: the registers do not move while the values are read; the array is made after.
            let values = unsafe { call.values() };
            let values: smallvec::SmallVec<[Value; 4]> = values.iter().copied().collect();
            vm.intrinsic_array_construction(callee, &values)
        })?;
    note_allocation(vm);
    Some(this)
}

/// A body's construction of `callee` by its constructor's own activation: the receiver its target
/// allocates (or its initializer finishes) and, where its body does more than store fields, the
/// activation.
fn construct_activated(cx: *mut LaneContext, call: &BodyCall, callee: Value) -> u64 {
    let vm = unsafe { vm(cx) };
    let Some(target) = construct_target_in_lane(cx, vm, callee) else {
        return miss(vm, Miss::Callee);
    };
    // A forwarding constructor is built by its forwarded initializer's plan or not at all here.
    if target.forwards() {
        return construct_forwarded(vm, call, callee);
    }
    if !target.constructs() {
        return miss(vm, Miss::ConstructNotConstructor);
    }
    // The activation of the lane's own construction (`script_construct_miss`): a target that
    // keeps or gathers values, or is passed more than it has parameters, by the keeping form.
    let how = match activation_form(&target, call.argc()) {
        None => return miss(vm, Miss::EntryNotActivation),
        Some(how) => how,
    };
    if let Some(missed) = unactivatable_construction(vm, &target, how) {
        return missed;
    }
    // Before the receiver is allocated: a declined constructor's construction is the interpreter's, with no effect here.
    if let Some(missed) = declined_callee_miss(cx, &target) {
        return missed;
    }
    let Some((this, initialized)) = construct_receiver(cx, call, callee, &target) else {
        return miss(vm, Miss::Receiver);
    };
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    if initialized {
        call.registers.set(call.site.result, this);
        return LANE_CALL_COMPLETED;
    }
    body_activate_in_lane(cx, call, &target, this, true, how)
}

/// Why `target` cannot be constructed in the activation form `how`, or `None` where it can.
fn unactivatable_construction(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    how: CallActivation<bool>,
) -> Option<u64> {
    // A derived constructor's `this` is bound by its `super(...)` in its window, which an environment window does not hold.
    if how.environment && target.derives() {
        return Some(miss(vm, Miss::EntryNotActivation));
    }
    if how.plain && !activation_room_in_lane(vm, target) {
        return Some(miss(vm, Miss::NoActivationRoom));
    }
    None
}

/// The receiver of a construction by `target`, with whether its initializer's cached adds finished
/// its fields: the allocation of `callee`'s prototype, or the finished receiver.
fn construct_receiver(
    cx: *mut LaneContext,
    call: &BodyCall,
    callee: Value,
    target: &ScriptCallTarget,
) -> Option<(Value, bool)> {
    let vm = unsafe { vm(cx) };
    // A derived constructor's `this` is uninitialized until its `super(...)` binds it, so it allocates none.
    if target.derives() {
        return Some((Value::DELETED, false));
    }
    if target.initializes() {
        // SAFETY: the context's program outlives the lane run.
        initialize_fields_in_lane(
            vm,
            unsafe { &*(*cx).code },
            callee,
            callee,
            target.function,
            call.argument(),
        )
    } else {
        vm.inline_construct_receiver(callee)
            .map(|this| (this, false))
    }
}

/// The target a lane body's `new` of `callee` activates: its cached entry, else the one the
/// lane's own construction resolves for a function of the running program.
pub(crate) fn construct_target_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee: Value,
) -> Option<ScriptCallTarget> {
    // The resolution itself is the VM's (`resolve_script_call_target`); the target's admission
    // is the program row (`staged::call_body::admits_target_program`).
    // SAFETY: as `Vm::script_call_entry`; the target is copied before anything allocates.
    vm.script_call_entry(callee)
        .map(|entry| unsafe { *entry })
        .or_else(|| {
            // SAFETY: the context's program outlives the lane run.
            vm.resolve_script_call_target(unsafe { &*(*cx).code }, callee)
                .filter(|target| {
                    concrete_admits_target_program(target.program().raw(), vm.active.program.raw())
                })
        })
}

/// A forwarding constructor's fields, built by its forwarded initializer's plan.
fn construct_forwarded(vm: &mut Vm, call: &BodyCall, callee: Value) -> u64 {
    let Some(this) = forwarded_fields_in_lane(vm, callee, call.argument()) else {
        return miss(vm, Miss::NoPlan);
    };
    note_allocation(vm);
    call.registers.set(call.site.result, this);
    LANE_CALL_COMPLETED
}
