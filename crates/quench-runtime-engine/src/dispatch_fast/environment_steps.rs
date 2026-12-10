//! The opening of an environment slot's dead zone in place (`InitializeTdz` of a slot a frame's
//! environment keeps), which the frame's local row cannot write: the hole defined in the slot, as
//! `Vm::initialize_tdz_step` writes it through the slot's owner.
use super::*;

script_handler! {
    /// The record's slot opened in the running frame's environment (`lane_frame::open_environment_slot`);
    /// a slot the lane does not reach there takes the general step.
    #[inline(never)]
    pub(crate) fn open_environment_slot_in_lane<>(cx, r, ip, i, view) {
        let slot = quench_runtime::staged::window_slot(i.imm());
        if !unsafe { lane_frame::open_environment_slot(cx, slot) } {
            sibling!(general_step_in_lane, r, ip, view)
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}
