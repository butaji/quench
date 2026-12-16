//! lazy data property: group state.

use super::*;

impl Vm {
    pub(super) fn lazy_group_state(&self, group: Value) -> Phase {
        phase_of(
            self.heap
                .environment_slot(group, GroupSlot::State as usize)
                .unwrap_or(Value::UNDEFINED),
        )
    }

    pub(super) fn set_lazy_group_state(&mut self, group: Value, state: Phase) {
        if let Some(slot) = self
            .heap
            .environment_slot_mut(group, GroupSlot::State as usize)
        {
            *slot = phase_value(state);
        }
    }
}
