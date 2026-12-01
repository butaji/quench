use super::*;
use std::collections::BTreeMap;

/// `unit` if each frame it inlines is admitted: a call target's frame by `inlined_target_admitted_in_lane`,
/// a plain function's frame by its restart recovery and restartable numeric body.
pub(super) fn admit_frames(
    vm: &mut Vm,
    program: &ResidualProgram,
    unit: lane_unit::Unit,
) -> Option<lane_unit::Unit> {
    unit.frames
        .iter()
        .all(|frame| match frame.target.callee {
            CalleeBinding::Identity(callee) | CalleeBinding::Forwarded { callee, .. } => {
                vm.inlined_target_admitted_in_lane(program, callee, frame.target.function)
            }
            CalleeBinding::Function => {
                frame.recovery == lane_unit::CallRecovery::RestartCall
                    && numeric_restartable(program, frame.target.function)
            }
        })
        .then_some(unit)
        .or_else(|| {
            refuse(vm, Refusal::FrameNotAdmitted);
            None
        })
}

/// The entry PC of `unit` for its header `entry`, refusing (`Refusal::NoEntry`) where it has none.
pub(super) fn entry_or_refuse(
    vm: &mut Vm,
    unit: &lane_unit::Unit,
    entry: Option<u32>,
) -> Option<Option<usize>> {
    entry_pc(unit, entry).or_else(|| {
        refuse(vm, Refusal::NoEntry);
        None
    })
}

/// The unit's fields as read once its stores admit their writes: where the admission widens a slot,
/// the fields read the widened slots.
pub(super) fn unit_fields_admitting_stores(
    vm: &mut Vm,
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    left_at: &[usize],
    view: Option<&crate::dispatch_fast::LaneView>,
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    let mut fields = vm.unit_fields_in_lane(program, unit, left_at, view);
    // Admitting the stores' writes once, here, widens what they widen; the fields then read the widened slots.
    if !vm.admit_lane_stores(lane_region::store_domains(&unit.instructions, |site| {
        lane_region::site_loads(&fields, site).map(Vec::as_slice)
    })) {
        fields = vm.unit_fields_in_lane(program, unit, left_at, view);
    }
    fields
}

/// `unit_closed` over the direct call sites `direct_sites` names.
pub(super) fn unit_closed_with(
    unit: &lane_unit::Unit,
    function: u32,
    direct_sites: &BTreeMap<usize, Vec<*const DirectCallee>>,
    targets: &dyn Fn(u32, u32) -> Vec<CallTarget>,
) -> bool {
    unit_closed(unit, function, |pc| direct_sites.contains_key(&pc), targets)
}

/// The direct calls of `unit` (`unit_direct_calls`), if `gate` admits the plan from its unit alone: it
/// decides before the lowering, the most of a plan's cost (`PlanGate`).
pub(super) fn gated_direct_calls(
    vm: &Vm,
    gate: &PlanGate<'_>,
    unit: &lane_unit::Unit,
    fields: &[Option<Vec<NativeFieldLoad>>],
    direct: &[DirectCandidates],
) -> Option<(
    Box<[DirectCallee]>,
    BTreeMap<usize, Vec<*const DirectCallee>>,
)> {
    let (direct, direct_sites) = unit_direct_calls(unit, direct);
    if !gate(vm, unit, &fields, &direct) {
        return None;
    }
    Some((direct, direct_sites))
}
