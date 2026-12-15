//! The lane body's compile budget: whether its history affords another compile.

use super::*;

#[quench_macros::ext(LaneViewEntryOps)]
impl LaneView {
    /// Whether its history affords another compile.
    pub(crate) fn affords_compile(&self) -> bool {
        let history = self.tier().history.get();
        history.lifetimes <= self.tiers.lane_body.max_lifetimes
    }
}
