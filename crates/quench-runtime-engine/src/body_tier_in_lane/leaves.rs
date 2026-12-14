//! How a lane body's runs end: the verdict its leaves reach, and the retirement, promotion and
//! optimization that a completed or leaving run decides.

use super::super::Tiers;
use super::*;
use quench_runtime::vm::tier_policy::{NATIVE_CREDIT_RUNS, PERCENT};

/// What a body whose leaves reached the reoptimization threshold does next: it specializes
/// again, these places generically, until `max_recompiles` bodies have; the last of them has
/// every place any body left at generic, and is permanent. A body never retires to the lane.
fn verdict(
    tiers: &Tiers,
    completed: bool,
    recompiles: u8,
    leaves: LaneLeaves,
    stuck: LaneLeaves,
) -> Option<LaneLeaves> {
    // Leaves only where the predecessors' bodies left, and those places already generic,
    // would plan the same body again: it stays.
    let nothing_new = leaves != LaneLeaves::Scattered
        && stuck != LaneLeaves::Scattered
        && leaves
            .exits()
            .all(|exit| stuck.exits().any(|known| known == exit));
    // A body no run of which completed learns only the places it left at, which its recompile
    // reads generically: a site that had not run when it was compiled (its first leave is new to
    // every body) is such a place. One that left at scattered places, or only where its
    // predecessors left, would leave as it does.
    let learns = if completed {
        !(recompiles > 0 && nothing_new)
    } else {
        leaves != LaneLeaves::Scattered && !nothing_new
    };
    (recompiles < tiers.lane_body.max_recompiles && learns).then(|| stuck.union(leaves))
}

/// Credits the callees `method`'s body calls natively with `NATIVE_CREDIT_RUNS` completions
/// (a bound, as the caller's completed runs need not reach each call).
fn credit_native_callees(method: &quench_runtime::vm::engine_types::PublishedLaneMethod) {
    let Some(body) = method.lease() else { return };
    for callee in body.calls.callees() {
        // SAFETY: the caller's body owns the callee it named; the view outlives the run.
        unsafe { &*callee.target.view }
            .entry
            .note_completions(NATIVE_CREDIT_RUNS);
    }
}

/// The function a leave at `exit` is in (`None`: the body's own) and its PC, for a leave that
/// has an instruction.
fn leave_place(
    exit: LaneExit,
    method: &quench_runtime::vm::engine_types::PublishedLaneMethod,
) -> Option<(Option<u32>, usize)> {
    match exit {
        LaneExit::At(pc) => Some((None, pc)),
        LaneExit::Inlined { frame, pc } => method.lease().and_then(|method| {
            method
                .inlined
                .get(frame)
                .map(|call| (Some(call.target.function), pc as usize))
        }),
        _ => None,
    }
}

/// Names the place of a leave at `exit` among the body's, and hands a place it had not named to
/// `left_new` once. A scattered body names none.
pub(super) fn name_leave(
    leaves_at: &std::cell::Cell<LaneLeaves>,
    exit: LaneExit,
    method: &quench_runtime::vm::engine_types::PublishedLaneMethod,
    left_new: impl FnOnce((Option<u32>, usize)),
) {
    // SAFETY: the cell is read in place and nothing writes it meanwhile.
    let seen = match unsafe { &*leaves_at.as_ptr() } {
        LaneLeaves::Few(named) => named.contains(&Some(exit)),
        LaneLeaves::Scattered => true,
    };
    if seen {
        return;
    }
    leaves_at.set(leaves_at.get().with(exit));
    if leaves_at.get() != LaneLeaves::Scattered
        && let Some(place) = leave_place(exit, method)
    {
        left_new(place);
    }
}

#[quench_macros::ext(LaneViewLeaveOps)]
impl LaneView {
    /// Settles a run that left `exits` times in all: past `reoptimize_exits` leaves, doubled per
    /// recompile, that exceed `reoptimize_share` percent of the runs, the body takes its verdict,
    /// which recompiles it, or the body retires. Whether the body was retired.
    fn settle_leave(&self, body: &mut LaneBody, exits: u64) -> bool {
        let LaneBody::Specialized {
            leaves_at,
            completed,
            recompiles,
            stuck,
            ..
        } = body
        else {
            return false;
        };
        // An ahead image's body is the ladder's first body: it reoptimizes on its leaves as a JIT body does.
        // Leaves past the first `reoptimize_exits` that exceed `reoptimize_share` percent of the runs.
        let (completions, _) = self.entry.evidence();
        let (leaves, runs) = (exits, exits + completions);
        if exits < u64::from(self.tiers.lane_body.reoptimize_exits)
            || leaves * PERCENT <= runs * u64::from(self.tiers.lane_body.reoptimize_share)
        {
            return false;
        }
        let Some(stuck) = verdict(
            self.tiers,
            completed.get(),
            *recompiles,
            leaves_at.get(),
            *stuck,
        ) else {
            return self.retire_unfit_body(body, leaves, runs);
        };
        let next = LaneBody::Unspecialized {
            entries: 0,
            recompiles: *recompiles + 1,
            stuck,
        };
        self.retire_body(body, next);
        true
    }

    /// The body whose verdict finds no place to learn retires when it never completed or leaves
    /// on more than `retire_share` percent of its runs; otherwise it keeps running. Whether the
    /// body was retired.
    fn retire_unfit_body(&self, body: &mut LaneBody, leaves: u64, runs: u64) -> bool {
        let LaneBody::Specialized { completed, .. } = body else {
            return false;
        };
        // A body that keeps leaving where no other body would, and has never completed a
        // run, gains nothing from its entry: its function runs in the lane again.
        let costly = runs >= u64::from(self.tiers.lane_body.retire_after_runs)
            && leaves * PERCENT > runs * u64::from(self.tiers.lane_body.retire_share);
        if !completed.get() || costly {
            // A body that leaves on more than `retire_share` of its runs costs its entry and
            // exit on each: it retires even where some runs complete (richards' TaskControlBlock.run
            // left on 85% of its calls and was kept because the rest completed).
            self.retire_body(body, LaneBody::Declined);
            self.release_from_tier();
            return true;
        }
        false
    }

    /// A run that completed: counts it, credits the native callees on each credit period, and
    /// optimizes the body at a doubling of its completions. Whether the body was retired.
    fn note_completed_run(
        &self,
        completed: &std::cell::Cell<bool>,
        method: &quench_runtime::vm::engine_types::PublishedLaneMethod,
        memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    ) -> bool {
        completed.set(true);
        let completions = self.entry.note_completions(1);
        if completions.is_multiple_of(NATIVE_CREDIT_RUNS) {
            credit_native_callees(method);
        }
        // A body compiled quick weighs the optimizing compile at each doubling of its runs.
        let quick_ir = self.tier().history.get().quick_ir;
        if quick_ir != 0
            && completions.is_power_of_two()
            && crate::compiled::lane_facts::optimizes_quick_body(
                self.tiers,
                self,
                self.records.len() as u64,
                u32::try_from(completions).unwrap_or(u32::MAX),
                quick_ir as usize,
                memo,
            )
        {
            self.optimize_body();
            return true;
        }
        false
    }

    /// Retires its quick body for the optimizing compile its runs repaid, which starts at its next
    /// entry (`LaneBodyHistory::optimize`); the quick body's direct callers keep running it.
    fn optimize_body(&self) {
        let history = self.tier().history.get();
        self.tier().history.set(LaneBodyHistory {
            quick_ir: 0,
            optimize: true,
            ..history
        });
        // SAFETY: as `lane_body`; the run that ended has finished, and nothing reads its body.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        let LaneBody::Specialized {
            recompiles, stuck, ..
        } = body
        else {
            return;
        };
        let next = LaneBody::Unspecialized {
            entries: u32::from(self.tiers.lane_body.warmup()) - 1,
            recompiles: *recompiles,
            stuck: *stuck,
        };
        self.retire_body(body, next);
    }
}
