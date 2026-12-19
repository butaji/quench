//! What a loop site's entries pay back, and how long the interpreter runs it before the model
//! weighs its compile (`compiled::loop_model`).

use crate::ext_traits::*;
use super::LaneContext;

use crate::compiled::loop_model;
use quench_rows::cost::{Runs, Unit, executed_ir};
use quench_rows::depth::Depth;
use quench_runtime::vm::cost_facts::note_executed;

use crate::compiled::tier_policy::MAX_ENTRY_BACKOFF;
use quench_runtime::vm::engine_types::Registers;

/// The `needed` of a site no compile ever pays for: its backward jumps never reach it.
const NEVER: u32 = u32::MAX;
/// The entries passed untried after `declines` declined entries in a row.
fn backoff(declines: u8) -> u32 {
    (1u32 << u32::from(declines).min(MAX_ENTRY_BACKOFF)) - 1
}

#[quench_macros::ext(LoopSiteRunsOps)]
impl super::LoopSite {
    /// Weighs a native run that took `backedges` backward jumps against the entry it paid (`LoopTier::weigh_run`).
    pub(crate) fn note_run(
        &self,
        region: &crate::compiled::LoopRegion,
        crossing: quench_runtime::vm::engine_types::Crossing,
        backedges: u64,
        exit: crate::compiled::LaneExit,
    ) {
        let depth = self.tier.borrow().installed_depth().unwrap_or(Depth::Stencil);
        self.note_span_trips(depth, backedges);
        note_executed(self.tiers.priors.costs.ir(loop_model::crossing_cost(crossing)));
        let early = !exit.resumes_past(region);
        let mut tier = self.tier.borrow_mut();
        tier.weigh_run(backedges, early);
        // A non-completing run before the first backedge paid the crossing but finished
        // no iteration. Keep the run and its exact recovery PC, and space
        // retries like entry misses. A normal short loop completes past the region.
        if backedges == 0 && early {
            tier.weigh_declines(self.defer_retry());
        } else {
            self.declines_in_row.set(0);
        }
        self.settle(region, &mut tier);
    }

    /// Counts the Ir that `trips` trips of this site's span execute at `depth` (`cost_facts`'s executed total).
    fn note_span_trips(&self, depth: Depth, trips: u64) {
        note_executed(executed_ir(&self.tiers.priors.costs, depth, self.span(), Runs::measured(trips)));
    }

    /// Weighs an entry the guards declined: an entry paid for no iteration. The `k`th decline in
    /// a row passes the next `2^k - 1` entries (at most `MAX_ENTRY_BACKOFF`) to the interpreter
    /// untried, so a cause that persists is retried at doubling distances. The entries passed
    /// since the last decline weigh as declined ones too: each took the site's backward jump
    /// and ran no iteration natively, so the site retires where it would retrying every entry.
    pub(crate) fn note_decline(&self, region: &crate::compiled::LoopRegion) {
        let mut tier = self.tier.borrow_mut();
        tier.weigh_declines(1 + self.defer_retry());
        self.settle(region, &mut tier);
    }

    /// Schedule the next attempt and return the intervening skipped entries.
    /// The caller already knows whether this attempt was a run or a decline.
    fn defer_retry(&self) -> u32 {
        let before = self.declines_in_row.get();
        let declines = before.saturating_add(1);
        self.declines_in_row.set(declines);
        self.skipped_entries.set(backoff(declines));
        backoff(before)
    }

    /// Whether this entry passes to the interpreter untried, counting it off the backoff.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn skips_entry(&self) -> bool {
        let skipped = self.skipped_entries.get();
        if skipped == 0 {
            return false;
        }
        self.skipped_entries.set(skipped - 1);
        true
    }

    /// Stops entering native code once its recent runs cost more than the iterations they ran save. The site is
    /// weighed when its entries double (Lindy), past the prior's weight in entries (`prior_runs`), over the runs
    /// since its last weighing: a loop whose runs stop paying (a value outgrew the region's representation, so
    /// every run leaves at once) retires within a doubling, and a paying one costs a compare per run.
    fn settle(&self, region: &crate::compiled::LoopRegion, tier: &mut super::loop_tier::LoopTier) {
        let entries = tier.entries();
        if !tier.pressure.due(entries, self.tiers.loops.prior_runs) {
            return;
        }
        let iterations = tier.iterations();
        let (entries_since, iterations_since) = tier.pressure.window(entries, iterations);
        let early_since = tier.early_exits.saturating_sub(tier.weighed_early);
        tier.weighed_early = tier.early_exits;
        if !self.repays_window(tier, region, entries_since, iterations_since, early_since) {
            self.entering.set(false);
        }
    }

    /// Only reads whose receiver changes need a cache probe on every turn.
    /// Count them at a decision boundary, never on the hot backedge.
    pub(crate) fn repays_window(
        &self,
        tier: &super::loop_tier::LoopTier,
        region: &crate::compiled::LoopRegion,
        entries: u64,
        iterations: u64,
        early_exits: u64,
    ) -> bool {
        let trip = iterations / entries.max(1);
        let mut unit = Unit::region(self.span(), Runs::measured(trip));
        if let Some(code) = tier.code().and_then(|publication| publication.lease()) {
            unit.entry = loop_model::crossing_cost(code.crossing);
        }
        let probes = region.dynamic_field_reads.iter().flatten().count() as u64;
        let depth = tier.installed_depth().unwrap_or(Depth::Stencil);
        loop_model::window_repays_entry_at(
            self.tiers,
            unit,
            probes,
            (Runs::measured(entries), Runs::measured(iterations)),
            Runs::measured(early_exits),
            depth,
        )
    }

    /// Whether a loop enclosing this one is admitted by the region analysis and still enters native code
    /// (`enclosing`): this loop then runs as plain jumps inside it, and does not warm up or enter its own
    /// region, which the enclosing loop's region covers. Once that loop stops entering (it retires, or its
    /// runs cost more than they save) this loop takes its own region again.
    pub(crate) fn inside_admitted_loop(&self) -> bool {
        // An enclosing site that stops entering never enters again (`entering` only falls, and
        // `is_admitted` is fixed at install), so a walk that finds none stays none.
        if !self.enclosed.get() {
            return false;
        }
        let inside = self.enclosing.get().is_some_and(|enclosing| {
            enclosing.iter().any(|outer| {
                // SAFETY: the sites are boxed with the lane view, which outlives the lane run that reads them
                // (`install_loop_sites`), and an enclosing site is another of them.
                let outer = unsafe { &**outer };
                outer.is_admitted() && outer.enters()
            })
        });
        self.enclosed.set(inside);
        inside
    }

    /// Whether the body's dispatch counts this header dispatch down to its plan (`body_wait`),
    /// counting it as an iteration of the loop either way.
    pub(crate) fn body_waits(&self) -> bool {
        self.body_seen.set(self.body_seen.get().saturating_add(1));
        let wait = self.body_wait.get();
        if wait == Runs::ZERO {
            return false;
        }
        self.body_wait.set(wait - Runs::ONE);
        true
    }

    /// The warm-up part of `interprets`, as a loop site's backward jump row takes it in the activation whose
    /// registers are `frame`: true, with the same count `interprets` makes, while the site warms up; false,
    /// changing nothing, once warm, where `interprets` decides.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn warm_backedge(&self, frame: Registers) -> bool {
        let (taken, needed) = (self.taken.get(), self.needed.get());
        if taken >= needed {
            return false;
        }
        self.count_warm_jump(taken, frame);
        true
    }

    /// Whether the interpreter takes this backward jump in the activation whose registers are `frame`: while the
    /// site warms up, and until the model, weighing the compile where the count reaches `needed`, finds it pays.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn interprets(&self, cx: *mut LaneContext, frame: Registers) -> bool {
        let (taken, needed) = (self.taken.get(), self.needed.get());
        let full = quench_runtime::jit_mode::process().allows(Depth::Full);
        if taken < needed && !(full && taken >= 32 && needed != NEVER) {
            self.count_warm_jump(taken, frame);
            return true;
        }
        (taken == needed || (full && taken >= 32 && needed != NEVER)) && self.decide(cx)
    }

    /// Counts one warm-up backward jump, in a new run of the loop where `frame` is another activation's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn count_warm_jump(&self, taken: u32, frame: Registers) {
        self.taken.set(taken + 1);
        let frame = frame.0.addr();
        if self.run_frame.get() != frame {
            self.run_frame.set(frame);
            self.runs.set(self.runs.get().saturating_add(1));
        }
        self.note_span_trips(Depth::Zero, 1);
    }

    /// What the warm-up has seen (`loop_model::Warmup`).
    pub(crate) fn warmup(&self, cx: *mut LaneContext) -> loop_model::Warmup {
        // Quote at most one removable crossing, only at a decision boundary. A
        // syntactic call or an analysis refusal alone is no evidence of a link.
        let linked_call = self.is_admitted()
            && !self.call_boundary_pcs.is_empty()
            // SAFETY: the lane owns the views and VM through this read-only query.
            && unsafe { &*(*cx).views }
                .get(self.function as usize)
                .and_then(quench_runtime::vm::program_store::derived_lane_view)
                .is_some_and(|view| self.call_boundary_pcs.iter().any(|&pc| {
                    super::body_targets_and_rooms::site_has_targets_in_lane(unsafe { &*(*cx).vm }, view, pc)
                }));
        loop_model::Warmup { taken: self.taken.get(), runs: self.runs.get(), linked_call }
    }

    /// Whether the model found that no compile of this loop ever pays (`Admission::Never`).
    pub(crate) fn never_pays(&self) -> bool {
        self.needed.get() == NEVER
    }

    /// The model's decision at the end of the count: a compile that pays moves `taken` past `needed`; one that
    /// needs more jumps raises `needed` to them and keeps interpreting; one that never pays sets `needed` to `NEVER`.
    #[cold]
    fn decide(&self, cx: *mut LaneContext) -> bool {
        let taken = self.taken.get();
        self.taken.set(taken.saturating_add(1));
        if quench_runtime::jit_mode::process().allows(Depth::Full) && taken >= 32 {
            return false;
        }
        let needed = match loop_model::admission(self.tiers, self.span(), self.warmup(cx)) {
            loop_model::Admission::Admit => return false,
            loop_model::Admission::Wait(needed) => needed,
            loop_model::Admission::Never => NEVER,
        };
        self.needed.set(needed);
        true
    }
}
