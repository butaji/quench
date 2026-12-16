//! What a loop site's entries pay back, and how long the interpreter runs it before the model
//! weighs its compile (`compiled::loop_model`).

use crate::ext_traits::*;

use crate::compiled::loop_model;
use quench_rows::cost::{CostKind, Runs, executed_ir};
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
    /// The bytecodes of one iteration, from the header to the backward jump.
    pub(crate) fn span(&self) -> u64 {
        u64::from(self.backedge - self.header + 1)
    }

    /// Weighs a native run that took `backedges` backward jumps against the entry it paid (`LoopTier::weigh_run`).
    pub(crate) fn note_run(&self, backedges: u64) {
        self.declines_in_row.set(0);
        self.note_span_trips(Depth::Stencil, backedges);
        note_executed(self.tiers.priors.costs.ir(CostKind::RegionEntry));
        let mut tier = self.tier.borrow_mut();
        tier.weigh_run(backedges);
        self.settle(&mut tier);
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
    pub(crate) fn note_decline(&self) {
        let before = self.declines_in_row.get();
        let declines = before.saturating_add(1);
        self.declines_in_row.set(declines);
        self.skipped_entries.set(backoff(declines));
        let mut tier = self.tier.borrow_mut();
        tier.weigh_declines(1 + backoff(before));
        self.settle(&mut tier);
    }

    /// Whether this entry passes to the interpreter untried, counting it off the backoff.
    #[inline(always)]
    pub(crate) fn skips_entry(&self) -> bool {
        let skipped = self.skipped_entries.get();
        if skipped == 0 {
            return false;
        }
        self.skipped_entries.set(skipped - 1);
        true
    }

    /// Stops entering native code once the entries cost more than the iterations they ran save.
    /// The check is due only once the entries pass `settle_at`, the count the last check found the
    /// spare covers: iterations only add, so until then every entry is repaid, and a run or decline
    /// that cannot change the decision costs one compare.
    fn settle(&self, tier: &mut super::loop_tier::LoopTier) {
        let entries = tier.entries();
        if entries <= tier.settle_at {
            return;
        }
        // Past the prior's weight in entries, a site whose mean run does not repay its entry
        // (`loop_model::trip_repays_entry`) leaves the loop to the interpreter.
        if entries >= self.tiers.loops.prior_runs
            && tier
                .mean_trip()
                .is_some_and(|trip| !loop_model::trip_repays_entry(self.tiers, self.span(), trip))
        {
            self.entering.set(false);
            return;
        }
        match loop_model::repaid_entries(self.tiers, self.span(), entries, tier.iterations()) {
            Some(spare) => tier.settle_at = entries.saturating_add(spare),
            None => self.entering.set(false),
        }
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
    #[inline(always)]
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
    #[inline(always)]
    pub(crate) fn interprets(&self, frame: Registers) -> bool {
        let (taken, needed) = (self.taken.get(), self.needed.get());
        if taken < needed {
            self.count_warm_jump(taken, frame);
            return true;
        }
        taken == needed && self.decide()
    }

    /// Counts one warm-up backward jump, in a new run of the loop where `frame` is another activation's.
    #[inline(always)]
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
    pub(crate) fn warmup(&self) -> loop_model::Warmup {
        loop_model::Warmup { taken: self.taken.get(), runs: self.runs.get() }
    }

    /// Whether the model found that no compile of this loop ever pays (`Admission::Never`).
    pub(crate) fn never_pays(&self) -> bool {
        self.needed.get() == NEVER
    }

    /// The model's decision at the end of the count: a compile that pays moves `taken` past `needed`; one that
    /// needs more jumps raises `needed` to them and keeps interpreting; one that never pays sets `needed` to `NEVER`.
    #[cold]
    fn decide(&self) -> bool {
        let taken = self.taken.get();
        self.taken.set(taken.saturating_add(1));
        let needed = match loop_model::admission(self.tiers, self.span(), self.warmup()) {
            loop_model::Admission::Admit => return false,
            loop_model::Admission::Wait(needed) => needed,
            loop_model::Admission::Never => NEVER,
        };
        self.needed.set(needed);
        true
    }
}
