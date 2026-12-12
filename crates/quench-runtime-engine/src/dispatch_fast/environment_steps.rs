//! The opening of an environment slot's dead zone in place (`InitializeTdz` of a slot a frame's
//! environment keeps), which the frame's local row cannot write: the hole defined in the slot, as
//! `Vm::initialize_tdz_step` writes it through the slot's owner.
use super::*;

struct EnvSlotOpen(*mut LaneContext);

impl quench_runtime::staged::environment::EnvironmentSlotOpen for EnvSlotOpen {
    #[inline]
    fn with_entered(&self) -> bool {
        // SAFETY: `self.0` is the running lane's context.
        unsafe { vm(self.0) }.scope.with_entered
    }

    #[inline]
    fn open_window(&mut self, slot: u16) -> Option<bool> {
        let cx = self.0;
        // SAFETY: `cx` is the running lane's context.
        (!unsafe { (*cx).registers }.env().is_deleted()).then(|| unsafe {
            lane_frame::window_slot_write(vm(cx), cx, slot, Value::DELETED, true)
        })
    }

    #[inline]
    fn open_uncaptured(&mut self, slot: u16) -> Option<bool> {
        // SAFETY: `self.0` is the running lane's context.
        unsafe { lane_frame::uncaptured_store(self.0, slot, Value::DELETED, true) }
    }

    #[inline]
    fn open_owned(&mut self, slot: u16) -> bool {
        let cx = self.0;
        // SAFETY: `cx` is the running lane's context.
        unsafe { lane_frame::owned_slot_write(vm(cx), cx, slot, Value::DELETED, true) }
    }
}

script_handler! {
    /// The record's slot opened in the running frame's environment (`step_open_environment_slot_of`);
    /// a slot the lane does not reach there takes the general step.
    #[inline(never)]
    pub(crate) fn open_environment_slot_in_lane<>(cx, r, ip, i, view) {
        let slot = quench_runtime::staged::window_slot(i.imm());
        let mut stage = EnvSlotOpen(cx);
        if !quench_runtime::staged::environment::step_open_environment_slot_of(&mut stage, slot) {
            sibling!(cx, general_step_in_lane, r, ip, view)
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}
