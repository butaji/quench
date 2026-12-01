//! The receivers a state keeps as its fields, and the edges they may not reach.

use super::*;

impl Lowering<'_, '_> {
    /// Declines the lowering when a receiver the state keeps as its fields reaches an edge.
    pub(super) fn decline_kept_receivers(&mut self, state: &State, pc: usize) {
        if state
            .virtuals
            .iter()
            .any(|kept| self.is_live(pc, kept.register))
        {
            self.flow.valid = false;
            declined("a kept receiver reaches an edge", pc);
        }
    }
}
