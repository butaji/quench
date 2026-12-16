//! The forwarding resolutions of a forwarding constructor: the method its body reads on `this`
//! and its `apply`, resolved under the holding plan.
use quench_rows::SlotIndex;
use super::*;

/// Where a forwarding constructor's reads of `this.<method>` and its `apply`, which gave
/// `function` and `apply`, resolved under `callee`'s plan of no fields while it holds
/// (`ForwardedResolution`): own data properties of the plan's prototype and of the method's
/// prototype, neither shadowed by the receiver template or the method, in shapes that fix
/// their slots. `None` records nothing.
pub(super) fn forwarded_resolution(
    vm: &Vm,
    callee: Value,
    method: quench_runtime::bytecode::ForwardedThisMethod,
    function: Value,
    apply: Value,
) -> Option<ForwardedResolution> {
    let plan = holding_construct_plan(vm, callee).filter(|plan| plan.fields == 0)?;
    if vm.shape_slot(plan.shape, method.method.0).is_some() {
        return None;
    }
    let prototype = vm.heap_reads().object_record(plan.prototype)?;
    let (method_slot, found) = data_slot(vm, prototype, method.method.0)?;
    let FunctionRecord { object, .. } = vm.function_record(function)?;
    if found != function || vm.shape_slot(object.shape(), method.apply.0).is_some() {
        return None;
    }
    let apply_holder = object.proto();
    let (apply_slot, found) = data_slot(vm, vm.heap_reads().object(apply_holder)?, method.apply.0)?;
    (found == apply
        && own_data_at(
            vm,
            plan.prototype,
            method.method.0,
            method_slot,
        )
        && own_data_at(vm, apply_holder, method.apply.0, apply_slot))
    .then_some(ForwardedResolution {
        method: function,
        apply_holder,
        initializer: None,
    })
}

/// Whether `owner` has the own data property `atom` in the shape slot `slot`, not an accessor.
fn own_data_at(vm: &Vm, owner: Value, atom: quench_runtime::bytecode::Atom, slot: SlotIndex) -> bool {
    let key = quench_runtime::vm::PropertyKey::string(atom);
    vm.property_attributes(owner, key)
        .is_some_and(|attributes| !attributes.accessor)
        && vm
            .object_data(owner)
            .is_some_and(|object| vm.shape_slot(object.shape(), atom) == Some(slot))
}

/// The data slot of `owner`'s property `atom` in its non-dictionary shape, with the value it holds.
fn data_slot(
    vm: &Vm,
    owner: &quench_runtime::tier_surface::Object,
    atom: quench_runtime::bytecode::Atom,
) -> Option<(SlotIndex, Value)> {
    let shape = owner.shape();
    if vm.shape_is_dictionary(shape) {
        return None;
    }
    let slot = vm.shape_slot(shape, atom)?;
    // SAFETY: the slot exists in the non-dictionary shape that names it.
    let value = unsafe { vm.heap_reads().property_get_shaped(owner, slot.index()) }?;
    (!value.is_deleted()).then_some((slot, value))
}

/// The method a forwarding constructor's construction activates, from `callee`'s plan's
/// recorded resolution (`resolved_forwarded_method`) as a frameless target, under `plan`,
/// `callee`'s holding plan. `None` resolves afresh (`forwarded_construction_in_lane`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn resolved_forwarding_in_lane(
    cx: *mut LaneContext,
    callee: Value,
    plan: Option<&ConstructPlan>,
) -> Option<ScriptCallTarget> {
    let function = resolved_forwarded_method(callee, plan?)?;
    script_target_in_lane(cx, function)
}

/// The method `callee`'s forwarding reads under `plan`, its holding plan: the recorded
/// resolution's (`ConstructPlan::forwarded`), which the plan's dependency keeps (see
/// `ForwardedResolution`), unless it is `callee`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn resolved_forwarded_method(callee: Value, plan: &ConstructPlan) -> Option<Value> {
    plan.forwarded
        .map(|resolution| resolution.method)
        .filter(|&method| method != callee)
}
