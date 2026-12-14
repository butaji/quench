//! The values a call passes, as the solve sees them.

use super::super::abstract_frame::Slot;

/// The values a call passes: `listed` in order, then `rest` at every position past them (the
/// elements of an `apply`'s list, `undefined` past a window).
pub(in crate::staged) struct Passed {
    pub(in crate::staged) listed: Vec<Slot>,
    pub(in crate::staged) rest: Slot,
}

impl Passed {
    /// The value at `position`.
    pub(in crate::staged) fn at(&self, position: usize) -> Slot {
        self.listed.get(position).copied().unwrap_or(self.rest)
    }

    /// The first value, and the values past it: what a forwarding native binds as `this`, and
    /// the arguments it passes on.
    #[cold]
    pub(super) fn shifted(&self) -> (Slot, Self) {
        let rest = Self {
            listed: self.listed.iter().skip(1).copied().collect(),
            rest: self.rest,
        };
        (self.at(0), rest)
    }

    /// Every value passed.
    pub(super) fn values(&self) -> impl Iterator<Item = Slot> + '_ {
        self.listed.iter().copied().chain([self.rest])
    }
}
