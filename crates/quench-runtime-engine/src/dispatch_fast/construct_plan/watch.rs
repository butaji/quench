//! Construct plans' dependency watches: a forwarded resolution's record, and the watch that holds a plan
//! while the objects its proof read keep their values and layouts.
use super::*;

/// Records `resolution`, where `callee`'s forwarding read `function`, in plan `index`, which
/// then also holds only while `function` and the holder of its `apply` keep their layouts.
pub(crate) fn record_forwarded_resolution(
    vm: &mut Vm,
    index: usize,
    function: Value,
    resolution: ForwardedResolution,
) {
    vm.lane_stack.construct_plans[index].forwarded = Some(resolution);
    watch_construct_plan(vm, index, &[function, resolution.apply_holder]);
}

/// Makes plan `index` hold only while `objects`, which its proof read besides the callee
/// (the callee's own layout, so its `prototype` and [[Prototype]] among them), keep their
/// values and layouts, and so do the chains above them, which its adds' chain proofs and a
/// forwarding's `apply` read: each call extends the installed dependency. A
/// write to a slot of any of them (`record_prototype_values`), or a layout change of any of them
/// or of a prototype above one (`Vm::hold_chain_layouts`), retires it, so a use compares no
/// epoch, layout or shape; a change to a prototype on none of those chains leaves it. The
/// plan never holds where a reader table is full.
pub(crate) fn watch_construct_plan(vm: &mut Vm, index: usize, objects: &[Value]) {
    use quench_runtime::code_dependencies::DependentCode;
    use std::rc::Rc;
    let watch = vm.lane_stack.construct_plans.watch(index);
    let code: Rc<dyn DependentCode> = watch.clone();
    for &object in objects {
        // Marks every link, the object first, so the shape below is the one marked.
        if !vm.hold_chain_to_end(object, &watch) {
            watch.retire();
            return;
        }
        let shape = vm
            .heap_reads()
            .object(object)
            .map(|data| data.exact_shape());
        if !shape.is_some_and(|shape| {
            quench_runtime::tier_surface::subscribe_stamps(
                &[quench_runtime::tier_surface::record_prototype_values(shape.raw())],
                &code,
            )
        }) {
            watch.retire();
            return;
        }
    }
}
