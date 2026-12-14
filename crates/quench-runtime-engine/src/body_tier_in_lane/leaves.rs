//! How a lane body's runs end: the feedback its leaves name, and the optimization that a completed
//! run decides.

use super::*;
use quench_rows::cost::{CostKind, executed_ir};
use quench_rows::depth::Depth;
use quench_runtime::vm::cost_facts::note_executed;
use quench_runtime::vm::tier_policy::NATIVE_CREDIT_RUNS;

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
    /// A run that completed: counts it, credits the native callees on each credit period, and
    /// optimizes the body at a doubling of its completions. Whether the body was retired.
    fn note_completed_run(
        &self,
        completed: &std::cell::Cell<bool>,
        method: &quench_runtime::vm::engine_types::PublishedLaneMethod,
    ) -> bool {
        completed.set(true);
        // A native run executes the body's ops at the stencil depth, and pays its entry.
        let costs = &self.tiers.priors.costs;
        let ops = self.records.len() as u64;
        note_executed(executed_ir(costs, Depth::Stencil, ops, 1).saturating_add(costs.get(CostKind::BodyEntry)));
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
                ops,
                u32::try_from(completions).unwrap_or(u32::MAX),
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
