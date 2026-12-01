use super::*;

// A field's formed layout id (the view's own-field hint) is guarded where the code reads
// it, so a hint that moved since only leaves: the fields compare without it.
pub(super) fn unformed_fields(
    fields: &[Option<Vec<NativeFieldLoad>>],
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    fields
        .iter()
        .map(|loads| {
            loads.as_ref().map(|loads| {
                loads
                    .iter()
                    .map(|load| NativeFieldLoad {
                        formed: None,
                        ..*load
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>()
}

/// The frames of `unit` still capture what the plan's frames captured.
pub(super) fn frame_captures_hold(
    vm: &Vm,
    unit: &lane_unit::Unit,
    captures: &[(usize, usize)],
) -> bool {
    unit.frames
        .iter()
        .map(|frame| {
            frame
                .target
                .identity()
                .map_or((0, 0), |callee| vm.callee_capture_slots(callee))
        })
        .eq(captures.iter().copied())
}

/// No method cache names an atom `lowered` stores in place.
pub(super) fn method_cache_clear(vm: &Vm, lowered: &lane_region::LoweredLane) -> bool {
    lowered
        .region
        .stable
        .atoms
        .iter()
        .all(|atom| !vm.method_cache_atoms.bits().contains(*atom as usize))
}
