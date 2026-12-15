//! When a lane body compiles again, keeps its code or retires: decisions from what its runs
//! and its predecessors' did. The leave verdicts (`leaves`), the entry schedule (`entries`) and
//! the publication of a body (`publish`) are child modules.

use super::{LaneBody, LaneLeaves, LaneView};
use crate::compiled::LaneExit;
use crate::dispatch_fast::rewrite;
use crate::ext_traits::*;
use entries::LaneViewEntryOps;
use leaves::{LaneViewLeaveOps, name_leave};
use publish::LaneViewPublishOps;
use quench_runtime::vm::tier_machine::TierEvent;
use quench_runtime::vm::tier_policy::MAX_DOUBLINGS;

pub(crate) use quench_runtime::vm::engine_types::LaneBodyHistory;

#[path = "body_tier_in_lane/entries.rs"]
mod entries;
#[path = "body_tier_in_lane/trips.rs"]
mod trips;
#[path = "body_tier_in_lane/leaves.rs"]
mod leaves;
#[path = "body_tier_in_lane/publish.rs"]
mod publish;
#[path = "lane_body_specialize.rs"]
pub(crate) mod specialize;

/// The warming entries every function has counted so far: a clock of the work the program does
/// while its functions warm, which, unlike wall time, a rerun repeats.
fn warm_ticks() -> u32 {
    thread_local! { static TICKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
    TICKS.with(|ticks| {
        let next = ticks.get().wrapping_add(1);
        ticks.set(next);
        next
    })
}

/// The reading `warm_ticks` would give next, without counting.
fn warm_clock() -> u32 {
    warm_ticks().wrapping_sub(1)
}

#[quench_macros::ext(LaneViewOpsX1)]
impl LaneView {
    /// Whether the view's body is retired to `Declined` (`LaneBody::Declined`): a call of the view has no body to enter.
    pub(crate) fn declined_in_lane(&self) -> bool {
        // SAFETY: as `body_view_in_lane`; read only.
        matches!(unsafe { &*self.tier().tier_lane.get() }, LaneBody::Declined)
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

    /// Notes how a run of the specialized body ended, at `exit`: a completed run counts toward its
    /// optimization, and a leave names its place for the body's feedback (`name_leave`). Whether
    /// the run retired the body.
    pub(crate) fn note_lane_body_end(
        &self,
        exit: LaneExit,
        completed_region: bool,
        left_new: impl FnOnce((Option<u32>, usize)),
    ) -> bool {
        // SAFETY: as `lane_body`; the run that ended has finished, and nothing reads its body.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        let LaneBody::Specialized {
            leaves_at,
            trial,
            method,
            ..
        } = body
        else {
            return false;
        };
        if completed_region || exit.completes() {
            return self.note_completed_run(method);
        }
        name_leave(leaves_at, exit, method, left_new);
        if trial.get().stopped() || self.entry.evidence().0 != 0 {
            return false;
        }
        let observed = trial::observe(self.tiers, exit, !self.loops.is_empty());
        let next = trial.get().then(observed);
        trial.set(next);
        if !next.declines() {
            return false;
        }
        // The high half has no completions. Credit this trial once on withdrawal.
        self.entry.counters.set(next.entries());
        // A new native caller can still demand this body through note_native_caller.
        self.tier().history.set(LaneBodyHistory {
            unpaid: true,
            ..self.tier().history.get()
        });
        self.retire_body(body, LaneBody::Declined);
        true
    }

    /// Notes the level of the compile it plans now: quick, of about `ir` IR instructions, or optimizing.
    pub(crate) fn note_compile_level(&self, quick: bool, ir: usize) {
        let history = self.tier().history.get();
        self.tier().history.set(LaneBodyHistory {
            quick_ir: if quick {
                u32::try_from(ir.max(1)).unwrap_or(u32::MAX)
            } else {
                0
            },
            ..history
        });
    }

    /// Whether its next compile is the optimizing one its quick body's runs repaid.
    pub(crate) fn optimize_due(&self) -> bool {
        self.tier().history.get().optimize
    }

    /// The entries before its next body specializes: the warm-up, doubled per dropped body.
    pub(crate) fn warmup_entries(&self) -> u32 {
        let history = self.tier().history.get();
        u32::from(self.tiers.lane_body.warmup()) << history.lifetimes.min(MAX_DOUBLINGS)
    }

    /// Loop counters live with the view. Only the first warming body shares their counting
    /// window. A retired body's successor starts with fresh entries and keeps the cold prior.
    fn loop_entries(&self) -> Option<std::num::NonZeroU64> {
        if self.body_epoch() != 0 || !self.warming() {
            return None;
        }
        // SAFETY: as `priced_runs`; read only.
        std::num::NonZeroU64::new(unsafe { &*self.tier().tier_lane.get() }.entries)
    }

    /// Work left to interpret outside installed regions.
    pub(crate) fn loop_work(&self, memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>) -> u64 {
        trips::work(self.loop_entries(), self.loops.iter().filter(|site| !site.runs_region(memo)).map(loop_sample))
    }

    /// Work a whole body covers, including loops currently served by regions.
    pub(crate) fn entry_loop_work(&self) -> u64 {
        trips::work(self.loop_entries(), self.loops.iter().map(loop_sample))
    }

    /// Warms again a body declined for its length alone, once a caller's compile meets a call to
    /// it: native callers want it whatever its length. Whether it is warming now.
    pub(crate) fn demand_body(&self) -> bool {
        let history = self.tier().history.get();
        // SAFETY: as `lane_body`; no lane body runs while a compile plans.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        if history.short && !history.demanded && matches!(body, LaneBody::Declined) {
            self.tier().history.set(LaneBodyHistory {
                demanded: true,
                ..history
            });
            *body = LaneBody::Unspecialized { entries: 0 };
            self.reclaim_for_tier();
        }
        self.warming()
    }

    /// Native code (a loop region or a body) called this function, which has no body to enter: the
    /// call left that code to run it in the lane, a crossing per call that only its body removes.
    /// Such a caller wants its body whatever its length or entries, as a compiled caller does
    /// (`called_by_bodies`).
    /// A body declined before such a call (unpaid or short) warms again, once: the flag bounds it.
    pub(crate) fn note_native_caller(&self) {
        let history = self.tier().history.get();
        if history.region_called {
            return;
        }
        self.tier().history.set(LaneBodyHistory {
            demanded: true,
            region_called: true,
            ..history
        });
        // SAFETY: as `demand_body`; the lane runs no body of this view here (it has none).
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        if (history.short || history.unpaid) && matches!(body, LaneBody::Declined) {
            *body = LaneBody::Unspecialized { entries: 0 };
            self.reclaim_for_tier();
        }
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

    pub(crate) fn respecialize(&self) {
        let history = self.tier().history.get();
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        let LaneBody::Specialized {
            tier_prologue,
            ..
        } = body
        else {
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
        unsafe { rewrite::detached(&mut *self.prologue.get(), *tier_prologue, Why::RETIRE.rule()) };
        let next = LaneBody::Unspecialized {
            entries: u32::from(self.tiers.lane_body.warmup_entries) - 1,
        };
        let body_state = body.tier_state();
        let LaneBody::Specialized { method, .. } = std::mem::replace(body, next) else {
            unreachable!()
        };
        quench_runtime::vm::tier_machine::withdraw(&self.entry, body_state, TierEvent::Demote);
        self.tier().retired.borrow_mut().push(method);
    }
}

fn loop_sample(site: &super::LoopSite) -> (u64, trips::Trips) {
    let sample = match site.tier.borrow().mean_trip() {
        Some(mean) => trips::Trips::Region(mean),
        None => trips::Trips::Interpreter(site.body_iterations()),
    };
    (site.span(), sample)
}
