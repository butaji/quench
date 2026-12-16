//! Planned constructions: a receiver allocated from its construct plan, its fields the arguments
//! the plan's parameters name, defaulted and computed as the plan's stores make them.
use super::*;

/// `initialize_fields_in_lane` while `callee`'s plan holds: the finished receiver, its fields
/// the arguments the plan's parameters name. A plan holds while its callee's layout and
/// `prototype` do: the receiver's template is derived from those alone, and the epoch keeps
/// the adds it planned free of setters. Apart from the planning, whose frame is larger.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn planned_construction_in_lane(
    vm: &mut Vm,
    callee: Value,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    planned_construction(vm, callee, construct_argument_in_lane(r, i))
}

/// `planned_construction_in_lane` of a plan of passed fields that fit the inline slots, where it
/// calls nothing out of line (`Heap::alloc_planned_inline_quick`); `None`, before any effect,
/// for anything else, which `planned_construction_in_lane` makes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn planned_inline_quick_in_lane(
    vm: &mut Vm,
    callee: Value,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    planned_inline_quick(vm, callee, construct_argument_in_lane(r, i))
}

/// `planned_inline_quick_in_lane` from the parameters' values `argument` gives: any construction
/// site's quick case, a lane record's or a lane body's (`body_calls::constructed_in_place`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn planned_inline_quick(
    vm: &mut Vm,
    callee: Value,
    argument: impl Fn(u16) -> Value,
) -> Option<Value> {
    let index = holding_construct_plan_index(vm, callee)?;
    let plan = &vm.lane_stack.construct_plans[index];
    let len = usize::from(plan.fields);
    if plan.kind != ConstructPlanKind::Passed || len > INLINE_PROPERTY_COUNT {
        return None;
    }
    const _: () = assert!(
        INLINE_PROPERTY_COUNT == 2,
        "the inline slots are filled one by one"
    );
    let mut inline = [Value::UNDEFINED; INLINE_PROPERTY_COUNT];
    if len > 0 {
        inline[0] = plan.passed_value(0, &argument);
    }
    if len > 1 {
        inline[1] = plan.passed_value(1, &argument);
    }
    let header = plan.header;
    vm.allocate_planned_inline_quick(header, inline, len)
}

/// `planned_construction_in_lane` from the parameters' values `argument` gives.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn planned_construction(
    vm: &mut Vm,
    callee: Value,
    argument: impl Fn(u16) -> Value,
) -> Option<Value> {
    let index = holding_construct_plan_index(vm, callee)?;
    // The plan in place: the allocation borrows the heap beside it, not a copy.
    let plan = &vm.lane_stack.construct_plans[index];
    if plan.kind != ConstructPlanKind::Passed {
        return defaulted_construction_in_lane(vm, index, argument);
    }
    let len = usize::from(plan.fields);
    if len <= INLINE_PROPERTY_COUNT {
        // Fields that fit the inline slots are those slots: no values array gathered first.
        const _: () = assert!(
            INLINE_PROPERTY_COUNT == 2,
            "the inline slots are filled one by one"
        );
        let mut inline = [Value::UNDEFINED; INLINE_PROPERTY_COUNT];
        if len > 0 {
            inline[0] = plan.passed_value(0, &argument);
        }
        if len > 1 {
            inline[1] = plan.passed_value(1, &argument);
        }
        return Some(vm.allocate_planned_inline(plan.header, plan.prototype, inline, len));
    }
    Some(vm.allocate_planned_object(
        plan.header,
        plan.prototype,
        &quench_runtime::vm::tier_queries::planned_fields::<CONSTRUCT_PLAN_FIELDS>(len, |index| {
            plan.passed_value(index, &argument)
        }),
        len,
    ))
}

/// `planned_construction_in_lane` under the plan at `index` with defaulted fields, whose values
/// it computes first; `None` for a forwarding constructor's plan, which holds only with its
/// forwarding (`forwarded_fields_in_lane`). Out of line, so plans of plain fields keep their
/// code.
#[inline(never)]
fn defaulted_construction_in_lane(
    vm: &mut Vm,
    index: usize,
    argument: impl Fn(u16) -> Value,
) -> Option<Value> {
    let plan = &vm.lane_stack.construct_plans[index];
    if plan.kind == ConstructPlanKind::Forwarding {
        return None;
    }
    let mut values = plan.values(vm, argument)?;
    // A nested field holds while its root does; a fresh object's allocation never collects.
    if let Some(nested) = plan.nested {
        if !nested_root_holds(vm, &nested) {
            return None;
        }
        if nested.constructs {
            values[usize::from(nested.field)] =
                nested_construction(vm, nested.constructor, &nested.arguments)?;
        }
    }
    {
        let plan = vm.lane_stack.construct_plans[index];
        Some(plan.allocate_values(vm, &values))
    }
}

/// A construction's parameter `k` as a plain activation sees it: argument `k`, or undefined
/// when not passed.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn construct_argument_in_lane(
    r: Registers,
    i: &LaneInstruction,
) -> impl Fn(u16) -> Value + '_ {
    let argc = ImmediateLayout::argument_count(i.imm());
    move |parameter| {
        if parameter < argc {
            r.get(Register::from_raw(i.c + parameter))
        } else {
            Value::UNDEFINED
        }
    }
}
