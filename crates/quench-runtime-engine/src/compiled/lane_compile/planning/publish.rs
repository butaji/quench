use super::*;

/// Whether the pending body's watch or a direct callee's method stopped being published, so its plan is stale.
pub(super) fn plan_is_stale(pending: &PendingLaneMethod) -> bool {
    !pending.watch.is_published()
        || pending.plan.direct.iter().any(|callee| {
            callee
                .method
                .as_ref()
                .is_some_and(|method| !method.is_published())
        })
}

/// Subscribes the lowered plan's stable facts to its watch; a refused subscription is refused and fails.
pub(super) fn subscribe_lowered(vm: &mut Vm, pending: &PendingLaneMethod) -> bool {
    let watch = pending.watch.clone();
    let (mut facts, _) = vm.fact_watch();
    facts.hold_roots(&watch, pending.plan.lowered.region.stable.roots.clone());
    let watcher: Rc<dyn quench_runtime::code_dependencies::DependentCode> = watch.clone();
    if !pending.plan.dependencies().subscribe(
        &pending.plan.lowered.region.stable,
        &watcher,
        &mut facts,
    ) {
        refuse(vm, Refusal::Dependencies);
        return false;
    }
    true
}

/// Publishes a finished lane method and notes it installed, or declines where it did not finish.
pub(super) fn publish_finished(
    vm: &mut Vm,
    key: LaneKey,
    method: Option<LaneMethod>,
) -> LaneBodyOutcome {
    method
        .and_then(|method| {
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        })
        .inspect(|published| vm.programs.note_installed_lane(key, published))
        .map_or(LaneBodyOutcome::Declined, LaneBodyOutcome::Published)
}
