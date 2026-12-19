//! When a lane body compiles again, keeps its code or retires: decisions from what its runs
//! and its predecessors' did. The leave verdicts (`leaves`), the entry schedule (`entries`) and
//! the publication of a body (`publish`) are child modules.

use super::{LaneBody, LaneLeaves, LaneView};
use crate::compiled::LaneExit;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;
use crate::ext_traits::*;
use entries::LaneViewEntryOps;
use leaves::{LaneViewLeaveOps, name_leave};
use publish::LaneViewPublishOps;
use quench_runtime::vm::tier_machine;

pub(crate) use quench_runtime::vm::engine_types::LaneBodyHistory;

#[path = "body_tier_in_lane/entries.rs"]
mod entries;
#[path = "body_tier_in_lane/leaves.rs"]
mod leaves;
#[path = "body_tier_in_lane/publish.rs"]
mod publish;
#[path = "lane_body_specialize.rs"]
pub(crate) mod specialize;

#[quench_macros::ext(LaneViewOpsX1)]
impl LaneView {
    /// Whether the view's body is declined: a call of the view has no body to enter.
    pub(crate) fn declined_in_lane(&self) -> bool {
        self.tier().history.get().declined
    }

    /// Whether a leave at `exit` resumed in a direct callee's own body, `ran`, which the frame ran rather than the
    /// root body (`root`) and which is still its current one: that leave is noted as its own runs' leaves are
    /// (`note_lane_body_end`), so its place feeds the body's feedback.
    fn left_own_body(
        &self,
        root: Option<&crate::compiled::LaneMethod>,
        ran: Option<&crate::compiled::LaneMethod>,
        exit: LaneExit,
    ) -> bool {
        ran.is_some_and(|ran| {
            !root.is_some_and(|root| std::ptr::eq(root, ran))
                && exit.at_place()
                && self
                    .body_view_in_lane()
                    .is_some_and(|current| std::ptr::eq(&*current, ran))
        })
    }

    /// `left`, the place a leave at `exit` resumed, once the leave's activation is made: a leave in a direct callee's own
    /// body (`left_own_body`) is noted as that body's (`note_body_end_in_lane`), which its retirement may not outlive.
    pub(crate) fn resumed_leave<T>(
        &self,
        cx: *mut crate::dispatch_fast::LaneContext,
        (root, ran): (
            Option<&crate::compiled::LaneMethod>,
            Option<&crate::compiled::LaneMethod>,
        ),
        exit: LaneExit,
        left: T,
    ) -> T {
        if self.left_own_body(root, ran, exit) {
            crate::dispatch_fast::note_body_end_in_lane(cx, self, exit, |_| {});
        }
        left
    }

    /// Notes how a run of the installed body ended, at `exit`: a completed run counts toward its optimization, and a
    /// leave names its place for the body's feedback (`name_leave`). Whether the run retired the body.
    pub(crate) fn note_lane_body_end(
        &self,
        codes: &mut tier_machine::Codes,
        exit: LaneExit,
        completed_region: bool,
        left_new: impl FnOnce((Option<u32>, usize)),
    ) -> bool {
        let Some(live) = self.installed() else {
            return false;
        };
        if completed_region || exit.completes() {
            return self.note_completed_run(codes, &live.method);
        }
        name_leave(&live.leaves_at, exit, &live.method, left_new);
        self.note_leave_pressure(codes, exit)
    }

    /// Prices `ops` bytecodes under `class` with the view's loop trip estimates and linked-call demand.
    pub(crate) fn unit_for(
        &self,
        ops: u64,
        class: quench_rows::cost::DependencyClass,
    ) -> quench_rows::cost::Unit {
        let loop_ops: u64 = self
            .loops
            .iter()
            .map(|site| site.body_trips().scaled(site.span()).get())
            .fold(0, u64::saturating_add);
        let trips = if ops == 0 {
            quench_rows::cost::Runs::ONE
        } else {
            quench_rows::cost::Runs::measured(ops.saturating_add(loop_ops).div_ceil(ops))
        };
        let mut unit = quench_rows::cost::Unit::body(ops, class);
        unit.trips = trips;
        unit.linked_call = self.tier().history.get().demanded;
        unit
    }

    /// The unit the body's promotion is priced as: the installed body's own, else the last body's, else the prior of a
    /// body never compiled (`LaneBodyHistory::unit`).
    pub(crate) fn body_unit(&self) -> quench_rows::cost::Unit {
        self.installed()
            .map(|live| live.unit)
            .or_else(|| self.tier().history.get().unit)
            .unwrap_or_else(|| {
                self.unit_for(
                    self.records.len() as u64,
                    quench_rows::cost::DependencyClass::Feedback,
                )
            })
    }

    /// The entries a body's promotion is priced over: its entries at this depth and its retired bodies' runs.
    pub(crate) fn priced_runs(&self) -> quench_rows::cost::Runs {
        // SAFETY: as `lane_body`; read only.
        let entries = unsafe { &*self.tier().tier_lane.get() }.entries();
        entries + quench_rows::cost::Runs::measured(u64::from(self.tier().history.get().runs))
    }

    /// The one promotion decision of the body after `runs` entries or completions (`tier_machine::decide`), priced as
    /// its unit (`body_unit`): a warming body begins compiling where the cost layer moves it, and an installed stencil
    /// where its completions repay the optimizing compile. Nothing moves for a body declined, or one that is compiling.
    pub(crate) fn promote(&self, runs: quench_rows::cost::Runs) {
        if self.declined_in_lane() {
            return;
        }
        let prices = quench_runtime::vm::cost_facts::prices();
        let mut unit = self.body_unit();
        // SAFETY: as `lane_body`; the memo moves while no lane body runs.
        let memo = unsafe { &mut *self.tier().memo.get() };
        let full = quench_runtime::jit_mode::process().allows(quench_rows::depth::Depth::Full);
        let effective = if full && runs.get() >= 16 {
            unit.linked_call = true;
            quench_rows::cost::Runs::MAX
        } else {
            runs
        };
        tier_machine::decide(memo, &self.tiers.priors.costs, &prices, unit, effective, self.cap);
        let next = tier_machine::next_move(memo, self.cap);
        let next = if full {
            let retired = quench_rows::cost::Runs::measured(u64::from(self.tier().history.get().runs));
            next.min(retired + quench_rows::cost::Runs::measured(16))
        } else {
            next
        };
        self.set_next_decision(next);
        // Back pressure: a body no count of entries promotes is held at its depth, and its activations stop entering
        // the tier prologue (`release_from_tier`) until an event re-arms it (`LaneBody::held`).
        if !full && self.held_at_depth() {
            self.release_from_tier();
        }
    }

    /// Records how many entries the next decision waits for: `next` runs, less the runs the retired bodies made
    /// (`priced_runs`), which the entries count on top of. A decision no runs reach stays `Runs::MAX` (`LaneBody::held`).
    fn set_next_decision(&self, next: quench_rows::cost::Runs) {
        let retired = quench_rows::cost::Runs::measured(u64::from(self.tier().history.get().runs));
        // SAFETY: as `lane_body`; written here and at a residual's transition only.
        unsafe { (*self.tier().tier_lane.get()).schedule(next, retired) };
    }

    /// Whether its installed stencil is due its optimizing compile: the full promotion the cost layer decided over it
    /// (`tier_machine::optimizing`), which its next specialization runs.
    pub(crate) fn optimize_due(&self) -> bool {
        // SAFETY: the memo is read here only.
        tier_machine::optimizing(unsafe { &*self.tier().memo.get() })
    }

    /// Whether its body is compiling: a promotion decided for it, which its next specialization runs.
    pub(crate) fn compiling(&self) -> bool {
        // SAFETY: the memo is read here only.
        tier_machine::compiling(unsafe { &*self.tier().memo.get() })
    }

    /// The bytecodes one entry runs in the interpreter inside its loops: each loop that runs in no
    /// region, priced by the same repeatable observations as the whole body.
    pub(crate) fn loop_work(&self, memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>) -> u64 {
        self.loops
            .iter()
            .filter(|site| !site.runs_region(memo))
            .map(|site| site.body_trips().scaled(site.span()).get())
            .fold(0, u64::saturating_add)
    }

    /// Warms again a body declined for its length alone, once a caller's compile meets a call to
    /// it: native callers want it whatever its length. Whether it is warming now.
    pub(crate) fn demand_body(&self) -> bool {
        let was_held = self.held_at_depth();
        self.rearm_held();
        let history = self.tier().history.get();
        if was_held && !history.demanded {
            self.tier().history.set(LaneBodyHistory {
                demanded: true,
                ..history
            });
        }
        if history.short && !history.demanded && history.declined {
            self.tier().history.set(LaneBodyHistory {
                demanded: true,
                declined: false,
                ..self.tier().history.get()
            });
            self.reset_warming_body();
            self.reclaim_for_tier();
        }
        self.warming()
    }

    pub(crate) fn mark_call_demanded(&self) {
        let history = self.tier().history.get();
        if !history.demanded {
            self.tier().history.set(LaneBodyHistory {
                demanded: true,
                ..history
            });
        }
    }

    /// Native code (a loop region or a body) called this function, which has no body to enter: the
    /// call left that code to run it in the lane, a crossing per call that only its body removes.
    /// Such a caller wants its body whatever its length or entries, as a compiled caller does
    /// (`called_by_bodies`). A body declined before such a call (unpaid or short) warms again, once:
    /// the flag bounds it.
    pub(crate) fn note_native_caller(&self) {
        let history = self.tier().history.get();
        if history.region_called {
            return;
        }
        self.rearm_held();
        self.tier().history.set(LaneBodyHistory {
            demanded: true,
            region_called: true,
            ..history
        });
        if (history.short || history.unpaid) && history.declined {
            self.tier().history.set(LaneBodyHistory {
                declined: false,
                ..self.tier().history.get()
            });
            self.reset_warming_body();
            self.reclaim_for_tier();
        }
    }

    /// A demand on a body the cost layer held (`held_at_depth`) is the event that prices it again: it warms from the
    /// start, entering the tier prologue.
    fn rearm_held(&self) {
        if self.held_at_depth() {
            // SAFETY: the hold has no installed body. Repricing preserves
            // the predecessor's leave sites and recompile budget.
            unsafe { (*self.tier().tier_lane.get()).reset_entries() };
            self.reclaim_for_tier();
        }
    }

    /// Clears a warming body's counted entries and feedback, as a body warms from the start.
    fn reset_warming_body(&self) {
        // SAFETY: as `lane_body`; no lane body runs while a compile plans.
        unsafe { *self.tier().tier_lane.get() = LaneBody::fresh(0, LaneLeaves::NONE) };
    }

    /// Records that `caller`'s body compiled a call of this function, by its entry or through
    /// the lane's helper: a fact of this view's body, whose publication invalidates it.
    pub(crate) fn note_caller(&self, caller: &LaneView) {
        let caller = std::ptr::from_ref(caller);
        let mut callers = self.tier().callers.borrow_mut();
        if !std::ptr::eq(caller, self) && !callers.contains(&caller) {
            callers.push(caller);
        }
    }

    #[inline]
    pub(crate) fn note_late_call(&self) -> bool {
        let history = self.tier().history.get();
        let late_calls = history.late_calls.saturating_add(1);
        self.tier().history.set(LaneBodyHistory {
            late_calls,
            ..history
        });
        late_calls == self.tiers.lane_body.late_call_calls
    }

    /// Counts the late calls from none again: the callee had no entry yet (still compiling).
    pub(crate) fn recount_late_calls(&self) {
        self.tier().history.set(LaneBodyHistory {
            late_calls: 0,
            ..self.tier().history.get()
        });
    }

    /// Whether the late calls counted past the threshold (`note_late_call`), which only a
    /// respecialization resets.
    #[inline]
    pub(crate) fn late_calls_settled(&self) -> bool {
        self.tier().history.get().late_calls > self.tiers.lane_body.late_call_calls
    }

    #[inline]
    pub(crate) fn owns_record(&self, record: super::Ip) -> bool {
        let start = self.records();
        record >= start && record < start.wrapping_add(self.records.len())
    }

    /// Its installed body is specialized again, once a callee published its body, up to the bound on such
    /// recompiles (`max_callee_recompiles`). The body is withdrawn; its successor warms with its feedback.
    pub(crate) fn respecialize(&self, codes: &mut tier_machine::Codes) {
        let history = self.tier().history.get();
        let Some(prologue) = self.installed().map(|live| live.tier_prologue) else {
            return;
        };
        if history.callee_recompiles >= self.tiers.lane_body.max_callee_recompiles {
            return;
        }
        self.credit_runs();
        let history = self.tier().history.get();
        self.tier().history.set(LaneBodyHistory {
            callee_recompiles: history.callee_recompiles + 1,
            late_calls: 0,
            ..history
        });
        // SAFETY: as `claim_for_tier`; the prologue's handler runs no more for this entry.
        unsafe { rewrite::detached(&mut *self.prologue.get(), prologue, Why::RETIRE.rule()) };
        self.withdraw_installed(codes, false);
    }
}
