//! When a lane body's entries warm it, specialize it again, or price it: the warm-up schedule, the
//! recurrence of a rarely entered function, and the loops whose work a body holds.

use super::super::Tiers;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::tier_policy::{RECURRENT_ENTRIES, RECURRENT_TICKS};

/// Whether the loop at `site` holds its function's work: its native runs' mean trip repays a region's entry on its own
/// (`loop_model::trip_repays_entry`); before any native run, its interpreted iterations reached its region's admission.
/// A short loop (union-find's root walks: a trip or two per call) does not, and its function takes its body.
pub(super) fn holds_work(tiers: &Tiers, site: &quench_runtime::vm::engine_types::LoopSite) -> bool {
    match site.tier.borrow().mean_trip() {
        Some(trip) => crate::compiled::loop_model::trip_repays_entry(tiers, site.span(), trip),
        None => site.needed.get() > 0 && site.taken.get() >= site.needed.get(),
    }
}

#[quench_macros::ext(LaneViewEntryOps)]
impl LaneView {
    /// The entries a compile at its warm-up count `entries` is priced at: those and its retired bodies' runs.
    fn priced_entries(&self, entries: u32) -> u32 {
        entries.saturating_add(self.tier().history.get().runs)
    }

    /// The native runs of the function's loops that run in a region entered from the lane: each
    /// crossed into native code, which the function's own body would run without a crossing.
    pub(crate) fn region_runs(&self) -> u64 {
        self.loops
            .iter()
            .filter(|site| site.runs_region())
            .map(|site| site.tier.borrow().runs())
            .sum()
    }

    /// Whether a closed loop of the function runs in a region that has run natively and still
    /// enters it: its calls pay that region's entry, which the function's own body would not.
    /// A region that never ran (its compile was refused) makes none of the work native.
    pub(crate) fn enters_region(&self) -> bool {
        self.loops
            .iter()
            .any(quench_runtime::vm::engine_types::LoopSite::runs_region)
    }

    /// Whether a function entered rarely, whose loops run no region that enters native code (its
    /// work is already native), has still been entered at least `RECURRENT_ENTRIES` times
    /// over `RECURRENT_TICKS` warming entries of the program: an entry that runs long (a driver whose callees
    /// are hot) costs more than the many cheap entries the warm-up counts, and its callees'
    /// bodies run from the lane until it specializes and inlines them. Read every
    /// `RECURRENT_ENTRIES`th entry. A body the model priced and refused (`body_unpaid`) looks again at its
    /// warm-up's doublings alone: re-priced every 16 entries, a hot recursive callee spent ~1,500 Ir a call on attempts.
    fn recurrent(&self, entries: u32) -> bool {
        let history = self.tier().history.get();
        entries >= RECURRENT_ENTRIES
            && entries % RECURRENT_ENTRIES == 0
            && history.lifetimes == 0
            && !history.unpaid
            && warm_clock().wrapping_sub(self.tier().warm_since.get()) >= RECURRENT_TICKS
            && !self.enters_region()
    }

    /// Whether `entries` is a count at which its function weighs a compile: the warm-up, then
    /// each doubling of it, so a function that has not paid for its compile yet looks again
    /// when it has done twice the work.
    fn attempts_at(&self, entries: u32) -> bool {
        let warmup = self.warmup_entries();
        entries % warmup == 0 && (entries / warmup).is_power_of_two()
    }

    /// Whether `entries`, an attempt's count, is the last the warm-up schedule can name: the
    /// next attempt doubles it past the counter's range, so no later entry looks again.
    fn last_attempt(&self, entries: u32) -> bool {
        let warmup = u64::from(self.warmup_entries().max(1));
        let attempts = u64::from(entries) / warmup;
        attempts >= 1 && u64::from(entries) + warmup * attempts > u64::from(u32::MAX)
    }

    /// Whether its history affords another compile.
    pub(crate) fn affords_compile(&self) -> bool {
        let history = self.tier().history.get();
        history.lifetimes <= self.tiers.lane_body.max_lifetimes
    }

    /// Its tier state and history, for `QUENCH_TRACE=body-leave`.
    pub(crate) fn tier_note(&self) -> String {
        let h = self.tier().history.get();
        // SAFETY: as `lane_body`; read only.
        let state = match unsafe { &*self.tier().tier_lane.get() } {
            LaneBody::Unspecialized { entries, .. } => format!("unspecialized:{entries}"),
            LaneBody::Compiling { .. } => "compiling".into(),
            LaneBody::Specialized { .. } => "specialized".into(),
            LaneBody::Declined => "declined".into(),
            #[allow(unreachable_patterns)]
            _ => "other".into(),
        };
        format!(
            "{state} short={} unpaid={} demanded={} lifetimes={} declined={:?}",
            h.short,
            h.unpaid,
            h.demanded,
            h.lifetimes,
            self.tier().body_stats.declined.get()
        )
    }
}
