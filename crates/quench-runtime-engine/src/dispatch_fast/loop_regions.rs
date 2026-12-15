//! dispatch_fast: loop regions.
#![allow(unused_imports)]
use super::*;
use quench_runtime::execution_interrupt::ExecutionInterrupt;

/// Compiles `site`'s region if it has no current code, for the element `views` its entry
/// proved, then runs it on `r` with `entry`. A representation an outcome shows wrong is
/// widened, and the code dropped for the next compilation.
#[inline(never)]
pub(super) fn loop_run_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
    views: crate::compiled::ElementViews,
    from: u32,
) -> LoopContinuation {
    let code = match loop_ready_in_lane(cx, r, site, region, views) {
        Ok(code) => code,
        Err(continuation) => return continuation,
    };
    // The interpreter's frame holds no facts, so the run enters the checked entry.
    let held = quench_runtime::vm::engine_types::FrameFacts::default();
    let run = loop_native_run_in_lane(cx, r, site, region, entry, &code, (from, &held));
    loop_run_left_in_lane(cx, r, site, region, entry, &code, run)
}

/// The published code of `site`'s region for the element `views` its entry proved: `Err` where the
/// facts the tier holds before any run decline it (a view mismatch, no compile, a compile not yet
/// published), with the continuation the interpreter takes (`loop_run_in_lane`).
pub(super) fn loop_ready_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    views: crate::compiled::ElementViews,
) -> Result<std::rc::Rc<crate::compiled::CompiledOsrRegion>, LoopContinuation> {
    // The code alone is held for the run (its publication is the tier's): one count, not two.
    let code = {
        let mut tier = site.tier.borrow_mut();
        // SAFETY: as `lane_body`; the code memo is borrowed for this one transition.
        if !tier.select(unsafe { code_memo(cx) }, site, views) {
            return Err(site.declined(RegionDecline::Views));
        }
        loop_tier_ready_in_lane(cx, r, site, region, &mut tier)?;
        tier.code()
            .and_then(|publication| publication.lease())
            .expect("compiled above")
    };
    lane_admits_code_in_lane(cx, site, &code)?;
    Ok(code)
}

/// Whether the lane admits a run of `code` (`loop_ready_in_lane`): a VM frame where the code needs one, and the room
/// its calls' activations take. Both are the lane's facts before entry; a short room grows for the next entry
/// (`room_prepare_in_lane`). Runs after the tier is released: growing the room rebases the lane's registers.
fn lane_admits_code_in_lane(
    cx: *mut LaneContext,
    site: &LoopSite,
    code: &crate::compiled::CompiledOsrRegion,
) -> Result<(), LoopContinuation> {
    if code.needs_frame() && !unsafe { &*cx }.has_frame() {
        return Err(declined_entry(site, RegionDecline::Frame));
    }
    if region_admits_in_lane(cx, code) {
        return Ok(());
    }
    if frame_holds_window_in_lane(cx, &code.calls) {
        room_prepare_in_lane(cx, code.calls.recovery_space());
    }
    Err(declined_entry(site, RegionDecline::Room))
}

/// Counts an entry the lane declined before any run for `reason`, and returns the interpreter's jump.
fn declined_entry(site: &LoopSite, reason: RegionDecline) -> LoopContinuation {
    site.note_decline();
    site.declined(reason)
}

/// Compiles the region of `site` into `tier` when it has no published code and its memo decides the compile.
/// Returns `Compiling` where the code it starts has not published yet.
fn loop_tier_ready_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    tier: &mut super::loop_tier::LoopTier,
) -> Result<(), LoopContinuation> {
    if !tier.is_published() {
        // SAFETY: the lane's VM is live, and nothing borrows it across the read.
        if !tier.may_run(site.tiers, unsafe { vm(cx) }.heap_reads().memory_policy()) {
            return Err(site.declined(RegionDecline::NoCompile));
        }
        // SAFETY: as `lane_body`; the code memo is borrowed for this one transition.
        let Some(promotion) = tier.decide(unsafe { code_memo(cx) }, site) else {
            return Err(site.declined(RegionDecline::NoCompile));
        };
        loop_compile_in_lane(cx, r, site, region, tier, promotion);
        if !tier.is_published() {
            site.count_decline(RegionDecline::Compiling);
            return Err(LoopContinuation::Compiling);
        }
    }
    Ok(())
}

/// Runs the published `code` of `region` from `from` on the lane's activation, diagnosing the run
/// under `site.diagnostics`. Where the lane admits no run, the continuation the interpreter takes.
pub(super) fn loop_native_run_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
    code: &std::rc::Rc<crate::compiled::CompiledOsrRegion>,
    (from, held): (u32, &quench_runtime::vm::engine_types::FrameFacts),
) -> crate::compiled::RegionRun {
    let (machine, program, interrupt) = region_probe_pointers(cx);
    // SAFETY: `r` and `machine` are the running lane activation's storage and VM; the callback executes no guest code.
    let run = unsafe {
        region_run_in_lane(
            cx,
            r,
            entry,
            (&**code, region),
            (site.function, from, held),
            (machine, program, interrupt),
        )
    };
    if site.diagnostics {
        loop_diagnose_in_lane(cx, site, region, run);
    }
    run
}

/// The raw pointers a native run of the lane's region takes: its VM, program and execution interrupt.
/// The native field probe may access the VM only through its synchronous, cache-only callback, so
/// no Rust borrow of the VM overlaps that callback.
fn region_probe_pointers(cx: *mut LaneContext) -> (*mut Vm, ProgramId, *const ExecutionInterrupt) {
    // SAFETY: the context's VM and program are live for the lane run.
    unsafe {
        let context = &*cx;
        (
            context.vm,
            context.program,
            std::ptr::addr_of!((*context.vm).execution.interrupt),
        )
    }
}

/// Where the lane continues after the native run `run` of `region`'s code (`loop_run_in_lane`).
pub(super) fn loop_run_left_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
    code: &std::rc::Rc<crate::compiled::CompiledOsrRegion>,
    run: crate::compiled::RegionRun,
) -> LoopContinuation {
    use crate::compiled::{LaneExit, RegionRun};
    let RegionRun { exit, nested } = run;
    if run.entered_nothing() {
        return loop_entry_missed_in_lane(cx, site, exit);
    }
    if matches!(exit, LaneExit::Terminated) {
        return LoopContinuation::Safepoint;
    }
    crate::compiled::admission::retire_after_native(unsafe { vm(cx) }, || {
        int_steps::native_handed_doubles(cx, site, exit, |register| {
            r.get(register).as_int().is_some()
        })
    });
    unsafe { vm(cx) }.refresh_body_bases(); // the region reloaded only its own payload's bases, not a body frame's below it
    // A run pays for its entry with the iterations it completed, wherever it leaves.
    site.note_run(entry.backedge_count());
    if nested {
        return region_left_in_lane(cx, r, site.function, exit);
    }
    loop_exit_in_lane(cx, r, region, code, exit)
}

/// The entry guard of a native run missed: registers are untouched, so the backward jump runs in the
/// interpreter.
fn loop_entry_missed_in_lane(
    cx: *mut LaneContext,
    site: &LoopSite,
    exit: crate::compiled::LaneExit,
) -> LoopContinuation {
    // SAFETY: as `lane_body`; the code memo is borrowed for this one transition.
    site.tier.borrow_mut().missed_entry(unsafe { code_memo(cx) }, site);
    site.note_decline();
    site.declined(if matches!(exit, crate::compiled::LaneExit::Stub) {
        RegionDecline::Stub
    } else {
        RegionDecline::EntryContract
    })
}

/// The lane's continuation for a native run that left at `exit`, not nested (`loop_run_left_in_lane`).
fn loop_exit_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    code: &std::rc::Rc<crate::compiled::CompiledOsrRegion>,
    exit: crate::compiled::LaneExit,
) -> LoopContinuation {
    use crate::compiled::LaneExit;
    match exit {
        LaneExit::Inlined { frame, pc } => {
            inlined_continuation_in_lane(cx, r, (region, code), (frame, pc))
        }
        LaneExit::Entry | LaneExit::Stub | LaneExit::Terminated => {
            unreachable!("handled before the run paid")
        }
        // A callee's activation is run next by the lane, and a guard or a completed activation is the run's exit.
        exit => LoopContinuation::Exit(exit),
    }
}

/// The diagnostics of a loop site's native attempt that ended in `run`, under its `site.diagnostics`.
pub(super) fn loop_diagnose_in_lane(
    cx: *mut LaneContext,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    run: crate::compiled::RegionRun,
) {
    use crate::compiled::LaneExit;
    let bump = |count: &std::cell::Cell<u64>| count.set(count.get().saturating_add(1));
    bump(&site.counters.native_entry_attempts);
    if run.nested {
        bump(&site.counters.native_region_runs);
        return;
    }
    match run.exit {
        LaneExit::Entry | LaneExit::Stub => {
            bump(&site.counters.entry_guard_misses);
        }
        LaneExit::Terminated => {}
        LaneExit::Inlined { .. } => {
            bump(&site.counters.native_region_runs);
            bump(&site.counters.native_exits);
        }
        // A guard's exit inside the loop; the poll's leave for a published body is a handover, not one.
        LaneExit::At(pc)
            if run.exit.is_guard_of(region) && !loop_body::left_for_tier_up(cx, site, pc as u32) =>
        {
            bump(&site.counters.native_region_runs);
            bump(&site.counters.native_exits);
        }
        LaneExit::At(_)
        | LaneExit::Callee
        | LaneExit::Returned { .. }
        | LaneExit::Threw { .. }
        | LaneExit::Retired { .. } => bump(&site.counters.native_region_runs),
    }
}

/// Runs `code`, the region of the loop of `function` over the activation with registers `r`, from
/// its header or the record `from`. The lane admitted the run before entry (`lane_admits_code_in_lane`).
///
/// # Safety
/// As `CompiledOsrRegion::run`: `machine` and `interrupt` belong to the running lane.
pub(super) unsafe fn region_run_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    entry: &mut crate::compiled::LoopEntry,
    (code, region): (
        &crate::compiled::CompiledOsrRegion,
        &crate::compiled::LoopRegion,
    ),
    (function, from, held): (u32, u32, &quench_runtime::vm::engine_types::FrameFacts),
    (machine, program, interrupt): (*mut Vm, ProgramId, *const ExecutionInterrupt),
) -> crate::compiled::RegionRun {
    // SAFETY: the caller's contract.
    unsafe {
        code.run(
            r.0,
            entry,
            region,
            machine,
            program,
            function,
            (*cx).frame(),
            interrupt,
            (cx as usize, direct_calls_in_lane(cx)),
            (from, held),
        )
    }
}

/// Whether a run of `code`, the region of the loop of `function` the lane is in, may start: the lane
/// has the room to make the activations of the calls it inlines should it leave inside one
/// (`room_admits_in_lane`), and the activation keeps its locals apart from the window past its
/// registers, which the registers of those callees occupy (`CompiledOsrRegion::run_lane`).
#[inline(always)]
pub(super) fn region_admits_in_lane(
    cx: *mut LaneContext,
    code: &crate::compiled::CompiledOsrRegion,
) -> bool {
    let room = code.calls.recovery_space();
    room.activations == 0
        || (room_admits_in_lane(cx, room, NO_PENDING_ACTIVATIONS)
            && frame_holds_window_in_lane(cx, &code.calls))
}

/// Whether the running activation's register storage holds the windows of the callees `calls` inlines,
/// which start past the function's environment window (`base_region::function::inline_base`): a lane
/// activation's value stack has the room `room_admits_in_lane` proved (`CallCode::recovery_space` covers
/// the reach); a VM frame's register file, sized to its own words, needs that much capacity past its
/// registers (`INLINED_WINDOW_ROOM`, which an environment window reserves).
#[inline(always)]
pub(super) fn frame_holds_window_in_lane(
    cx: *mut LaneContext,
    calls: &crate::compiled::CallCode,
) -> bool {
    let vm = unsafe { vm(cx) };
    if vm.lane_stack.has_frames() {
        return true;
    }
    frame_reaches_in_lane(cx, calls.caller_registers(), calls.window())
}

/// Whether the running VM frame's register file holds `reach` words past its `registers`, where code
/// writes past them (`base_region::function::inline_base`); a lane activation's storage, at the top of
/// the value stack, is proved by its room instead (`room_admits_in_lane`).
#[inline(always)]
pub(super) fn frame_reaches_in_lane(cx: *mut LaneContext, registers: u16, reach: usize) -> bool {
    let vm = unsafe { vm(cx) };
    reach == 0
        || vm.lane_stack.has_frames()
        || vm
            .frames
            .get(unsafe { (*cx).frame() })
            .is_some_and(|frame| frame.registers.capacity() >= usize::from(registers) + reach)
}

/// Whether the running activation keeps its locals in the window past its registers, as
/// `body_locals` finds them for an OSR region (`LocalsOf::Osr`): an environment activation does, and so does a VM frame whose
/// own storage does not cover the function.
/// # Safety
/// `context` is the running lane's context.
pub(crate) unsafe fn context_locals_in_window_in_lane(context: usize) -> bool {
    let cx = context as *mut LaneContext;
    let vm = unsafe { vm(cx) };
    if let Some(activation) = vm.lane_stack.top_frame() {
        return activation.script().is_some_and(|script| script.environment);
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // A function none of whose records addresses a local (`CallPlan::addresses_locals`) keeps
    // none anywhere: its frame holds none, and neither its records nor its bodies read any.
    vm.frames
        .get(unsafe { (*cx).frame() })
        .is_some_and(|frame| {
            code.function_get(frame.function as usize)
                .is_some_and(|body| {
                    frame.locals.len() < usize::from(body.locals)
                        && body.call_plan(code).addresses_locals
                })
        })
}
