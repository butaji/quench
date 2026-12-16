//! Forwarded constructions' plan fields: the receiver a forwarding constructor's holding plan finishes,
//! and the recording of the fields its forwarded initializer stores.
use super::*;

/// The finished receiver of a forwarding constructor's construction under `callee`'s
/// holding plan, when it records the fields its forwarded initializer stores
/// (`record_forwarded_fields_in_lane`) and its forwarding still reads that initializer
/// (`resolved_forwarded_method`): the receiver that initializer's adds would finish, whose
/// body completes with `undefined`, as the forwarding body then does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn forwarded_fields_in_lane(
    vm: &mut Vm,
    callee: Value,
    argument: impl Fn(u16) -> Value,
) -> Option<Value> {
    let index = holding_construct_plan_index(vm, callee)?;
    // The plan in place: the allocation borrows the heap beside it, not a copy.
    let plan = &vm.lane_stack.construct_plans[index];
    plan.forwarded?.initializer?;
    let mut values = [Value::UNDEFINED; CONSTRUCT_PLAN_FIELDS];
    plan.fill_values(vm, &mut values, argument)?;
    // A nested construction's field is a fresh object of its own plan; allocation never collects.
    if let Some(nested) = vm.lane_stack.construct_plans[index].nested {
        if !construct_plan::nested_root_holds(vm, &nested) {
            return None;
        }
        if nested.constructs {
            values[usize::from(nested.field)] =
                construct_plan::nested_construction(vm, nested.constructor, &nested.arguments)?;
        }
    }
    {
        let plan = vm.lane_stack.construct_plans[index];
        Some(plan.allocate_values(vm, &values))
    }
}

/// Records in `callee`'s holding plan of no fields, whose forwarding resolved
/// (`ConstructPlan::forwarded`), the fields `fields` the forwarded `initializer`'s adds gave
/// `this`, which that plan's receiver started as: later constructions allocate the finished
/// object (`forwarded_fields_in_lane`). The adds ran no guest code, so the plan's epoch still
/// holds.
#[inline(never)]
pub(crate) fn record_forwarded_fields_in_lane(
    vm: &mut Vm,
    callee: Value,
    initializer: (ProgramId, u32),
    this: Value,
    fields: &ConstructPlan,
) {
    let Some(index) = holding_construct_plan_index(vm, callee) else {
        return;
    };
    let Some(shape) = vm.object_data(this).map(|object| object.shape()) else {
        return;
    };
    let plan = vm.lane_stack.construct_plans[index];
    let Some(resolution) = plan.forwarded.filter(|_| plan.fields == 0) else {
        return;
    };
    // Preserve the dependency watching the callee and prototype when refining its plan.
    vm.lane_stack.construct_plans[index] = plan.with_recorded(
        vm,
        fields,
        shape,
        ForwardedResolution {
            initializer: Some(initializer),
            ..resolution
        },
    );
    if let Some(nested) = fields.nested {
        watch_construct_plan(vm, index, nested.held());
    }
}
