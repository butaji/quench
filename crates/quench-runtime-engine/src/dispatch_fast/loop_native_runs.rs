//! dispatch_fast: loop native runs.
use super::*;
use crate::dispatch_fast::rewrite;

#[path = "loop_native_runs/jumps.rs"]
mod jumps;
#[path = "loop_native_runs/lane_bodies.rs"]
mod lane_bodies;
pub(super) use jumps::{count_backedge, holds_edge, take_jump};
pub(crate) use lane_bodies::jit_lane_body;
pub(super) use lane_bodies::{serve_keyed_demands, specialize_in_lane};

/// `loop_native_in_lane`'s entry and run of `region` into `entry`: how it continues, or `None`
/// where its code is awaited or its entry record cannot be built (the site notes the decline).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn loop_run_native_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    entry: &mut crate::compiled::LoopEntry,
) -> Option<LoopContinuation> {
    let wait = {
        let mut tier = site.tier.borrow_mut();
        tier.awaits_code(unsafe { vm(cx) }, site)
            .then(|| tier.take_wait())
    };
    if let Some(wait) = wait {
        skip_awaited_entries(site, wait);
        return None;
    }
    let views = match loop_entry_checked_in_lane(cx, r, region, entry) {
        Ok(views) => views,
        Err(decline) => {
            decline_entry(site, region, decline);
            return None;
        }
    };
    // The tier's state is borrowed only here, so the dispatch after it holds no borrow.
    let continuation = loop_run_in_lane(cx, r, site, region, entry, views, site.header);
    count_continuation(cx, region, &continuation);
    note_run_continuation(site, region, &continuation);
    Some(continuation)
}

/// The back edges of an awaited region run the header untried (`skips_entry`) rather than each paying the whole
/// entry attempt (~200 Ir) to count the wait down.
#[cold]
#[inline(never)]
fn skip_awaited_entries(site: &LoopSite, wait: u32) {
    site.skipped_entries.set(wait);
    site.count_decline(RegionDecline::Awaiting);
}

/// A region whose entry record cannot be built declines, and the site notes the decline.
#[cold]
#[inline(never)]
fn decline_entry(site: &LoopSite, region: &crate::compiled::LoopRegion, decline: RegionDecline) {
    site.count_decline(decline);
    site.note_decline(region);
}

/// Notes a run's continuation at its site: a taken jump declines.
fn note_run_continuation(site: &LoopSite, region: &crate::compiled::LoopRegion, continuation: &LoopContinuation) {
    if matches!(continuation, LoopContinuation::Jump) {
        site.note_decline(region);
    }
}

/// Runs `site`'s region on `r` from its `header` record, reached at `record` (the backward
/// jump, or the header itself): the entry guards, then native code, which resumes the lane
/// where control leaves the region or leaves to the general path. Once the region has code,
/// the site holds its header record, so a loop entered from outside runs natively from its
/// first iteration.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn loop_native_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    record: Ip,
    header: Ip,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
) -> LoopAttempt {
    if site.skips_entry() {
        return LoopAttempt::Declined;
    }
    // The view's first record, read before native code runs, which may leave the context naming
    // another view's.
    // SAFETY: `cx` is the running lane's context.
    let base = unsafe { (*cx).base };
    // The record is filled where it lives, so its words are neither cleared nor copied.
    let mut entry = crate::compiled::LoopEntry::new();
    let Some(continuation) = loop_run_native_in_lane(cx, r, site, region, &mut entry) else {
        return LoopAttempt::Declined;
    };
    // SAFETY: `cx` is the running lane's context, whose base holds `header`.
    loop_hold_header_in_lane(base, header, site);
    continuation_attempt(cx, r, record, header, site, region, &entry, continuation)
}

/// The record of instruction `pc` of `site`'s loop, in the lane view where `header` is the loop's header record.
fn loop_record_at(header: Ip, site: &LoopSite, pc: u32) -> Ip {
    // SAFETY: the region carries its validated header and latch PCs, and every instruction
    // record remains contiguous in this lane view.
    unsafe { header.offset(pc as isize - site.header as isize) }
}

/// How the attempt at `record` leaves after a run that continued as `continuation`: the record it resumes at, or
/// the one it leaves to the general path, the callee's activation or the raised exception.
#[inline]
fn continuation_attempt(
    cx: *mut LaneContext,
    r: Registers,
    record: Ip,
    header: Ip,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    entry: &crate::compiled::LoopEntry,
    continuation: LoopContinuation,
) -> LoopAttempt {
    match continuation {
        LoopContinuation::Jump | LoopContinuation::Compiling => LoopAttempt::Declined,
        LoopContinuation::Recovered(resumed) => loop_body::loop_attempt(cx, record, resumed),
        LoopContinuation::Safepoint => {
            LoopAttempt::leave(safepoint_at(site.rows.effect.resume(record, header), header, Slot::unset()))
        }
        LoopContinuation::Exit(exit) => {
            exit_attempt_of(cx, r, (record, header), (site, region, entry), exit)
        }
    }
}

/// How the attempt leaves after the native run left at `exit`: a guard inside the loop is executed by the general
/// path, the jump past it resumes the lane at its record, and the other leaves continue as their own run does.
fn exit_attempt_of(
    cx: *mut LaneContext,
    r: Registers,
    (record, header): (Ip, Ip),
    (site, region, entry): (&LoopSite, &crate::compiled::LoopRegion, &crate::compiled::LoopEntry),
    exit: crate::compiled::LaneExit,
) -> LoopAttempt {
    use crate::compiled::LaneExit;
    match exit {
        LaneExit::At(pc) if exit.is_guard_of(region) => exit_attempt(cx, header, site, pc as u32),
        LaneExit::At(pc) => LoopAttempt::At(loop_record_at(header, site, pc as u32)),
        LaneExit::Inlined { frame, pc } => {
            inlined_attempt(cx, r, region, entry, header, site, frame, pc)
        }
        LaneExit::Retired { pc, value } => {
            loop_body::loop_attempt(cx, record, retired_at_in_lane(cx, r, pc, value))
        }
        LaneExit::Callee => pending_callee_in_lane(cx),
        LaneExit::Returned { pc, value } => loop_body::loop_attempt(
            cx, record, LaneBodyLeft::Completed(loop_record_at(header, site, pc as u32), value),
        ),
        LaneExit::Threw { pc } => loop_body::loop_attempt(
            cx, record, LaneBodyLeft::Raised(loop_record_at(header, site, pc as u32)),
        ),
        LaneExit::Entry | LaneExit::Stub | LaneExit::Terminated => {
            unreachable!("handled before the run paid")
        }
    }
}

/// Where the lane continues after the region's call left with its callee's activation pending
/// (`body_activate_in_lane` set the activation and its resume record before the region left).
/// A callee pending at its first record runs in this lane, as an interpreted call's activation
/// does: the general driver would run nothing the lane cannot, so the region's leave is no lane
/// exit and no activation becomes a frame (a lane exit materializes only the frames the general
/// driver runs next). Its return pops to the caller's post-call record in the lane. A resume
/// record anywhere else (a nested run that left for the general path) leaves the lane there.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn pending_callee_in_lane(cx: *mut LaneContext) -> LoopAttempt {
    // SAFETY: the running lane's context, which the call's push made the callee's.
    let (resume, base, registers, acc) = unsafe {
        (
            (*cx).callee.callee_resume,
            (*cx).base,
            (*cx).registers,
            (*cx).callee.callee_acc,
        )
    };
    let (record, _) = exited(cx, resume);
    if record != base {
        return LoopAttempt::leave(exit(cx, LaneExit::At((resume) as usize)));
    }
    let mut carried = Carried::script(cx);
    carried.acc = Slot::of(acc);
    LoopAttempt::Resumed(Resumed::At(registers, record, carried))
}

/// The attempt for a run that left the region into inlined frame `frame` at callee `pc`: the frame's activation
/// runs the general path from there.
#[inline]
fn inlined_attempt(
    cx: *mut LaneContext,
    r: Registers,
    region: &crate::compiled::LoopRegion,
    entry: &crate::compiled::LoopEntry,
    header: Ip,
    site: &LoopSite,
    frame: usize,
    pc: u32,
) -> LoopAttempt {
    let frame = region.inlining.as_ref().expect("an inlining region").frames[frame];
    LoopAttempt::leave(exit(cx, LaneExit::At((inlined_activation_in_lane(
        cx,
        r,
        region,
        entry,
        frame,
        loop_record_at(header, site, frame.call),
        pc,
    )) as usize)))
}

/// The attempt for a run that exits the region at `pc`: a loop left for a tier-up resumes at its header, and any
/// other exit runs the general path at `pc`.
#[inline]
fn exit_attempt(cx: *mut LaneContext, header: Ip, site: &LoopSite, pc: u32) -> LoopAttempt {
    // SAFETY: `cx` is the running lane's context, as `exit` below requires.
    if unsafe { loop_body::left_for_tier_up(cx, site, pc) } {
        return LoopAttempt::At(loop_record_at(header, site, site.header));
    }
    LoopAttempt::leave(exit(cx, LaneExit::At(loop_record_at(header, site, pc) as usize)))
}

/// Gives `site` its `header` record (`LoopSite::hookable`) once its region has code: the
/// record runs `loop_header_miss`, and the site keeps the record's own row.
pub(super) fn loop_hold_header_in_lane(base: Ip, header: Ip, site: &LoopSite) {
    // A retired site (`RETIRED_HEADER`) never holds its header again: its jump record is a plain
    // jump and the header's `call_link` a field hint, so `header_site_in_lane` would read garbage.
    if !site.hookable
        || site.header_row.get().kind() != RowKind::NONE
        || !site.tier.borrow().is_published()
    {
        return;
    }
    // SAFETY: as `requicken_at`: the record lives in an `UnsafeCell` of the view `base` starts.
    unsafe {
        rewrite::loop_header(site, record_row(base, header), crate::dispatch_fast::rewrite::Why::INSTALL.rule());
        rewrite::live(base, header, lane_row!(loop_header_miss), crate::dispatch_fast::rewrite::Why::INSTALL.rule());
    }
}

pub(super) use quench_runtime::vm::engine_types::loop_header_site as header_site_in_lane;

/// Gives a loop site that will not enter native code again its plain backward jump back,
/// so each iteration takes the jump without the site's checks.
pub(super) fn loop_retire_in_lane(cx: *mut LaneContext, ip: Ip, site: &LoopSite) {
    if refuse_warming_loop(cx, ip, site) {
        return;
    }
    // SAFETY: as `requicken`: the record lives in an `UnsafeCell` of the running view, and
    // the jump reads its distance from the operand, which the site kept (`LoopSite::jump`).
    // A header record the site holds gets its own handler back.
    let header = unsafe { ip.byte_offset(site.jump) };
    // SAFETY: `cx` is the running lane's context, whose base holds `header`.
    loop_release_header_in_lane(unsafe { (*cx).base }, header, site);
    // A run of this site still on the stack (a native attempt that retired it) must not hold
    // the header again on its way out (`loop_hold_header_in_lane`).
    rewrite::loop_header(site, RETIRED_HEADER, rewrite::Why::RETIRE.rule());
    // A retired loop enters no native code, so the loops inside it take their own regions (`LoopSite::inside_admitted_loop`).
    site.entering.set(false);
    // No site holds the header from now on: its `call_link`, which linked this site alone, names none.
    if site.hookable {
        unsafe { (*header).call_link.set(NO_CALL_LINK) };
    }
    unsafe {
        (*ip.cast_mut()).operand = LaneOperand { jump: site.jump };
    }
    requicken(cx, ip, site.rows.plain, rewrite::Why::RETIRE);
    // The site kept the update before the jump from fusing with it (`install_loop_sites`
    // runs before `fuse_rows`): the plain jump takes the loader's pair fusion now.
    if site.backedge > site.header {
        refuse_fused_back_edge(cx, ip, header);
    }
}

/// Retires a hot loop no region runs, when its function is worth a body past the entry warm-up: its calls have run,
/// so their sites have linked, and its next entry runs the loop natively. A body still warming after the loop's
/// trips asked for it is refused under the body's epoch (`refuse_jump_in_lane`): its back edge is a plain jump until
/// the body's state moves (`relink_refused_jumps`), so a refused site costs no per-edge check. `true` where the site refused.
fn refuse_warming_loop(cx: *mut LaneContext, ip: Ip, site: &LoopSite) -> bool {
    // SAFETY: the program's views outlive the lane run.
    if !unsafe { vm(cx) }.programs.js_jit_lane_methods_enabled() {
        return false;
    }
    let Some(own) = unsafe { &*(*cx).views }
        .get(site.function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
    else {
        return false;
    };
    specialize_in_lane(cx, own, site.function, &[], true);
    // A body the model priced with the loop's work and found unpaid gains nothing from the loop asking
    // again: the loop retires to its plain jump, which costs no countdown per back edge (TOD-2062).
    if own.awaiting_body() && !own.body_unpaid() {
        refuse_jump_in_lane(cx, ip, site, own);
        return true;
    }
    false
}

/// Refuses `site`'s compile under the body's current epoch: its back edge at `ip` becomes the plain jump, and the
/// view keeps the edge so `relink_refused_jumps` restores the loop row once the body's state moves.
fn refuse_jump_in_lane(cx: *mut LaneContext, ip: Ip, site: &LoopSite, own: &LaneView) {
    // SAFETY: `cx` is the running lane's context, whose base is the first record of the view holding `ip`.
    let base = unsafe { (*cx).base };
    own.tier().refused_jumps.borrow_mut().push((base, ip));
    // SAFETY: `ip` is the site's backward jump record of the running view; its operand is the jump's distance.
    unsafe { (*ip.cast_mut()).operand = LaneOperand { jump: site.jump } };
    // SAFETY: as `requicken_at`: `base` starts the view that holds `ip`.
    unsafe { requicken_at(base, ip, site.rows.plain, rewrite::Why::RETIRE) };
}

/// Relinks each refused back edge of a view, whose body state moved, to its loop row, so its site asks the compile
/// again (`refuse_jump_in_lane`). Called where the view's epoch moves (`LaneView::bump_body_epoch`).
pub(crate) fn relink_refused_jumps(jumps: Vec<(Ip, Ip)>) {
    for (base, ip) in jumps {
        // SAFETY: each pair is a back edge of the view whose first record is `base`, which holds the site's records;
        // the record's `mode` still names its site, which the plain row leaves unread.
        let site = unsafe { (*ip).loop_site() };
        unsafe { requicken_at(base, ip, site.rows.site, crate::dispatch_fast::rewrite::Why::INSTALL) };
    }
}

/// Retires the fusion of a retired loop's forward-written back edge at `ip` to its header at `header`:
/// the header's comparison goes back to its plain row, and the update before the back edge fuses again.
fn refuse_fused_back_edge(cx: *mut LaneContext, ip: Ip, header: Ip) {
    // A header comparison that ran while the site held its loop took its formed instance (`row_jump`):
    // it goes back to its plain row (and its record's `mode` to the zero of an unfused record), as the
    // loader's `fuse_rows` saw it.
    // SAFETY: the header is a record of the running view, on this thread.
    let kind = unsafe { record_kind((*cx).base, header) };
    if let Some(plain) = lane_frame::unformed_compare_jump(kind) {
        unsafe { (*header.cast_mut()).mode = 0 };
        requicken(cx, header, plain, rewrite::Why::RETIRE);
    }
    // SAFETY: the record before the backedge is the loop body's, in the same view as the jump.
    let update = unsafe { ip.sub(1) };
    if let Some((fused, mode)) = update_fusion(unsafe { (*cx).base }, unsafe { &*update }, unsafe { &*ip }) {
        // SAFETY: the record is the running view's, on this thread; its handler is requickened next.
        unsafe { (*update.cast_mut()).mode = mode };
        requicken(cx, update, fused, crate::dispatch_fast::rewrite::Why::FUSE);
    }
}

/// The handler of the `IncDec` record `update` that the record `jump` follows, where `jump` is an
/// unconditional jump: the generated pair of `IncDec` and `Jump` (`fused_row`, the `staged::FUSED_ROWS`
/// entry of that pair, `FUSED_PLAIN`). `None` for any other pair. A loop site that retires
/// (`refuse_fused_back_edge`) fuses by it, so a declined loop runs what the interpreter's own does.
///
/// Returns the row and the record's `mode` word (`target_word`), which the caller writes with it. `update` and
/// `jump` are records of the view whose first record is `base`.
pub(super) fn update_fusion(
    base: Ip,
    update: &LaneInstruction,
    jump: &LaneInstruction,
) -> Option<(LaneRow, u64)> {
    update_direction(base, update)?;
    // SAFETY: `jump` is a record of the view whose first record is `base`.
    let jump_kind = unsafe { record_kind(base, jump) };
    let backward = match jump_kind {
        kind if kind == jump_row::<JUMP>(true).kind() => true,
        kind if kind == jump_row::<JUMP>(false).kind() => false,
        _ => return None,
    };
    let pair = lane_frame::fused_row::<
        { quench_runtime::bytecode::index::INC_DEC },
        { quench_runtime::bytecode::index::JUMP },
        { quench_runtime::staged::FUSED_PLAIN },
    >(backward);
    Some((pair, target_word(jump)))
}

/// The `mode` word of a `FUSED_ROWS` pair record whose second row is the jump `jump`:
/// its direction (`MODE_BACKWARD` where the jump's distance is not positive, as `fused_rows` reads it).
fn target_word(jump: &LaneInstruction) -> u64 {
    if jump.jump() <= 0 {
        quench_runtime::staged::MODE_BACKWARD
    } else {
        0
    }
}

/// Whether `record`, an `IncDec` running its row (`generated_row`), decrements (its immediate flag);
/// `None` for any other record. `record` is a record of the view whose first record is `base`.
fn update_direction(base: Ip, record: &LaneInstruction) -> Option<bool> {
    // SAFETY: `record` is a record of the view whose first record is `base`.
    let kind = unsafe { record_kind(base, record) };
    is_row::<{ quench_runtime::bytecode::index::INC_DEC }>(kind).then(|| record.imm() != 0)
}

pub(super) fn loop_release_header_in_lane(base: Ip, header: Ip, site: &LoopSite) {
    let held = rewrite::loop_header_take(site, rewrite::Why::RETIRE.rule());
    if held.kind() != RowKind::NONE && held.kind() != RETIRED_HEADER.kind() {
        // SAFETY: the validated site owns this record on the view `base` starts, on this thread.
        unsafe { rewrite::live(base, header, held, rewrite::Why::RETIRE.rule()) };
    }
}

/// Counts what a loop run came to: in the VM's tier events, and under `QUENCH_TRACE=js-jit` in the report's.
pub(super) fn count_continuation(
    cx: *mut LaneContext,
    region: &crate::compiled::LoopRegion,
    continuation: &LoopContinuation,
) {
    use crate::compiled::base_region::{Event as Region, count};
    let (event, tier) = match continuation {
        LoopContinuation::Jump | LoopContinuation::Compiling => (Region::Declined, None),
        LoopContinuation::Exit(exit) if exit.resumes_past(region) => {
            (Region::Entered, Some(Event::OsrEntered))
        }
        LoopContinuation::Exit(_) | LoopContinuation::Recovered(_) | LoopContinuation::Safepoint => {
            (Region::Left, Some(Event::OsrLeft))
        }
    };
    count(event);
    if let Some(event) = tier {
        unsafe { vm(cx) }.programs.tier_events().record(event);
    }
}
