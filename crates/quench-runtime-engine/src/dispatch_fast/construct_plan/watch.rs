//! Construct plans' dependency watches: a forwarded resolution's record, and the watch that holds a plan
//! while the objects its proof read keep their values and layouts.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// Records `resolution`, where `callee`'s forwarding read `function`, in plan `index`, which
/// then also holds only while `function` and the holder of its `apply` keep their layouts.
pub(crate) fn record_forwarded_resolution(
    vm: &mut Vm,
    index: usize,
    function: Value,
    resolution: ForwardedResolution,
) {
    vm.lanes.lane_stack.construct_plans[index].forwarded = Some(resolution);
    watch_construct_plan(vm, index, false, &[function, resolution.apply_holder]);
}

/// Makes plan `index` hold only while `objects`, which its proof read besides the callee
/// (the callee's own layout, so its `prototype` and [[Prototype]] among them), keep their
/// values and layouts, and so do the chains above them, which its adds' chain proofs and a
/// forwarding's `apply` read: `renew` starts the plan's dependency, else it adds to it. A
/// write to a slot of any of them (`hold_prototype_values`), or a layout change of any of them
/// or of a prototype above one (`Vm::hold_chain_layouts`), retires it, so a use compares no
/// epoch, layout or shape; a change to a prototype on none of those chains leaves it. The
/// plan never holds where a reader table is full.
pub(crate) fn watch_construct_plan(vm: &mut Vm, index: usize, renew: bool, objects: &[Value]) {
    use quench_runtime::code_dependencies::DependentCode;
    use std::rc::Rc;
    if renew {
        vm.lanes.lane_stack.construct_watches[index] =
            Some(quench_runtime::code_dependencies::new_dependency());
    }
    let Some(watch) = vm.lanes.lane_stack.construct_watches[index].clone() else {
        return;
    };
    let code: Rc<dyn DependentCode> = watch.clone();
    for &object in objects {
        // Marks every link, the object first, so the shape below is the one marked.
        if !vm.hold_chain_layouts(object, &code) {
            watch.retire();
            return;
        }
        let shape = vm
            .heap_reads()
            .object(object)
            .map(|data| data.exact_shape());
        if !shape
            .is_some_and(|shape| quench_runtime::tier_surface::hold_prototype_values(shape, &code))
        {
            watch.retire();
            return;
        }
    }
}
