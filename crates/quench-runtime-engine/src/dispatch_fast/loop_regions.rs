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
    let mut tier = site.tier.borrow_mut();
    if !tier.select(site.tiers, views) {
        return site.declined(RegionDecline::Views);
    }
    if let Err(continuation) = loop_tier_ready_in_lane(cx, r, site, region, &mut tier) {
        return continuation;
    }
    if let Some(budget) = tier.backedge_budget(site.tiers) {
        entry.set_backedge_budget(budget);
    }
    // The code alone is held for the run (its publication is the tier's): one count, not two.
    let code = tier
        .code
        .as_ref()
        .and_then(|publication| publication.lease())
        .expect("compiled above");
    drop(tier);
    let run = match loop_native_run_in_lane(cx, r, site, region, entry, &code, from) {
        Ok(run) => run,
        Err(continuation) => return continuation,
    };
    loop_run_left_in_lane(cx, r, site, region, entry, &code, run)
}

/// Compiles the region of `site` into `tier` while it has no published code, and again when its
/// promotion is due; `Compiling` where the code it starts has not published yet.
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
        loop_compile_in_lane(cx, r, site, region, tier);
        if !tier.is_published() {
            site.count_decline(RegionDecline::Compiling);
            return Err(LoopContinuation::Compiling);
        }
    }
    // A b-jit region due to move to u-jit starts the u-jit compile and runs on meanwhile
    // (`LoopTier::promote`); one not yet due runs until the u-jit region would be ahead.
    if tier.promotion_due()
        && tier.may_run(site.tiers, unsafe { vm(cx) }.heap_reads().memory_policy())
    {
        loop_compile_in_lane(cx, r, site, region, tier);
        if !tier.is_published() {
            return Err(LoopContinuation::Compiling);
        }
    }
    Ok(())
}

/// Runs the published `code` of `region` from `from` on the lane's activation, diagnosing the run
/// under `site.diagnostics`. Where the lane admits no run, the continuation the interpreter takes.
fn loop_native_run_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
    code: &std::rc::Rc<crate::compiled::CompiledOsrRegion>,
    from: u32,
) -> Result<crate::compiled::RegionRun, LoopContinuation> {
    let (machine, program, interrupt) = region_probe_pointers(cx);
    // SAFETY: `r` and `machine` are the running lane activation's storage and VM; the callback executes no guest code.
    let run = match unsafe {
        region_run_in_lane(
            cx,
            r,
            entry,
            (&**code, region),
            (site.function, from),
            (machine, program, interrupt),
        )
    } {
        Ok(run) => run,
        // The lane admitted no run, so the region's code entered nothing and the interpreter takes the jump.
        // The entry was paid for no iteration: it weighs as a declined one, as a native run's checked
        // entry does (`loop_native_runs`), which backs off and demotes a promoted region (`weigh_declines`).
        Err(decline) => {
            site.note_decline();
            return Err(site.declined(decline));
        }
    };
    if site.diagnostics {
        loop_diagnose_in_lane(cx, r, site, region, run, program);
    }
    Ok(run)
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
            std::ptr::addr_of!((*context.vm).lanes.execution_interrupt),
        )
    }
}

/// Where the lane continues after the native run `run` of `region`'s code (`loop_run_in_lane`).
fn loop_run_left_in_lane(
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
    site.note_run(
        entry.backedge_count(),
        region.holds_exit(exit) || matches!(exit, LaneExit::Inlined { .. }),
    );
    if nested {
        return region_left_in_lane(cx, r, site.function, exit);
    }
    loop_exit_in_lane(cx, r, site, region, code, exit)
}

/// The entry guard of a native run missed: registers are untouched, so the backward jump runs in the
/// interpreter.
fn loop_entry_missed_in_lane(
    cx: *mut LaneContext,
    site: &LoopSite,
    exit: crate::compiled::LaneExit,
) -> LoopContinuation {
    site.tier.borrow_mut().missed_entry(site.tiers);
    crate::compiled::fallback_sites::entry_refused(
        cx,
        site,
        if matches!(exit, crate::compiled::LaneExit::Stub) {
            RegionDecline::Stub
        } else {
            RegionDecline::EntryContract
        },
    )
}

/// The lane's continuation for a native run that left at `exit`, not nested (`loop_run_left_in_lane`).
fn loop_exit_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    code: &std::rc::Rc<crate::compiled::CompiledOsrRegion>,
    exit: crate::compiled::LaneExit,
) -> LoopContinuation {
    use crate::compiled::LaneExit;
    match exit {
        LaneExit::At(pc) if region.holds_exit(exit) => LoopContinuation::Exit(pc as u32),
        LaneExit::At(pc) => LoopContinuation::Resume(pc as u32),
        LaneExit::Inlined { frame, pc } => {
            inlined_continuation_in_lane(cx, r, site, (region, code), (frame, pc))
        }
        // The call made the callee's activation, whose own records the lane runs next.
        LaneExit::Callee => LoopContinuation::Callee,
        LaneExit::Returned { pc, value } => LoopContinuation::Completed(pc as u32, value),
        LaneExit::Threw { pc } => LoopContinuation::Threw(pc as u32),
        LaneExit::Entry | LaneExit::Stub | LaneExit::Terminated => {
            unreachable!("handled before the run paid")
        }
    }
}

/// The diagnostics of a loop site's native attempt that ended in `run`, under its `site.diagnostics`.
pub(super) fn loop_diagnose_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    run: crate::compiled::RegionRun,
    program: ProgramId,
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
            trace_entry_miss(site);
            bump(&site.counters.entry_guard_misses);
        }
        LaneExit::Terminated => {}
        LaneExit::Inlined { .. } => {
            bump(&site.counters.native_region_runs);
            bump(&site.counters.native_exits);
        }
        // A guard's exit inside the loop; the poll's leave for a published body is a handover, not one.
        LaneExit::At(pc)
            if region.holds_exit(run.exit) && !loop_body::left_for_tier_up(cx, site, pc as u32) =>
        {
            bump(&site.counters.native_region_runs);
            bump(&site.counters.native_exits);
            loop_trace_exit_in_lane(cx, r, site, region, program, pc as u32);
        }
        _ => bump(&site.counters.native_region_runs),
    }
}

/// Traces an entry the native code refused, under the opt-in OSR trace.
fn trace_entry_miss(site: &LoopSite) {
    if quench_runtime::trace::Channel::OsrReject.on() {
        eprintln!(
            "QUENCH_JS_JIT_OSR_ENTRY_MISS function={} header={}",
            site.function, site.header
        );
    }
}

/// Attributes a guard exit at `pc` to its recovery PC before the lane resumes, under the opt-in
/// OSR trace; ordinary execution keeps no extra table or per-site allocation.
pub(super) fn loop_trace_exit_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    program: ProgramId,
    pc: u32,
) {
    if quench_runtime::trace::Channel::OsrReject.on() {
        eprintln!(
            "QUENCH_JS_JIT_OSR_EXIT program={} function={} header={} pc={pc}",
            program.raw(),
            site.function,
            site.header,
        );
        // Read recovered operands only for a non-inlined activation. These
        // getters neither coerce a guest value nor allocate guest storage.
        // Raw state distinguishes index/append/capacity guards without
        // changing native exits or inventing a second guard policy.
        if region.inlining.is_none() {
            trace_element_write_exit(cx, r, site, program, pc);
        }
    }
}

/// Traces the element write a guard exit at `pc` leaves, with its key and array (`QUENCH_JS_JIT_OSR_SET_INDEX_EXIT`).
fn trace_element_write_exit(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    program: ProgramId,
    pc: u32,
) {
    // SAFETY: the lane's program and VM outlive this synchronous trace;
    // native execution has returned and restored the canonical registers.
    let body = unsafe { &*(*cx).code }.function_get(site.function as usize);
    if let Some((body, packed)) =
        body.and_then(|body| body.code.get(pc as usize).map(|packed| (body, *packed)))
    {
        let instruction = body.widened(packed);
        if quench_runtime::staged::writes_element(instruction.op()) {
            let key = r.get(instruction.register_c());
            let base = r.get(instruction.register_b());
            if let Some(array) = unsafe { vm(cx) }.heap_reads().record_array(base) {
                eprintln!(
                    "QUENCH_JS_JIT_OSR_SET_INDEX_EXIT program={} function={} header={} pc={pc} key_bits={:016x} key_number={:?} length={} capacity={}",
                    program.raw(),
                    site.function,
                    site.header,
                    key.to_bits(),
                    key.as_number(),
                    array.elements().len(),
                    array.elements().capacity(),
                );
            }
        }
    }
}

/// Runs `code`, the region of the loop of `function` over the activation with registers `r`, from
/// its header or the record `from`, where the lane admits the run (`region_admits_in_lane`); a run it
/// does not admit enters nothing, and the `RegionDecline` names why.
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
    (function, from): (u32, u32),
    (machine, program, interrupt): (*mut Vm, ProgramId, *const ExecutionInterrupt),
) -> Result<crate::compiled::RegionRun, RegionDecline> {
    // A job's frameless lane (a generator step) has no frame for the region's activation.
    if code.needs_frame() && !unsafe { &*cx }.has_frame() {
        return Err(RegionDecline::Frame);
    }
    if !region_admits_in_lane(cx, code) {
        return Ok(region_declined_run(cx, region, code));
    }
    // SAFETY: the caller's contract.
    Ok(unsafe {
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
            from,
        )
    })
}

/// The run of `code` the lane admits none of (`region_admits_in_lane`): it enters nothing. A run the
/// lane lacks room for grows it and leaves at the loop's header, so the next entry admits.
fn region_declined_run(
    cx: *mut LaneContext,
    region: &crate::compiled::LoopRegion,
    code: &crate::compiled::CompiledOsrRegion,
) -> crate::compiled::RegionRun {
    let grown = frame_holds_window_in_lane(cx, &code.calls)
        && room_prepare_in_lane(cx, code.calls.recovery_space());
    crate::compiled::RegionRun::own(if grown {
        crate::compiled::LaneExit::At(region.header as usize)
    } else {
        crate::compiled::LaneExit::Entry
    })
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
    if vm.lanes.lane_stack.has_frames() {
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
        || vm.lanes.lane_stack.has_frames()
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
    if let Some(activation) = vm.lanes.lane_stack.top_frame() {
        return activation.script().is_some_and(|script| script.environment);
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // A function none of whose records addresses a local (`CallPlan::addresses_locals`) keeps
    // none anywhere: its frame holds none, and neither its records nor its bodies read any.
    vm.call_stack
        .frames
        .get(unsafe { (*cx).frame() })
        .is_some_and(|frame| {
            code.function_get(frame.function as usize)
                .is_some_and(|body| {
                    frame.locals.len() < usize::from(body.locals)
                        && body.call_plan(code).addresses_locals
                })
        })
}
