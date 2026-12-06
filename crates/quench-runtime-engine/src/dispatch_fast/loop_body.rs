//! A hot loop's lane body: the function's own body planner (`Vm::body_work_in_lane`) plans a body
//! that starts at the loop's header, inlining the loop's calls as any body does, and the loop's
//! backward jump enters it on the activation's registers.
use super::*;
#[cfg(feature = "jit")]
use crate::compiled::LaneBodyWork;
use crate::compiled::tier_policy::PERCENT;
use crate::compiled::{LaneBodyOutcome, LaneExit};
#[allow(unused_imports)]
use crate::ext_traits::*;

#[cfg(feature = "jit")]
use crate::compiled::loop_tier_up::raise_tier_up;
pub(crate) use crate::compiled::loop_tier_up::{header_for_tier_up, left_for_tier_up};
pub(crate) use quench_runtime::vm::engine_types::LoopBody;

#[path = "loop_body/offer.rs"]
mod offer;
pub(crate) use offer::offer_body;

use crate::compiled::tier_policy::{
    LOOP_BODY_ATTEMPTS, LOOP_BODY_KEEP_SHARE, LOOP_BODY_REOPTIMIZE,
};
#[quench_macros::ext(LoopBodyOps1)]
impl LoopBody {
    pub(crate) const IDLE: Self = Self::Idle {
        stuck: LaneLeaves::NONE,
        attempts: 0,
    };

    /// A new loop site's body: none is planned while loop bodies are off
    /// outside `tier-stress`, which keeps compiling every eligible body,
    /// or where the process runs no Cranelift function tiers (`--b-jit`).
    pub(crate) fn initial(tiers: &Tiers) -> Self {
        {
            let _ = tiers;
            Self::Declined
        }
    }

    /// Records that a run left at `exit`: taken often, where they are few, the leaves are the
    /// next body's feedback (a failed entry contract drops the contract), until the bodies
    /// run out.
    #[cold]
    fn note_leave(&mut self, exit: LaneExit) {
        let Self::Ready { leaves, exits, .. } = self else {
            return;
        };
        *leaves = leaves.with(exit);
        *exits += 1;
        if *exits < LOOP_BODY_REOPTIMIZE {
            return;
        }
        self.reoptimize();
    }

    /// The next state of a ready body whose runs left inside its loop `LOOP_BODY_REOPTIMIZE` times
    /// (`note_leave`): it is kept while its runs complete, or planned again over the leaves.
    fn reoptimize(&mut self) {
        let Self::Ready {
            runs,
            exits,
            leaves,
            stuck,
            attempts,
            ..
        } = self
        else {
            return;
        };
        let next = stuck.union(*leaves);
        // Leaves only where the bodies before it left, those places already generic, would
        // plan the same body again: it stays while most of its runs complete, and its loop
        // has no body otherwise.
        if next == *stuck && next != LaneLeaves::Scattered {
            if u64::from(*exits) * PERCENT > u64::from(*runs) * LOOP_BODY_KEEP_SHARE {
                *self = Self::Declined;
            } else {
                (*exits, *leaves) = (0, LaneLeaves::NONE);
            }
            return;
        }
        *self = if *attempts + 1 >= LOOP_BODY_ATTEMPTS || next == LaneLeaves::Scattered {
            Self::Declined
        } else {
            Self::Idle {
                stuck: next,
                attempts: *attempts + 1,
            }
        };
    }

    /// The body to run, if it is ready.
    fn ready(&mut self) -> Option<std::rc::Rc<crate::compiled::LaneMethod>> {
        match self {
            Self::Ready {
                method,
                runs,
                stuck,
                attempts,
                ..
            } => {
                let ready = method.lease();
                *runs = runs.saturating_add(1);
                if ready.is_none() {
                    *self = Self::Idle {
                        stuck: *stuck,
                        attempts: *attempts,
                    };
                }
                ready
            }
            Self::Compiling { wait, .. } if *wait > 0 => {
                *wait -= 1;
                None
            }
            _ => None,
        }
    }

    /// The state after the work for the body (`outcome`), which `stuck` and `attempts` planned.
    fn after(outcome: LaneBodyOutcome, stuck: LaneLeaves, attempts: u8) -> Self {
        match outcome {
            LaneBodyOutcome::Published(method) => Self::Ready {
                method,
                runs: 0,
                exits: 0,
                leaves: LaneLeaves::NONE,
                stuck,
                attempts,
            },
            // A loop entry's body is a u-jit one: where b-jit would serve the function better, its own entries stitch it (`specialize_in_lane`).
            LaneBodyOutcome::Deferred | LaneBodyOutcome::Base => Self::Idle { stuck, attempts },
            LaneBodyOutcome::Declined | LaneBodyOutcome::Short => Self::Declined,
        }
    }
}

#[quench_macros::ext(LoopSiteOps3)]
impl LoopSite {
    /// The iterations the loop has taken, as far as the lane sees them: the interpreter's
    /// warm-up, its regions' iterations, and the idle body's header dispatches since.
    pub(crate) fn body_iterations(&self) -> u64 {
        u64::from(self.taken.get()) + self.tier.borrow().iterations() + self.body_seen.get()
    }
}

#[quench_macros::ext(LoopBodyOps2)]
impl LoopBody {
    /// Whether the loop may still run a body of its own: one planning, compiling or running.
    pub(crate) fn pending(&self) -> bool {
        !matches!(self, Self::Declined)
    }
}

/// Plans or polls the body of `site`'s loop (its state is `Idle` or `Compiling` and due).
/// An execution-only build (no `jit`) plans no run-time body: a loop runs the image's body
/// where one published, and the interpreter otherwise.
fn plan_loop_body(cx: *mut LaneContext, own: &LaneView, site: &LoopSite) {
    #[cfg(not(feature = "jit"))]
    {
        let _ = (cx, own);
        *site.body.borrow_mut() = LoopBody::Declined;
    }
    #[cfg(feature = "jit")]
    plan_jit_loop_body(cx, own, site);
}

#[cfg(feature = "jit")]
fn plan_jit_loop_body(cx: *mut LaneContext, own: &LaneView, site: &LoopSite) {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let mut body = site.body.borrow_mut();
    let Some((pending, stuck, attempts)) = take_planning_state(&mut body) else {
        return;
    };
    let function = site.function;
    // The body's registers are the activation's: a function that keeps frame locals or makes
    // closures activates another way, and its loops have no body.
    if !code
        .function_get(function as usize)
        .is_some_and(|body| body.plain_activation(code))
    {
        *body = LoopBody::Declined;
        return;
    }
    if waits_for_first_plan(vm, site, pending.is_none()) {
        *body = LoopBody::Idle { stuck, attempts };
        return;
    }
    let outcome = planned_body_outcome(cx, own, site, pending, stuck);
    *body = LoopBody::after(outcome, stuck, attempts);
    if matches!(*body, LoopBody::Ready { .. }) {
        raise_tier_up(vm, site);
    }
}

/// The planning state of `body` (`Idle`, or `Compiling` with its pending work), taken out to be
/// planned or polled: `pending` is none for an idle body. A settled body stays as it is.
#[cfg(feature = "jit")]
fn take_planning_state(
    body: &mut LoopBody,
) -> Option<(Option<Box<dyn std::any::Any>>, LaneLeaves, u8)> {
    match std::mem::replace(body, LoopBody::Declined) {
        LoopBody::Compiling {
            pending,
            stuck,
            attempts,
            ..
        } => Some((Some(pending), stuck, attempts)),
        // The idle body's waiting is counted at its header dispatch (`lane_loop_enter_body`): here its wait is over.
        LoopBody::Idle { stuck, attempts } => Some((None, stuck, attempts)),
        settled => {
            *body = settled;
            None
        }
    }
}

/// Whether the first plan of `site`'s body waits for the iterations that pay for it (`unplanned`: no
/// work is pending). A first plan waits as an unpaid body waits: planned before them, the plan would
/// decline the loop's body for good.
#[cfg(feature = "jit")]
fn waits_for_first_plan(vm: &Vm, site: &LoopSite, unplanned: bool) -> bool {
    unplanned
        && vm
            .programs
            .planned_lane_ir(&(
                vm.program_state.active_program.raw(),
                site.function,
                Some(site.header),
            ))
            .is_none()
        && wait_for_iterations(vm, site)
}

/// The outcome of `site`'s body work: `pending` polled, or a first plan from `stuck` (on view `own`).
#[cfg(feature = "jit")]
fn planned_body_outcome(
    cx: *mut LaneContext,
    own: &LaneView,
    site: &LoopSite,
    pending: Option<Box<dyn std::any::Any>>,
    stuck: LaneLeaves,
) -> LaneBodyOutcome {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let function = site.function;
    let direct = |vm: &Vm| {
        code.function_get(function as usize)
            .map(|body| direct_callees_in_lane(vm, own, function, code, body))
            .unwrap_or_default()
    };
    let work = match pending {
        Some(pending) => LaneBodyWork::Poll(pending),
        None => LaneBodyWork::Start {
            generic: &stuck.listed(),
            shrinks: 0,
            observed: None,
            looped: Some((site.span(), site.body_iterations())),
            called: false,
            caller: own,
        },
    };
    vm.body_work_in_lane(
        code,
        function,
        &|function, pc| unit_targets_in_lane(cx, function, pc),
        &|function, header| unit_trips_in_lane(cx, function, header),
        &|callee| callee_captures_in_lane(cx, callee),
        &direct,
        work,
        Some(site.header),
    )
}

/// Sets `site`'s wait for the iterations that pay for its body at the planned size, when it has not
/// yet run them; whether it waits.
#[cfg(feature = "jit")]
fn wait_for_iterations(vm: &Vm, site: &LoopSite) -> bool {
    let due = body_due(vm, site);
    if site.body_iterations() < due {
        site.body_wait.set(due - site.body_iterations());
        return true;
    }
    false
}

/// The iterations that pay for a body of `site`'s loop at its planned size, or at its span's before a plan.
#[cfg(feature = "jit")]
fn body_due(vm: &Vm, site: &LoopSite) -> u64 {
    let ir = vm
        .programs
        .planned_lane_ir(&(
            vm.program_state.active_program.raw(),
            site.function,
            Some(site.header),
        ))
        .unwrap_or_else(|| {
            crate::compiled::lane_facts::unplanned_ir(
                &vm.program_state.programs.tiers().loops,
                site.span(),
            )
        });
    crate::compiled::loop_model::body_taken(
        vm.program_state.programs.tiers(),
        site.span(),
        ir,
        true,
    )
}

/// The header dispatch rule, at a loop's backward jump and at its held header: a `Ready` body
/// (leased) runs first, else the site's region (UltraJIT's before BaseJIT's), else the
/// interpreter. A body is planned once the loop is hot, where function tiers run and no region
/// has published: a body over a published region replaces native code with native code, the
/// same work at its own plan, compile and entry cost (navier-stokes: twice the region's time).
pub(crate) fn enter_loop_body(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    site: &LoopSite,
) -> Option<LoopAttempt> {
    let vm = unsafe { vm(cx) };
    vm.lanes.execution_interrupt.clear_tier_up();
    // A declined body is terminal: its dispatch has nothing to plan, run or count.
    if !vm.program_state.programs.js_jit_lane_methods_enabled()
        || matches!(*site.body.borrow(), LoopBody::Declined)
        || !site.is_hot()
        || site.tier.borrow().is_published()
    {
        return None;
    }
    // An idle body counts its dispatches down to its plan: until then, no view or plan is touched.
    if matches!(*site.body.borrow(), LoopBody::Idle { .. }) && site.body_waits() {
        return None;
    }
    run_loop_body(cx, r, ip, site)
}

/// Runs the lane body planned to start at `site`'s header, on the activation's registers
/// `r`: a hot loop reaching its backward jump enters native code that inlines its calls as
/// a lane body does, and the lane resumes where the body leaves. `None` where no body runs
/// (still planning or compiling, or declined): the loop's other tiers take it.
fn run_loop_body(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    site: &LoopSite,
) -> Option<LoopAttempt> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the program's views outlive the lane run.
    let own = unsafe { &*(*cx).views }
        .get(site.function as usize)
        .and_then(super::program_store::derived_lane_view)?;
    let method = ready_loop_body(cx, own, site)?;
    if !body_admits_in_lane(cx, &method, NO_PENDING_ACTIVATIONS) {
        return None;
    }
    let exit = run_body_method(cx, r, vm, &method);
    // A failed entry contract resumes at the loop's header, not at the function's first record.
    let run = crate::compiled::RegionRun {
        exit,
        nested: vm.lanes.lane_stack.native_depth() != 0,
    };
    let resume = if run.entered_nothing() {
        LaneExit::At(site.header as usize)
    } else {
        exit
    };
    let (resumed, _) = body_left_in_lane(cx, r, own, &method, resume);
    if resume.inside(site.header..=site.backedge) {
        site.body.borrow_mut().note_leave(exit);
    }
    drop(method);
    if site.diagnostics {
        count_body_run(site);
    }
    Some(loop_attempt(cx, ip, resumed))
}

/// Counts one run of `site`'s body among its diagnostics (`LoopSiteCounters::body_runs`).
fn count_body_run(site: &LoopSite) {
    let runs = &site.counters.body_runs;
    runs.set(runs.get().saturating_add(1));
}

/// The body of `site`'s loop to run, if it is ready (`LoopBody::ready`). Where none is, the loop plans
/// or polls its body (`plan_loop_body`) unless the body is declined or waiting to compile.
fn ready_loop_body(
    cx: *mut LaneContext,
    own: &LaneView,
    site: &LoopSite,
) -> Option<std::rc::Rc<crate::compiled::LaneMethod>> {
    let ready = site.body.borrow_mut().ready();
    if ready.is_none()
        && !matches!(
            *site.body.borrow(),
            LoopBody::Declined | LoopBody::Compiling { wait: 1.., .. }
        )
    {
        plan_loop_body(cx, own, site);
    }
    ready
}

/// Runs `method`, the planned body of a loop, on the activation's registers `r` with its receiver and
/// captures as at its prologue, and returns where its native code left.
fn run_body_method(
    cx: *mut LaneContext,
    r: Registers,
    vm: &mut Vm,
    method: &std::rc::Rc<crate::compiled::LaneMethod>,
) -> LaneExit {
    // SAFETY: the context's program outlives the lane run; the activation owns its receiver
    // and captures, as at its body's prologue.
    let (program, code, receiver) = unsafe {
        (
            (*cx).program,
            &*(*cx).code,
            this_in_lane(cx, r).unwrap_or(Value::DELETED),
        )
    };
    let captures = unsafe { (*cx).registers }.capture();
    let exit = vm.run_lane_method(
        method,
        direct_calls_in_lane(cx),
        program,
        code,
        r.0,
        receiver,
        captures,
        cx.cast(),
    );
    unsafe { (*cx).callee_warming = false };
    exit
}

/// What a loop site's attempt leaves the lane to do after native code of its loop left, and the lane
/// recovered `resumed` (`body_left_in_lane`, `body_inlined_activation_in_lane`): `ip` is the record the run
/// was reached at.
pub(crate) fn loop_attempt(cx: *mut LaneContext, ip: Ip, resumed: LaneBodyLeft) -> LoopAttempt {
    match resumed {
        LaneBodyLeft::Terminated => LoopAttempt::Leave(super::exit(ip)),
        // A callee's run that left the lane for the general path leaves it at its record.
        LaneBodyLeft::Resume(_, next, _) if body_calls::left_lane(next) => LoopAttempt::Leave(next),
        LaneBodyLeft::Resume(registers, next, carried) => {
            LoopAttempt::Carry(registers, next, carried)
        }
        LaneBodyLeft::Raised(record) => LoopAttempt::Leave(raised_exit_in_lane(cx, record)),
        LaneBodyLeft::Completed(record, value) => {
            LoopAttempt::Resumed(return_value_general_in_lane(cx, record, value))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::compiled::loop_tier_up::tier_up_resume;

    #[test]
    fn a_leave_at_a_held_loops_backedge_resumes_at_its_header() {
        assert_eq!(tier_up_resume(4, 9, 9, true, true), Some(4));
        assert_eq!(
            tier_up_resume(4, 9, 7, true, true),
            None,
            "a guard inside the loop keeps its own PC"
        );
        assert_eq!(
            tier_up_resume(4, 9, 9, false, true),
            None,
            "an unheld header would not dispatch"
        );
        assert_eq!(
            tier_up_resume(4, 9, 9, true, false),
            None,
            "no published body to dispatch"
        );
    }
}
