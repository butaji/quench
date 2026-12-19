//! How a lane body's runs end: the feedback its leaves name, and the optimization that a completed
//! run decides.

use super::*;
use quench_rows::cost::{CostKind, Runs, executed_ir};
use quench_rows::depth::Depth;
use quench_runtime::vm::back_pressure::BackPressure;
use quench_runtime::vm::cost_facts::note_executed;
use quench_runtime::vm::engine_types::LaneResidual;
use quench_runtime::vm::tier_machine::Codes;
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
    /// A run that completed: counts it, credits the native callees on each credit period, weighs the body's
    /// completions (`note_completion_pressure`), and promotes the body at a doubling of its completions. Whether the
    /// body is compiling after it, or was withdrawn by its weighing.
    fn note_completed_run(
        &self,
        codes: &mut Codes,
        method: &quench_runtime::vm::engine_types::PublishedLaneMethod,
    ) -> bool {
        let completions = self.entry.note_completions(1);
        if completions.is_multiple_of(NATIVE_CREDIT_RUNS) {
            // A native run executes the body's ops at the stencil depth, and pays its entry.
            let costs = &self.tiers.priors.costs;
            let ops = self.records.len() as u64;
            let batch = Runs::measured(NATIVE_CREDIT_RUNS);
            note_executed(
                executed_ir(costs, Depth::Stencil, ops, batch)
                    + costs.ir(CostKind::BodyEntry) * batch,
            );
            credit_native_callees(method);
        }
        if self.note_completion_pressure(codes, completions) {
            return true;
        }
        // A body installed at stencils weighs the optimizing compile at each doubling of its completions: the cost
        // layer decides its full promotion on them (`promote`), which starts it compiling.
        if completions.is_power_of_two() {
            self.promote(Runs::measured(completions));
            return self.compiling();
        }
        false
    }

    /// The window of `pressure` since its last weighing, given the `entries` and `total` now: the entries and the total
    /// since then, which become its baseline (`BackPressure::window`).
    fn window_since(
        &self,
        pressure: impl FnOnce(&mut LaneBodyHistory) -> &mut BackPressure,
        entries: u64,
        total: u64,
    ) -> (u64, u64) {
        let mut history = self.tier().history.get();
        let window = pressure(&mut history).window(entries, total);
        self.tier().history.set(history);
        window
    }

    /// Whether the runs since a weighing repay the installed body: its completions save more than its leaves cost,
    /// each leave `ExitReplay` + `BodyEntry` of recovery. A completion's saving (`entry_saving`) is already net of its
    /// entry, so a body whose entry is dearer than its run saves repays nothing.
    fn runs_repay(&self, live: &LaneResidual, leaves_since: u64, completions_since: u64) -> bool {
        let costs = &self.tiers.priors.costs;
        let recovery = costs.ir(CostKind::ExitReplay) + costs.ir(CostKind::BodyEntry);
        let depth = if is_ujit_body(live) { Depth::Full } else { Depth::Stencil };
        let saving = quench_rows::cost::entry_saving(costs, live.unit, Depth::Zero, depth)
            .unwrap_or(quench_rows::cost::Ir::ZERO);
        saving * Runs::measured(completions_since) > recovery * Runs::measured(leaves_since)
    }

    /// Withdraws the installed body `live` and declines it at the interpreter's depth: its prologue stops entering it,
    /// its runs are credited to the lane's history, and it is held until an event re-arms it (`LaneBody::held`).
    fn decline_installed(&self, codes: &mut Codes, live: &LaneResidual) {
        let prologue = live.tier_prologue;
        self.credit_runs();
        // SAFETY: as `claim_for_tier`; the body's entry handler runs no more for this prologue.
        unsafe { crate::dispatch_fast::rewrite::detached(&mut *self.prologue.get(), prologue, crate::dispatch_fast::proof::Why::RETIRE.rule()) };
        self.withdraw_installed(codes, true);
        self.release_from_tier();
    }

    fn withdraw_for_rewarm(&self, codes: &mut Codes, live: &LaneResidual) {
        let prologue = live.tier_prologue;
        // SAFETY: as `claim_for_tier`; the body's entry handler runs no more for this prologue.
        unsafe { crate::dispatch_fast::rewrite::detached(&mut *self.prologue.get(), prologue, crate::dispatch_fast::proof::Why::RETIRE.rule()) };
        self.drop_body(codes);
    }

    fn withdraw_or_decline(&self, codes: &mut Codes, live: &LaneResidual) {
        const MAX_UJIT_REWARM_LIFETIMES: u8 = 3;
        if is_ujit_body(live) && self.tier().history.get().lifetimes < MAX_UJIT_REWARM_LIFETIMES {
            self.withdraw_for_rewarm(codes, live);
        } else {
            self.decline_installed(codes, live);
        }
    }

    /// Back pressure on the installed body from its completions, weighed at each doubling of them past the prior
    /// threshold, so a body that completes without leaving is weighed too. Whether it was withdrawn.
    #[inline]
    fn note_completion_pressure(&self, codes: &mut Codes, completions: u64) -> bool {
        self.tier()
            .history
            .get()
            .completed_pressure
            .due(completions, self.tiers.lane_body.leave_prior_runs)
            && self.weigh_completions(codes, completions)
    }

    /// The completion weighing of `note_completion_pressure`, once it is due: a body whose completions since its last
    /// weighing do not repay its leaves is withdrawn and declined. Whether it was withdrawn.
    #[cold]
    fn weigh_completions(&self, codes: &mut Codes, completions: u64) -> bool {
        let Some(live) = self.installed() else { return false };
        let (_, leaves) = self.entry.evidence();
        let (completions_since, leaves_since) =
            self.window_since(|history| &mut history.completed_pressure, completions, leaves);
        if self.runs_repay(live, leaves_since, completions_since) {
            return false;
        }
        self.withdraw_or_decline(codes, live);
        true
    }

    /// Back pressure on the installed body: a run that left it pays its recovery (the leave's replay and the lane's
    /// entry, `ExitReplay` + `BodyEntry`), a completed run saves what the body saves over the interpreter
    /// (`entry_saving`). At each doubling of its leaves past `leave_prior_runs`, a body whose leaves cost at least
    /// what its completions saved over the runs since its last weighing is withdrawn and held at the interpreter's depth
    /// (`declined`). Whether it was withdrawn.
    fn note_leave_pressure(&self, codes: &mut Codes, exit: LaneExit) -> bool {
        let Some(live) = self.installed() else { return false };
        if is_ujit_body(live) && self.is_post_loop_exit(exit) {
            return false;
        }
        let (completions, leaves) = self.entry.note_leave();
        if !self
            .tier()
            .history
            .get()
            .pressure
            .due(leaves, self.tiers.lane_body.leave_prior_runs)
        {
            return false;
        }
        let (leaves_since, completions_since) =
            self.window_since(|history| &mut history.pressure, leaves, completions);
        if self.runs_repay(live, leaves_since, completions_since) {
            return false;
        }
        self.withdraw_or_decline(codes, live);
        true
    }

    fn is_post_loop_exit(&self, exit: LaneExit) -> bool {
        if self.loops.is_empty() {
            return false;
        }
        matches!(exit, LaneExit::At(pc) if !self.loops.iter().any(|l| pc >= l.header as usize && pc <= l.backedge as usize))
    }
}

fn is_ujit_body(live: &LaneResidual) -> bool {
    live.method.lease().is_some_and(|m| m.rows.is_none())
}
