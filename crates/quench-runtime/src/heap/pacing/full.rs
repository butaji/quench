//! What a full collection measures and what the next collection plans from it.

use super::*;

impl PacingState {
    /// Smooths the resident bytes per allocation weight that the interval since the last full
    /// collection cost, and keeps what this one left.
    fn record_resident(&mut self, outcome: CollectionOutcome) {
        if self.resident_after_full > 0 && outcome.since_previous_full > 0 {
            let growth = outcome
                .resident_at_start
                .saturating_sub(self.resident_after_full);
            let sample = growth.saturating_mul(RESIDENT_SCALE) / outcome.since_previous_full;
            self.resident_per_weight = if self.resident_per_weight == 0 {
                sample
            } else {
                (self.resident_per_weight + sample) >> 1
            };
        }
        self.resident_after_full = outcome.resident_live;
    }
}

/// What a minor collection would have kept: the previous live weight and this cycle's expected
/// survivors.
fn expected_live_weight(state: &PacingState, outcome: CollectionOutcome) -> usize {
    let survivors =
        (outcome.allocated as u64 * u64::from(state.survival) / u64::from(SURVIVAL_SCALE)) as usize;
    outcome.previous_live_weight.saturating_add(survivors)
}

impl GenerationalPacing {
    /// Records what a full collection measured: the resident sample, the promoted garbage
    /// the aging and back-off decisions turn on, and the steady-state flags.
    pub(super) fn record_full_collection(
        &self,
        state: &mut PacingState,
        outcome: CollectionOutcome,
    ) {
        state.record_resident(outcome);
        // A full collection pays when it reclaims old garbage beyond what a minor collection
        // would have kept. Past the survival limit the estimate measures nothing minor
        // collections could keep, and full collections are the only ones (`Regime`), so
        // the cap stays as set.
        let expected = expected_live_weight(state, outcome);
        let reclaimed = expected.saturating_sub(outcome.live_weight);
        let promoted_garbage = self.promoted_garbage_aging.numerator > 0
            && state.promoted_since_full > 0
            && reclaimed >= self.promoted_garbage_aging.of(state.promoted_since_full);
        // A full in the interval after aging turned off measured the young survivors
        // aging had just stopped freeing, not old garbage: it leaves the back-off reset.
        let aging_just_off = state.aging.off_since_no_full(self.aging_interval);
        state.aging.after_full(promoted_garbage);
        state.promotions_die_old = promoted_garbage;
        state.promoted_since_full = 0;
        state.steady = self.steady_after(state.live_after_last_full, outcome.live);
        state.live_after_last_full = outcome.live;
        state.cap_backoff = self.cap_backoff_after(state, reclaimed, expected, aging_just_off);
    }

    /// Whether `live` is no more than the last full collection's `live_after_last_full` grown by
    /// `steady_live_growth`: the live set has stopped growing.
    fn steady_after(&self, live_after_last_full: usize, live: usize) -> bool {
        live_after_last_full != 0
            && live
                <= live_after_last_full
                    .saturating_add(self.steady_live_growth.of(live_after_last_full))
    }

    /// The allocation cap's back-off after a full collection that reclaimed `reclaimed` of
    /// `expected`: unproductive ones double it, up to `maximum_cap_backoff`.
    fn cap_backoff_after(
        &self,
        state: &PacingState,
        reclaimed: usize,
        expected: usize,
        aging_just_off: bool,
    ) -> u32 {
        if state.regime(self) == Regime::FullOnly
            || reclaimed >= self.productive_full.of(expected)
            || aging_just_off
        {
            0
        } else {
            (state.cap_backoff + 1).min(self.maximum_cap_backoff)
        }
    }

    /// Records what a minor collection measured: the promotions it made and the survival
    /// it observed, and whether aging turned off.
    pub(super) fn record_minor_collection(
        &self,
        state: &mut PacingState,
        outcome: CollectionOutcome,
    ) {
        let promoted = outcome
            .live_weight
            .saturating_sub(outcome.previous_live_weight);
        state.promoted_since_full = state.promoted_since_full.saturating_add(promoted);
        let was_aging = matches!(state.aging, Aging::On { .. });
        state.aging.after_minor(outcome.aged, self.aging_interval);
        if was_aging && !matches!(state.aging, Aging::On { .. }) {
            // The back-off measured fulls that found little old garbage because aging
            // freed it young. Survivors now outlive their second minor and are promoted,
            // so the next full is due at the cap the last full's live set sets: Earley-Boyer
            // turning to Boyer's growing term rewrite promoted 37% of each young
            // generation to 280K live weight against the 13K the last full kept.
            state.cap_backoff = 0;
        }
        let survival = (promoted.min(outcome.allocated) as u64 * u64::from(SURVIVAL_SCALE)
            / outcome.allocated as u64) as u32;
        state.survival = (state.survival + survival) >> 1;
    }
    /// The next collection of a heap whose generations are sized to a full collection
    /// only. A probe is a minor collection until the probe interval runs out.
    pub(super) fn full_only_plan(
        &self,
        state: &mut PacingState,
        outcome: CollectionOutcome,
        young: NextCollection,
    ) -> NextCollection {
        if outcome.full {
            state.probe_in = state.probe_in.saturating_sub(1);
        } else {
            state.probe_in = self.probe_interval;
        }
        if outcome.full && state.probe_in == 0 {
            return NextCollection {
                full: false,
                ..young
            };
        }
        // A probe runs inside the interval between full collections; it does not
        // lengthen it.
        let mut interval = self
            .old_sizing
            .headroom(&state.old_generation)
            .of(outcome.live_after_full);
        let resident_eighths = self.old_sizing.resident_headroom_eighths as usize;
        if resident_eighths > 0 && state.resident_per_weight > 0 {
            // Bound the garbage in bytes, not records: the weight a byte budget buys
            // at the bytes per weight the last intervals measured.
            let garbage = state.resident_after_full / EIGHTHS_PER_WHOLE * resident_eighths;
            interval =
                interval.min(garbage.saturating_mul(RESIDENT_SCALE) / state.resident_per_weight);
        }
        NextCollection {
            threshold: interval
                .saturating_sub(outcome.since_full)
                .max(self.minimum_young),
            full: true,
        }
    }
}
