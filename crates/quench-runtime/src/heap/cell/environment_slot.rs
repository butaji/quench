//! Environment slots: one word per slot, its state and the reads that clear it.

use super::*;

/// One environment slot in one word: a value the environment owns, or the direct owner of
/// this slot index (`Value::shared_environment_slot`), whose slot is always owned.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub(crate) struct EnvironmentSlot(pub(crate) Value);

/// What the code that can still run reads of an environment slot (`EnvironmentRuns::clear_unread`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotUse {
    /// Its value.
    Value,
    /// Only whether it is initialized: a projection, whose reads go through it.
    Initialization,
    /// Nothing.
    Unread,
}

/// What an `EnvironmentSlot` holds.
pub(crate) enum EnvironmentSlotState {
    Owned(Value),
    Shared(Value),
}

impl EnvironmentSlot {
    #[inline]
    pub(crate) fn owned(value: Value) -> Self {
        debug_assert!(value.shared_environment_owner().is_none());
        Self(value)
    }

    #[inline]
    pub(crate) fn shared(owner: Value) -> Self {
        Self(Value::shared_environment_slot(owner))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn state(self) -> EnvironmentSlotState {
        match self.0.shared_environment_owner() {
            Some(owner) => EnvironmentSlotState::Shared(owner),
            None => EnvironmentSlotState::Owned(self.0),
        }
    }

    /// The owned value, for writing in place.
    #[inline]
    pub(crate) fn owned_mut(&mut self) -> Option<&mut Value> {
        self.0
            .shared_environment_owner()
            .is_none()
            .then_some(&mut self.0)
    }
}
