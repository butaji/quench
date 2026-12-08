//! When a lane body compiles again, keeps its code or retires: decisions from what its runs
//! and its predecessors' did. The leave verdicts (`leaves`), the entry schedule (`entries`) and
//! the publication of a body (`publish`) are child modules.

use super::{LaneBody, LaneLeaves, LaneView};
use crate::compiled::LaneExit;
#[allow(unused_imports)]
use crate::ext_traits::*;
use entries::{LaneViewEntryOps, holds_work};
use leaves::{LaneViewLeaveOps, name_leave};
use publish::LaneViewPublishOps;
use quench_runtime::vm::tier_machine::TierEvent;
use quench_runtime::vm::tier_policy::MAX_DOUBLINGS;

pub(crate) use quench_runtime::vm::engine_types::LaneBodyHistory;

#[path = "body_tier_in_lane/entries.rs"]
mod entries;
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

    /// Whether the view's unspecialized body has counted the mode's warm-up entries (`LaneBody::warmup`): the
    /// interpreter's runs have left the feedback its compile reads (operand kinds, field sites).
    pub(crate) fn warmed_in_lane(&self) -> bool {
        // SAFETY: as `body_view_in_lane`; read only.
        matches!(unsafe { &*self.tier().tier_lane.get() },
            LaneBody::Unspecialized { entries, .. } if *entries >= u32::from(self.tiers.lane_body.warmup()))
    }

    /// Whether a leave at `exit` resumed in a direct callee's own body, `ran`, which the frame ran rather than the
    /// root body (`root`) and which is still its current one: that leave takes the verdict its own runs' leaves
    /// take (`note_lane_body_end`), so a body that leaves at every native call recompiles, or falls back to the
    /// tier below, as one the interpreter enters would.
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

    /// Counts how a run of the specialized body ended, at `exit`; at
    /// `self.tiers.lane_body.reoptimize_exits` leaves, doubled per recompile, it takes its
    /// `verdict`. A body it compiles past keeps its code for the direct callers that name it.
    /// Whether the run retired the body.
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
            completed,
            method,
            ..
        } = body
        else {
            return false;
        };
        if completed_region || exit.completes() {
            return self.note_completed_run(completed, method);
        }
        let exits = self.entry.note_leave();
        name_leave(leaves_at, exit, method, left_new);
        self.settle_leave(body, exits)
    }

    /// Whether the default mode starts this function's body on b-jit (`LaneBodyHistory::base_first`): one not promoted
    /// past it, none of whose loops holds its work (`holds_work`). Such a loop keeps its own region, which tiers up by its
    /// measured runs; a stencil body around it never would (c_i32_indirect: 263 Ir/iter in it, 13 in the loop's u-jit region).
    pub(crate) fn starts_on_base(&self, history: LaneBodyHistory) -> bool {
        !history.promoted && !self.loops.iter().any(|site| holds_work(self.tiers, site))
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

    /// Counts a leave inside this function's body that a native caller's run made, which no
    /// handler entry notes (`native_frames::advance_into_frames`): one add to the cell's word, on the leave.
    pub(crate) fn note_native_leave(&self) {
        self.entry.note_leave();
    }

    /// The entries before its next body specializes: the warm-up, doubled per dropped body.
    pub(crate) fn warmup_entries(&self) -> u32 {
        let history = self.tier().history.get();
        u32::from(self.tiers.lane_body.warmup()) << history.lifetimes.min(MAX_DOUBLINGS)
    }

    /// The bytecodes one entry runs in the interpreter inside its loops: each loop that runs in no
    /// region, its iteration span times its mean trip count (one iteration without a native run).
    pub(crate) fn loop_work(&self) -> u64 {
        self.loops
            .iter()
            .filter(|site| !site.runs_region())
            .map(|site| site.span() * site.tier.borrow().mean_trip().unwrap_or(1))
            .sum()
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
            *body = LaneBody::Unspecialized {
                entries: 0,
                recompiles: 0,
                stuck: LaneLeaves::NONE,
            };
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
            *body = LaneBody::Unspecialized {
                entries: 0,
                recompiles: 0,
                stuck: LaneLeaves::NONE,
            };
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
            recompiles,
            stuck,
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
        unsafe { (*self.prologue.get()).handler = *tier_prologue };
        let next = LaneBody::Unspecialized {
            entries: u32::from(self.tiers.lane_body.warmup_entries) - 1,
            recompiles: *recompiles,
            stuck: *stuck,
        };
        let body_state = body.tier_state();
        let LaneBody::Specialized { method, .. } = std::mem::replace(body, next) else {
            unreachable!()
        };
        quench_runtime::vm::tier_machine::withdraw(&self.entry, body_state, TierEvent::Demote);
        self.tier().retired.borrow_mut().push(method);
    }
}

/// The target of the callee the call at `pc` of `view` last reached itself, by the site's own
/// record (`site_targets_in_lane`): the entry its record links is another callee's once the
/// target cache replaced it.
pub(crate) fn site_target(
    vm: &super::Vm,
    view: &LaneView,
    pc: usize,
) -> Option<super::ScriptCallTarget> {
    site_targets(vm, view, pc).next()
}

/// Every callee the call at `pc` of `view` reached (`site_targets_in_lane`), by its target, the
/// latest first.
pub(crate) fn site_targets<'a>(
    vm: &'a super::Vm,
    view: &LaneView,
    pc: usize,
) -> impl Iterator<Item = super::ScriptCallTarget> + 'a {
    super::site_targets_in_lane(vm, view, pc as u32)
        .into_iter()
        .filter(|site| site.through().is_none())
        .filter_map(|site| {
            // SAFETY: as `Vm::script_call_entry`; the entry is copied before anything resolves a target.
            vm.script_call_entry(site.identity()?)
                .map(|target| unsafe { *target })
        })
}

/// Whether a first compile of `view` waits, before any planning, for callees that still compile: it
/// then calls their bodies by their entries (`compiled::DirectCallee`). A callee that only lacks a
/// body is asked to warm toward one and is not waited for. The fact `admission::route_for_lane` reads.
pub(crate) fn callees_compiling(
    vm: &super::Vm,
    view: &LaneView,
    body: Option<&quench_runtime::bytecode::Function>,
) -> bool {
    let Some(body) = body else { return false };
    let calls = |pending: fn(&LaneView) -> bool| {
        body.code.iter().enumerate().any(|(pc, packed)| {
            crate::compiled::meaning_compiled::is_call(body.widened(*packed))
                && site_target(vm, view, pc).is_some_and(|target| {
                    // SAFETY: a resolved target's view outlives its program.
                    target.program() == vm.active.program
                        && !target.view.is_null()
                        && !std::ptr::eq(target.view, view)
                        && pending(unsafe { &*target.view })
                })
        })
    };
    // A callee declined for its length warms toward the body this one calls by its entry
    // (`LaneView::demand_body`); until it publishes, the call takes the helper path, which runs
    // natively too, so nothing waits for it.
    calls(LaneView::demand_body);
    calls(LaneView::compiling)
}

/// Whether a compiling `body` lets this entry pass without looking for its code, counting it
/// down: a compile takes milliseconds and a hot loop enters at each backward jump.
fn awaits_look(body: &LaneBody) -> bool {
    let LaneBody::Compiling { wait, .. } = body else {
        return false;
    };
    let left = wait.get();
    wait.set(left.saturating_sub(1));
    left > 0
}
