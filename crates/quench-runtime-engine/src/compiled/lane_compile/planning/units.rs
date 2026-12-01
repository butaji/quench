use super::*;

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
