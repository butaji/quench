//! How a lane body's runs end: the feedback its leaves name, and the optimization that a completed
//! run decides.

use super::*;
use quench_rows::cost::{CostKind, Runs, executed_ir};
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
        LaneExit::Terminated
        | LaneExit::Callee
        | LaneExit::Returned { .. }
        | LaneExit::Threw { .. }
        | LaneExit::Retired { .. }
        | LaneExit::Entry
        | LaneExit::Stub => None,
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
        note_executed(executed_ir(costs, Depth::Stencil, ops, Runs::ONE) + costs.ir(CostKind::BodyEntry));
        let completions = self.entry.note_completions(1);
        if completions.is_multiple_of(NATIVE_CREDIT_RUNS) {
            credit_native_callees(method);
        }
        // A body installed at stencils weighs the optimizing compile at each doubling of its completions: the cost
        // layer decides its full promotion on them (`promote`), which starts it compiling.
        if completions.is_power_of_two() {
            self.promote(Runs::measured(completions));
            return self.compiling();
        }
        false
    }
}
