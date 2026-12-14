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

/// The target of a leave at `pc` of `own`'s function: the published code of the innermost loop
/// whose region re-enters at `pc` (`resumable_site`, the memo lookup a fresh loop entry uses), else
/// the interpreter (`Target::Unspecialized`, `spec(p, ∅)`).
pub(crate) fn target<'a>(
    own: &'a LaneView,
    memo: &quench_runtime::vm::specializations::Specializations,
    pc: u32,
) -> Target<(&'a LoopSite, std::rc::Rc<crate::compiled::LoopRegion>)> {
    resumable_site(own, memo, pc).map_or(Target::Unspecialized, Target::Residual)
}

/// Runs the loop's published code `owned` from `pc` on the activation's registers `r`, and where
/// the lane continues after it; `None` where its entry record cannot be built, and `transfer`
/// resumes the interpreter at `pc`.
pub(crate) fn resume_residual(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    owned: std::rc::Rc<crate::compiled::LoopRegion>,
    pc: u32,
) -> Option<LaneBodyLeft> {
    let region = &*owned;
    let mut entry = crate::compiled::LoopEntry::new();
    let views = loop_entry_checked_in_lane(cx, r, region, &mut entry).ok()?;
    let continuation = loop_run_in_lane(cx, r, site, region, &mut entry, views, pc);
    count_continuation(cx, &continuation);
    if matches!(continuation, LoopContinuation::Jump) {
        site.note_decline();
    }
    Some(continuation_left(cx, r, region, pc, continuation))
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
        LoopContinuation::Jump | LoopContinuation::Compiling => script(at(pc)),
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
