//! dispatch_fast: loop native runs.
#![allow(unused_imports)]
use super::*;
use crate::dispatch_fast::rewrite;

#[path = "loop_native_runs/jumps.rs"]
mod jumps;
#[path = "loop_native_runs/lane_bodies.rs"]
mod lane_bodies;
pub(super) use jumps::{count_backedge, holds_edge, take_jump};
pub(crate) use lane_bodies::jit_lane_body;
pub(super) use lane_bodies::specialize_in_lane;

/// `loop_native_in_lane`'s entry and run of `region` into `entry`: how it continues, or `None`
/// where its code is awaited or its entry record cannot be built (the site notes the decline).
#[inline(always)]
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
            decline_entry(site, decline);
            return None;
        }
    };
    // The tier's state is borrowed only here, so the dispatch after it holds no borrow.
    let continuation = loop_run_in_lane(cx, r, site, region, entry, views, site.header);
    count_continuation(cx, &continuation);
    note_run_continuation(site, &continuation);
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
fn decline_entry(site: &LoopSite, decline: RegionDecline) {
    site.count_decline(decline);
    site.note_decline();
}

/// Notes a run's continuation at its site: a taken jump declines.
fn note_run_continuation(site: &LoopSite, continuation: &LoopContinuation) {
    if matches!(continuation, LoopContinuation::Jump) {
        site.note_decline();
    }
}

/// Runs `site`'s region on `r` from its `header` record, reached at `record` (the backward
/// jump, or the header itself): the entry guards, then native code, which resumes the lane
/// where control leaves the region or leaves to the general path. Once the region has code,
/// the site holds its header record, so a loop entered from outside runs natively from its
/// first iteration.
#[inline(always)]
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
        LoopContinuation::Resume(pc) => LoopAttempt::At(loop_record_at(header, site, pc)),
        LoopContinuation::Exit(pc) => exit_attempt(cx, header, site, region, pc),
        LoopContinuation::Inlined { frame, pc } => {
            inlined_attempt(cx, r, region, entry, header, site, frame, pc)
        }
        LoopContinuation::Recovered(resumed) => loop_body::loop_attempt(cx, record, resumed),
        LoopContinuation::Safepoint => {
            LoopAttempt::Leave(safepoint_at(record, header, Slot::unset()))
        }
        LoopContinuation::Callee => pending_callee_in_lane(cx),
        LoopContinuation::Completed(pc, value) => LoopAttempt::Resumed(
            return_value_general_in_lane(cx, loop_record_at(header, site, pc), value),
        ),
        LoopContinuation::Threw(pc) => {
            LoopAttempt::Leave(raised_exit_in_lane(cx, loop_record_at(header, site, pc)))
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
#[inline(always)]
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
        return LoopAttempt::Leave(exit(cx, LaneExit::At((resume) as usize)));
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
    LoopAttempt::Leave(exit(cx, LaneExit::At((inlined_activation_in_lane(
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
/// other exit counts as an arithmetic leave (`count_arithmetic_leave`) before the general path runs it.
#[inline]
fn exit_attempt(
    cx: *mut LaneContext,
    header: Ip,
    site: &LoopSite,
    region: &crate::compiled::LoopRegion,
    pc: u32,
) -> LoopAttempt {
    if loop_body::left_for_tier_up(cx, site, pc) {
        return LoopAttempt::At(loop_record_at(header, site, site.header));
    }
    count_arithmetic_leave(cx, site, pc, region.header..=region.backedge);
    LoopAttempt::Leave(exit(cx, LaneExit::At((loop_record_at(header, site, pc)) as usize)))
}

/// Counts a leave at `pc` (`LoopTier::left_at`) where it is a Number operator, whose int32
/// speculation a compilation can drop, an element read, whose observed type it can drop, an
/// element store, whose append helper it can compile, a field store, whose VM store it can call
/// (`Lowering::store_leaves`), or a capture read, whose root-held binding
/// it can read by helper; a leave at any other guard (a shape, say) widens nothing.
#[cold]
pub(super) fn count_arithmetic_leave(
    cx: *mut LaneContext,
    site: &LoopSite,
    pc: u32,
    region: std::ops::RangeInclusive<u32>,
) {
    if !region.contains(&pc) {
        return;
    }
    // SAFETY: the lane's VM is live, and nothing borrows it across the read.
    let machine = unsafe { vm(cx) };
    let counted = machine
        .programs
        .get(machine.active.program)
        .as_deref()
        .and_then(|program| {
            let body = program.function(site.function() as usize);
            body.code.get(pc as usize).and_then(|packed| {
                counted_leave(body.widened(*packed).op())
            })
        });
    match counted {
        Some((_, true)) => site.tier.borrow_mut().left_store(site.tiers, pc as usize),
        Some((read, false)) => site
            .tier
            .borrow_mut()
            .left_at(site.tiers, pc as usize, read),
        None => {}
    }
}

/// The element read and the store a leave at `op` counts (`count_arithmetic_leave`): `(reads, stores)`, for an
/// instruction a compilation can widen.
fn counted_leave(op: quench_runtime::bytecode::Op) -> Option<(bool, bool)> {
    let stores = quench_runtime::staged::stores_field(op)
        && matches!(
            op.staged(),
            Some(quench_runtime::bytecode::Decoder::Property)
        ); // what decodes to `SetField` (`decode_property`), with no decode
    (quench_runtime::staged::computes_numeric_binary(op)
        || quench_runtime::staged::reads_element(op)
        || op.stores_element()
        || stores
        || quench_runtime::staged::miss(op) == quench_runtime::staged::Miss::WalkScopes)
        .then(|| (quench_runtime::staged::reads_element(op), stores))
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
        rewrite::loop_header(site, record_row(base, header), rewrite::Rule::Install);
        rewrite::live(base, header, lane_row!(loop_header_miss), rewrite::Rule::Install);
    }
}

/// The site whose header record is at `ip` (`LoopSite::hookable`): the header's `call_link`
/// is the distance, in records, to the site's backward jump, whose operand is the site
/// (`install_loop_sites`). A held header's jump still holds it: retiring the site gives the
/// header its own handler back first (`loop_retire_in_lane`).
///
/// # Safety
/// `ip` is a held header record of a live view.
#[inline(always)]
pub(super) unsafe fn header_site_in_lane(ip: Ip) -> *const LoopSite {
    // SAFETY: the jump lies `call_link` records past its header in the same view.
    unsafe { (*ip.add(usize::from((*ip).call_link.get()))).loop_site() }
}

/// Gives a loop site that will not enter native code again its plain backward jump back,
/// so each iteration takes the jump without the site's checks.
pub(super) fn loop_retire_in_lane(cx: *mut LaneContext, ip: Ip, site: &LoopSite) {
    if refuse_warming_loop(cx, site) {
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
    rewrite::loop_header(site, RETIRED_HEADER, rewrite::Rule::Retire);
    // A retired loop enters no native code, so the loops inside it take their own regions (`LoopSite::inside_admitted_loop`).
    site.entering.set(false);
    // No site holds the header from now on, so its record, which linked this site alone, takes
    // field hints again (`holds_loop_site`).
    if site.hookable {
        unsafe { (*header).call_link.set(NO_CALL_LINK) };
    }
    unsafe {
        (*ip.cast_mut()).operand = LaneOperand { jump: site.jump };
    }
    requicken(cx, ip, jump_row::<JUMP>(true), rewrite::Rule::Retire);
    // The site kept the update before the jump from fusing with it (`install_loop_sites`
    // runs before `fuse_rows`): the plain jump takes the loader's pair fusion now.
    if site.backedge > site.header {
        refuse_fused_back_edge(cx, ip, header);
    }
}

/// Retires a hot loop no region runs, when its function is worth a body past the entry warm-up: its calls have run,
/// so their sites have linked, and its next entry runs the loop natively. A body still warming after the loop's
/// trips asked for it is refused under the body's epoch (`LoopSite::refuse_warming`): its back edges are plain jumps
/// until the epoch moves or the wait runs out, so a function whose entries do not advance costs no per-edge checks.
/// `true` where the site refused them.
fn refuse_warming_loop(cx: *mut LaneContext, site: &LoopSite) -> bool {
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
    specialize_in_lane(
        cx,
        own,
        site.function,
        true,
        &[],
        Some((site.span(), site.body_iterations())),
    );
    // A body the model priced with the loop's work and found unpaid gains nothing from the loop asking
    // again: the loop retires to its plain jump, which costs no countdown per back edge (TOD-2062).
    if own.warming() && !own.body_unpaid() {
        site.refuse_warming(own, site.tiers.loops.warmup_taken);
        return true;
    }
    false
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
        requicken(cx, header, plain, rewrite::Rule::Retire);
    }
    // SAFETY: the record before the backedge is the loop body's, in the same view as the jump.
    let update = unsafe { ip.sub(1) };
    if let Some((fused, mode)) = update_fusion(unsafe { (*cx).base }, unsafe { &*update }, unsafe { &*ip }) {
        // SAFETY: the record is the running view's, on this thread; its handler is requickened next.
        unsafe { (*update.cast_mut()).mode = mode };
        requicken(cx, update, fused, rewrite::Rule::Fuse);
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
        { quench_runtime::staged::INC_DEC_ROW },
        { quench_runtime::staged::JUMP_ROW },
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
    is_row::<{ quench_runtime::staged::INC_DEC_ROW }>(kind).then(|| record.imm() != 0)
}

pub(super) fn loop_release_header_in_lane(base: Ip, header: Ip, site: &LoopSite) {
    let held = rewrite::loop_header_take(site, rewrite::Rule::Retire);
    if held.kind() != RowKind::NONE && held.kind() != RETIRED_HEADER.kind() {
        // SAFETY: the validated site owns this record on the view `base` starts, on this thread.
        unsafe { rewrite::live(base, header, held, rewrite::Rule::Retire) };
    }
}

/// Counts what a loop run came to: in the VM's tier events, and under `QUENCH_TRACE=js-jit` in the report's.
pub(super) fn count_continuation(cx: *mut LaneContext, continuation: &LoopContinuation) {
    use crate::compiled::base_region::{Event as Region, count};
    let (region, tier) = match continuation {
        LoopContinuation::Jump | LoopContinuation::Compiling => (Region::Declined, None),
        LoopContinuation::Exit(_)
        | LoopContinuation::Inlined { .. }
        | LoopContinuation::Recovered(_)
        | LoopContinuation::Safepoint
        | LoopContinuation::Callee
        | LoopContinuation::Threw(_) => (Region::Left, Some(Event::OsrLeft)),
        LoopContinuation::Resume(_) | LoopContinuation::Completed(..) => {
            (Region::Entered, Some(Event::OsrEntered))
        }
    };
    count(region);
    if let Some(event) = tier {
        unsafe { vm(cx) }.programs.tier_events().record(event);
    }
}
