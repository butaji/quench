//! A lane body that leaves inside a loop whose BaseJIT region is published resumes in that
//! region's code at the leave's PC (`CompiledOsrRegion::can_run_from`) rather than in the
//! interpreter: the leave's frame slots are canonical, so the region's resume stub loads the
//! pinned registers live there, and its guards decline to the interpreter at the same PC.
use super::*;
use quench_runtime::vm::engine_types::frame_lens::Target;

/// The innermost loop site of `own` holding `pc` whose published code can re-enter at it, with
/// its region.
fn resumable_site<'a>(
    own: &'a LaneView,
    memo: &quench_runtime::vm::specializations::Specializations,
    pc: u32,
) -> Option<(&'a LoopSite, std::rc::Rc<crate::compiled::LoopRegion>)> {
    let mut innermost: Option<(u32, &'a LoopSite, std::rc::Rc<quench_runtime::vm::engine_types::LoopRegion>)> = None;
    for site in &own.loops {
        let span = site.backedge - site.header;
        if !(site.header..=site.backedge).contains(&pc)
            || innermost.as_ref().is_some_and(|(held, ..)| *held <= span)
        {
            continue;
        }
        let Some(region) = site
            .region_in(memo)
            .filter(|region| region.inlining.is_none())
        else {
            continue;
        };
        if site.tier.borrow().resumable(&region, pc) {
            innermost = Some((span, site, region));
        }
    }
    innermost.map(|(_, site, region)| (site, region))
}

/// The accumulator register a record at `pc` of `own` reads, if any.
pub(crate) fn accumulator_at(own: &LaneView, pc: usize) -> Option<u16> {
    own.accumulator_registers
        .get(pc)
        .copied()
        .filter(|&register| register != NO_ACCUMULATOR)
}

/// A loop residual a leave enters: its site and region, the code published for the facts before
/// entry (`loop_ready_in_lane`), and the entry its checks built over the live registers, so entering
/// it cannot decline.
pub(crate) struct Entered<'a> {
    site: &'a LoopSite,
    region: std::rc::Rc<crate::compiled::LoopRegion>,
    code: std::rc::Rc<crate::compiled::CompiledOsrRegion>,
    entry: crate::compiled::LoopEntry,
}

/// The target of a leave at `pc` of `own`'s function on registers `r`: the published code of the
/// innermost loop whose region re-enters at `pc` (`resumable_site`), when that code reads no
/// accumulator at `pc`, its entry checks pass over `r` and its tier holds code for the entry's views
/// (`loop_ready_in_lane`); else the interpreter (`Target::Unspecialized`, `spec(p, ∅)`). A residual
/// named here is valid for these facts, so entering it runs its code.
pub(crate) fn target<'a>(
    cx: *mut LaneContext,
    r: Registers,
    own: &'a LaneView,
    memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    pc: u32,
) -> Target<Entered<'a>> {
    let Some((site, region)) = resumable_site(own, &memo.borrow(), pc) else {
        return Target::Unspecialized;
    };
    if accumulator_at(own, pc as usize).is_some() {
        return Target::Unspecialized;
    }
    let mut entry = crate::compiled::LoopEntry::new();
    let Ok(views) = loop_entry_checked_in_lane(cx, r, &region, &mut entry) else {
        return Target::Unspecialized;
    };
    match loop_ready_in_lane(cx, r, site, &region, views) {
        Ok(code) => Target::Residual(Entered { site, region, code, entry }),
        Err(continuation) => {
            if matches!(continuation, LoopContinuation::Jump) {
                site.note_decline();
            }
            Target::Unspecialized
        }
    }
}

/// The target of a frame's resume at a call return, yield or deferred exit. A published residual
/// enters only from a lane body's loop site (`target`), which needs the running lane; a frame
/// built here has none, so every such pc is `spec(p, ∅)`.
pub(crate) fn frame_target() -> Target<std::convert::Infallible> {
    Target::Unspecialized
}

/// Runs the entered loop's published code from `pc` on the activation's registers `r`, and where
/// the lane continues after it.
pub(crate) fn resume_residual(
    cx: *mut LaneContext,
    r: Registers,
    entered: Entered<'_>,
    pc: u32,
) -> LaneBodyLeft {
    let Entered { site, region, code, mut entry } = entered;
    let continuation = match loop_native_run_in_lane(cx, r, site, &region, &mut entry, &code, pc) {
        Ok(run) => loop_run_left_in_lane(cx, r, site, &region, &mut entry, &code, run),
        Err(continuation) => continuation,
    };
    count_continuation(cx, &continuation);
    if matches!(continuation, LoopContinuation::Jump) {
        site.note_decline();
    }
    continuation_left(cx, r, &region, pc, continuation)
}

/// The body's leave for the continuation `continuation` of the loop `region`, whose
/// backward jump at `pc` (`resume_residual`).
fn continuation_left(
    cx: *mut LaneContext,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    pc: u32,
    continuation: LoopContinuation,
) -> LaneBodyLeft {
    // SAFETY: the running activation's records start at the context's base, and the region's PCs are the function's.
    let at = |pc: u32| unsafe { (*cx).base.add(pc as usize) };
    let script = |next| LaneBodyLeft::Resume(r, next, Carried::script(cx));
    match continuation {
        // A run the entered code declined at its entry (`loop_native_run_in_lane`) continues in the interpreter at `pc`.
        LoopContinuation::Jump => script(at(pc)),
        LoopContinuation::Resume(next) | LoopContinuation::Exit(next) => script(at(next)),
        // The backward jump's own record polls the interrupt.
        LoopContinuation::Safepoint => script(at(region.backedge)),
        LoopContinuation::Completed(next, value) => LaneBodyLeft::Completed(at(next), value),
        LoopContinuation::Recovered(left) => left,
        LoopContinuation::Threw(next) => LaneBodyLeft::Raised(at(next)),
        LoopContinuation::Callee => {
            let mut carried = Carried::script(cx);
            // SAFETY: `body_call_helper` set both before the region left.
            let (registers, resume) = unsafe { ((*cx).registers, (*cx).callee.callee_resume) };
            carried.acc = Slot::of(unsafe { (*cx).callee.callee_acc });
            LaneBodyLeft::Resume(registers, resume, carried)
        }
        LoopContinuation::Inlined { .. } => {
            unreachable!("a region without inlining makes no inlined leave")
        }
    }
}
