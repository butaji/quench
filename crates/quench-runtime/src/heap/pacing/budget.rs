use super::*;

impl PacingState {
    /// The minor collections a survivor needs to become old now: the table's, or the oldest
    /// while promotions were found dying old (`GenerationalPacing::promoted_garbage_aging`).
    pub(in crate::heap) fn promotion_age(&self, pacing: &GenerationalPacing) -> PromotionAge {
        if self.aging.oldest(pacing.ages_from_start) {
            PromotionAge::OLDEST
        } else {
            pacing.promotion_age
        }
    }
}

impl GenerationalPacing {
    /// `young_budget` of a heap whose smoothed young survival is `survival`, and whose live
    /// set has stopped growing when `steady`.
    pub(in crate::heap) fn surviving_young_budget(
        &self,
        live: usize,
        survival: u32,
        steady: bool,
    ) -> usize {
        let budget = self.young_budget(live);
        if steady && survival >= self.surviving_young_from {
            budget.saturating_mul(self.surviving_young_factor)
        } else {
            budget
        }
    }
    /// Whether `growth` bytes of reclaimable programs past the `kept` bytes that stayed at the
    /// last full collection make the next collection full: the old growth ratio of what
    /// stayed, at least `minimum_program_growth`. Programs are memory outside the heap that only
    /// a collection frees, as external buffers are; at the heap's old-growth minimum instead,
    /// Throughput let a `new Function` loop hold 16 MB of program footprint (about 40 MB
    /// resident) between full collections.
    pub(in crate::heap) fn program_growth_reached(&self, kept: usize, growth: usize) -> bool {
        growth >= self.old_growth.of(kept).max(self.minimum_program_growth)
    }
}
