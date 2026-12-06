//! dispatch_fast: loop native runs.
#![allow(unused_imports)]
use super::*;

/// The edge a decided comparison takes: the jump is taken where it fails.
#[inline(always)]
pub(super) const fn holds_edge(holds: bool) -> quench_runtime::staged::Edge {
    if holds {
        quench_runtime::staged::Edge::Following
    } else {
        quench_runtime::staged::Edge::Target
    }
}

/// The tests the general loop decides past Number comparison without running guest code:
/// identity equality, an ordinary `instanceof`, BigInt order, and the truth of a Number
/// operator's result.
/// Out of line, so the comparison handlers keep their Number path's shape.
#[cold]
#[inline(never)]
pub(super) fn relation_other(operator: u32, left: Value, right: Value) -> Option<bool> {
    let vm = unsafe { vm(context_in_lane()) };
    // A nullish value is unequal to every Number under both loose and strict equality.
    // The Number/nullish pair cannot invoke conversion hooks or `document.all`; keep this
    // check in the shared cold fallback so it does not enlarge each hot comparison handler.
    if operator <= STRICT_INEQUALITY_OPERATOR
        && ((left.is_null() || left.is_undefined()) && right.as_number().is_some()
            || (right.is_null() || right.is_undefined()) && left.as_number().is_some())
    {
        return Some(matches!(operator, 1 | STRICT_INEQUALITY_OPERATOR));
    }
    // An ordering operator (`<`, `<=`, `>`, `>=`) is decided by its operand pair alone: the
    // membership, prototype and identity tests below never answer it.
    // `==` and `===` share `Equal` (`NumberRelation::from_operator`), which is no ordering: they take
    // the identity and string tests below.
    if quench_runtime::vm::operations::NumberRelation::from_operator(operator).is_some_and(
        |relation| {
            !matches!(
                relation,
                quench_runtime::vm::operations::NumberRelation::Equal
                    | quench_runtime::vm::operations::NumberRelation::NotEqual
            )
        },
    ) {
        return vm
            .string_relation(operator, left, right)
            .or_else(|| vm.bigint_relation(operator, left, right))
            .or_else(|| vm.primitive_comparison(operator, left, right))
            .or_else(|| vm.number_binary(operator, left, right)?.truthiness());
    }
    vm.instanceof_truthy(operator, left, right)
        .or_else(|| vm.plain_in(operator, left, right))
        .or_else(|| vm.identity_equality(operator, left, right))
        .or_else(|| vm.string_relation(operator, left, right))
        // A test of an arithmetic or bitwise result (`if (flags & MASK)`): the Number
        // operator's value, whose ToBoolean runs no guest code.
        .or_else(|| vm.bigint_relation(operator, left, right))
        // The remaining primitive pairs, whose conversions are pure: `undefined > 5`,
        // `flag == 1`, `"3" == 3`.
        .or_else(|| vm.primitive_comparison(operator, left, right))
        .or_else(|| vm.number_binary(operator, left, right)?.truthiness())
}

/// A taken jump. Backward jumps, the only ones that close a loop, are
/// safepoints: they leave the lane when a collection is due; forward jumps
/// dispatch directly. Every jump's direction is fixed when the view is
/// derived. Leaving hands the whole instruction to the general path, so
/// `commit`, the register write the instruction makes before its jump,
/// applies only when the lane takes the jump itself.
#[inline(always)]
pub(super) fn take_jump(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    backward: bool,
    view: Carried,
    commit: Option<(u16, Value)>,
) -> Resumed {
    let jump = unsafe { (*ip).jump() };
    // SAFETY: the view records the distance to a validated jump target.
    let target = unsafe { ip.byte_offset(jump) };
    // The backward edge spends fuel through the run's context the handler already holds
    // (`script_fuel_out`): a decrement of `LaneContext::fuel` and a branch, with no
    // thread-local load of the counter's address (`fuel_out`).
    if backward && script_fuel_out(cx) {
        return Resumed::Exit(match commit {
            None => safepoint_at(ip, target, view.acc),
            Some((register, value)) => safepoint_writing(r, ip, target, view.acc, register, value),
        });
    }
    if let Some((register, value)) = commit {
        r.set(register, value);
    }
    Resumed::At(r, target, view)
}

/// Count one backward jump of a crediting run (`LaneContext::backedges_left`); at the budget's
/// end, credit the running Wasm function with one interpreter entry for the loop work
/// (`ProgramStore::note_wasm_tier_backedges`) and refill it. A function entered once and
/// looping hot (JetStream's tsf and zlib) then promotes at its next entry, as one called often
/// does.
pub(super) fn count_backedge(cx: *mut LaneContext) {
    // SAFETY: called from `safepoint_at` with the run's context.
    let Some(left) = (unsafe { (*cx).backedges_left }) else {
        return;
    };
    if let Some(left) = left.checked_sub(1) {
        unsafe { (*cx).backedges_left = Some(left) };
        return;
    }
    let machine = unsafe { vm(cx) };
    let program = unsafe { (*cx).program };
    let function = machine.lane_stack.top_frame().map_or_else(
        || machine.frames[unsafe { (*cx).frame() }].function,
        |activation| activation.function(),
    );
    machine.programs.note_wasm_tier_backedges(program, function);
    unsafe { (*cx).backedges_left = Some(machine.programs.tiers().wasm.backedges_per_entry) };
}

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
        // The code is compiling: the back edges until the next look run the header untried
        // (`skips_entry`) rather than each paying the whole entry attempt (~200 Ir) to count
        // the wait down.
        site.skipped_entries.set(wait);
        site.count_decline(RegionDecline::Awaiting);
        return None;
    }
    let views = match loop_entry_checked_in_lane(cx, r, region, entry) {
        Ok(views) => views,
        Err(decline) => {
            site.count_decline(decline);
            site.note_decline();
            return None;
        }
    };
    // The tier's state is borrowed only here, so the dispatch after it holds no borrow.
    let continuation = loop_run_in_lane(cx, r, site, region, entry, views, site.header);
    count_continuation(cx, &continuation);
    if quench_runtime::fallback::on() {
        crate::compiled::fallback_sites::loop_left(cx, site, &continuation);
    }
    if matches!(continuation, LoopContinuation::Jump) {
        site.note_decline();
    }
    Some(continuation)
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
    // SAFETY: the region carries its validated header and latch PCs, and every instruction
    // record remains contiguous in this lane view.
    let at = |pc: u32| unsafe { header.offset(pc as isize - site.header as isize) };
    if site.skips_entry() {
        return LoopAttempt::Declined;
    }
    // The record is filled where it lives, so its words are neither cleared nor copied.
    let mut entry = crate::compiled::LoopEntry::new();
    let Some(continuation) = loop_run_native_in_lane(cx, r, site, region, &mut entry) else {
        return LoopAttempt::Declined;
    };
    loop_hold_header_in_lane(header, site);
    match continuation {
        LoopContinuation::Jump | LoopContinuation::Compiling => LoopAttempt::Declined,
        LoopContinuation::Resume(pc) => LoopAttempt::At(at(pc)),
        LoopContinuation::Exit(pc) if loop_body::left_for_tier_up(cx, site, pc) => {
            LoopAttempt::At(at(site.header))
        }
        LoopContinuation::Exit(pc) => {
            count_arithmetic_leave(cx, site, pc, region.header..=region.backedge);
            LoopAttempt::Leave(exit(at(pc)))
        }
        LoopContinuation::Inlined { frame, pc } => {
            let frame = region.inlining.as_ref().expect("an inlining region").frames[frame];
            LoopAttempt::Leave(exit(inlined_activation_in_lane(
                cx,
                r,
                region,
                &entry,
                frame,
                at(frame.call),
                pc,
            )))
        }
        LoopContinuation::Recovered(resumed) => loop_body::loop_attempt(cx, record, resumed),
        LoopContinuation::Safepoint => {
            LoopAttempt::Leave(safepoint_at(record, header, Slot::unset()))
        }
        LoopContinuation::Callee => pending_callee_in_lane(cx),
        LoopContinuation::Completed(pc, value) => {
            LoopAttempt::Resumed(return_value_general_in_lane(cx, at(pc), value))
        }
        LoopContinuation::Threw(pc) => LoopAttempt::Leave(raised_exit_in_lane(cx, at(pc))),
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
            (*cx).callee_resume,
            (*cx).base,
            (*cx).registers,
            (*cx).callee_acc,
        )
    };
    let (record, _) = exited(resume);
    if record != base {
        return LoopAttempt::Leave(exit(resume));
    }
    let mut carried = Carried::script(cx);
    carried.acc = Slot::of(acc);
    LoopAttempt::Resumed(Resumed::At(registers, record, carried))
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
        .get(machine.active_program)
        .as_deref()
        .and_then(|program| {
            let body = program.function(site.function() as usize);
            body.code.get(pc as usize).and_then(|packed| {
                let instruction = body.widened(*packed);
                let op = instruction.op();
                crate::compiled::base_region::leave(site.function(), pc, op);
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

/// Gives `site` its `header` record (`LoopSite::hookable`) once its region has code: the
/// record runs `loop_header_miss`, and the site keeps the record's own handler.
pub(super) fn loop_hold_header_in_lane(header: Ip, site: &LoopSite) {
    // A retired site (`RETIRED_HEADER`) never holds its header again: its jump record is a plain
    // jump and the header's `call_link` a field hint, so `header_site_in_lane` would read garbage.
    if !site.hookable || !site.header_handler.get().is_null() || !site.tier.borrow().is_published()
    {
        return;
    }
    // SAFETY: as `requicken`: the record lives in an `UnsafeCell` of the running view.
    unsafe {
        site.header_handler.set((*header).handler);
        (*header.cast_mut()).handler = loop_header_miss as Handler as *const ();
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

/// Counts an entry of `function`'s lane activation toward its lane body (`own`), or, `now`,
/// specializes it at once, from the targets and callees the program's views hold now. Whether the body
/// is still warming or specialized (`LaneView::specialize_lane_body`).
pub(super) fn specialize_in_lane(
    cx: *mut LaneContext,
    own: &LaneView,
    function: u32,
    now: bool,
    parameters: &[Value],
    looped: Option<(u64, u64)>,
) -> bool {
    if !now && own.counted_between_attempts(false) {
        return true;
    }
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // The entry activation's array parameters, sampled: a lane body's loops read them typed (`observed_reads`).
    // Where the body comes from is the specializer's decision (`admission::route_for_lane`): an ahead image (the
    // ladder's first body, no warm-up; one that left too often `respecializes` on the JIT's route), the stencil
    // tier at once, a wait for callees still compiling, or the lane body tier.
    let base_only = true;
    let ahead_image = !own.respecializes()
        && code.kind != quench_runtime::bytecode::ProgramKind::Wasm
        && vm
            .programs
            .ahead_images(unsafe { (*cx).program }, code)
            .is_some();
    if crate::compiled::admission::route_for_lane(crate::compiled::admission::LaneRouteFacts {
        ahead_image,
        base_only,
        callees_compiling: false,
    }) == crate::compiled::admission::LaneRoute::Ahead
    {
        return install_ahead_in_lane(cx, own, function, code, vm);
    }
    // The JIT's routes link only into a binary whose runtimes it serves (`jit_routes`): without
    // them, a function with no ahead image declines its lane body, as under `--no-jit`.
    let jit = crate::jit_routes::jit().map(|routes| routes.lane);
    let specialize = |work: crate::compiled::LaneBodyWork| {
        jit.map_or(crate::compiled::LaneBodyOutcome::Declined, |jit| {
            jit(cx, own, function, parameters, looped, work)
        })
    };
    let published = own.entry_published();
    let warming = if now {
        own.specialize_lane_body_now(body_entry_row(), looped.is_some(), specialize);
        own.body_view_in_lane().is_some()
    } else {
        own.specialize_lane_body(body_entry_row(), false, specialize)
    };
    // Every cell body is published here (`tier_machine::publish` from `specialized`): the
    // proved calls of the view, which skip the cell body, lose their proof.
    if !published && own.entry_published() {
        unsafe { super::vm(cx) }.unprove_view_entries(own);
    }
    warming
}

/// Installs `function`'s ahead-image lane body at entry, claiming its prologue for the tier when none is held
/// (`specialize_in_lane`).
fn install_ahead_in_lane(
    cx: *mut LaneContext,
    own: &LaneView,
    function: u32,
    code: &ResidualProgram,
    vm: &mut Vm,
) -> bool {
    // An image body takes a claimed prologue, whichever entry reached it first: its entry reads the function there.
    if let Some(body) = code.function_get(function as usize)
        && unsafe { (*own.prologue.get()).handler }.is_null()
    {
        own.claim_for_tier(tier_prologue_row(), function, body.params, !body.is_arrow);
    }
    let published = own.entry_published();
    let quick_ir =
        crate::compiled::ahead_images::ahead_quick_ir(vm.programs.tiers(), code, function);
    let installed = own.install_ahead_lane_body(body_entry_row(), quick_ir, || {
        crate::compiled::admission::ahead_unit(function)
            .and_then(|unit| vm.install_ahead_body(unit, code, function, None, &[]))
    });
    if !published && own.entry_published() {
        unsafe { super::vm(cx) }.unprove_view_entries(own);
    }
    installed
}

/// Works toward `function`'s lane body on the JIT's routes: the stencil tier, a wait for callees
/// still compiling, or the lane body tier (`admission::route_for_lane`).
pub(crate) fn jit_lane_body(
    cx: *mut LaneContext,
    own: &LaneView,
    function: u32,
    parameters: &[Value],
    looped: Option<(u64, u64)>,
    work: crate::compiled::LaneBodyWork<'_>,
) -> crate::compiled::LaneBodyOutcome {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let diagnostics = vm.programs.js_jit_diagnostics_enabled();
    let base_only = true;
    let work = with_looped(work, looped);
    let direct = |vm: &Vm| {
        code.function_get(function as usize)
            .map(|body| direct_callees_in_lane(vm, own, function, code, body))
            .unwrap_or_default()
    };
    let starting = matches!(work, crate::compiled::LaneBodyWork::Start { .. });
    // A start under the lane body tier waits for callees still compiling (`body_tier_in_lane::callees_compiling`).
    let base_first = base_first_start(own, vm, starting);
    let callees_compiling =
        callees_compiling_start(vm, own, code, function, starting, base_only, base_first);
    match crate::compiled::admission::route_for_lane(crate::compiled::admission::LaneRouteFacts {
        ahead_image: false,
        base_only: base_only || base_first,
        callees_compiling,
    }) {
        // `--b-jit` stitches its body at once: it calls the callees its sites recorded by their entries and waits for none.
        crate::compiled::admission::LaneRoute::Base => {
            if let Some(outcome) = base_route(
                vm, code, function, parameters, own, &work, base_first, &direct,
            ) {
                return outcome;
            }
        }
        crate::compiled::admission::LaneRoute::Deferred => {
            return crate::compiled::LaneBodyOutcome::Deferred;
        }
        crate::compiled::admission::LaneRoute::Ahead => {
            unreachable!("an ahead image's program returned above")
        }
        crate::compiled::admission::LaneRoute::Lane => {}
    }
    let started: Option<Vec<crate::compiled::LaneExit>> = match &work {
        crate::compiled::LaneBodyWork::Start { generic, .. } => Some(generic.to_vec()),
        _ => None,
    };
    let outcome = vm.body_work_in_lane(
        code,
        function,
        &|function, pc| unit_targets_in_lane(cx, function, pc),
        &|function, header| unit_trips_in_lane(cx, function, header),
        &|callee| callee_captures_in_lane(cx, callee),
        &direct,
        work,
        None,
    );
    if let Some(rebased) = rebase_started(
        vm, code, function, parameters, own, &started, &outcome, &direct,
    ) {
        return rebased;
    }
    note_published_body(own, function, &outcome, diagnostics);
    outcome
}

/// The base body a started body's `outcome` rebases to, where the tier model keeps the stencil tier for
/// good, or a b-jit start's u-jit compile is refused (`jit_lane_body`); `None` where the outcome stands.
fn rebase_started(
    vm: &mut Vm,
    code: &ResidualProgram,
    function: u32,
    parameters: &[Value],
    own: &LaneView,
    started: &Option<Vec<crate::compiled::LaneExit>>,
    outcome: &crate::compiled::LaneBodyOutcome,
    direct: &dyn Fn(&Vm) -> Vec<crate::compiled::DirectCandidates>,
) -> Option<crate::compiled::LaneBodyOutcome> {
    // The tier model picked b-jit for good: u-jit stays ahead of
    // b-jit, so a function it would not beat takes the stencil body, stitched at once. A body
    // promoted from b-jit whose u-jit compile is refused goes back to b-jit, never down to the lane.
    let back_to_base = matches!(
        outcome,
        crate::compiled::LaneBodyOutcome::Short
            | crate::compiled::LaneBodyOutcome::Declined
    ) && false;
    match started {
        Some(generic)
            if matches!(outcome, crate::compiled::LaneBodyOutcome::Base) || back_to_base =>
        {
            let unit = match vm.base_unit_or_outcome(code, function, parameters, own) {
                Ok(unit) => unit,
                Err(outcome) => return Some(outcome),
            };
            Some(vm.base_body_work(unit, code, function, generic, parameters, own, direct))
        }
        _ => None,
    }
}

/// The work of a start with its trips counted as the caller's `looped` (`jit_lane_body`).
fn with_looped(
    work: crate::compiled::LaneBodyWork<'_>,
    looped: Option<(u64, u64)>,
) -> crate::compiled::LaneBodyWork<'_> {
    match work {
        // A looping caller's trips pay for the body as its own iterations do (`looped`).
        crate::compiled::LaneBodyWork::Start {
            generic,
            shrinks,
            observed,
            looped: seen,
            called,
            caller,
            ..
        } => crate::compiled::LaneBodyWork::Start {
            generic,
            shrinks,
            observed,
            looped: looped.or(seen),
            called,
            caller,
        },
        poll => poll,
    }
}

/// Whether a start waits for callees still compiling (`jit_lane_body`): it is a start on the lane's own tier
/// when neither the stencil tier stands alone nor a base-first start runs.
fn callees_compiling_start(
    vm: &Vm,
    own: &LaneView,
    code: &ResidualProgram,
    function: u32,
    starting: bool,
    base_only: bool,
    base_first: bool,
) -> bool {
    starting
        && !base_only
        && !base_first
        && body_tier_in_lane::callees_compiling(vm, own, code.function_get(function as usize))
}

/// Whether a start runs on the base tier first, recording the choice in the view's history (`jit_lane_body`).
fn base_first_start(own: &LaneView, vm: &Vm, starting: bool) -> bool {
    // The default mode starts each body on the tier below u-jit: its b-jit body's completions then weigh the
    // u-jit compile over it (`LaneView::promote_base_body`), so the default is never costlier than b-jit.
    let history = own.tier().history.get();
    let base_first = starting
        && own.starts_on_base(history)
        && !vm.programs.tiers().admits_all
        && false;
    if base_first && !history.base_first {
        own.tier()
            .history
            .set(quench_runtime::vm::engine_types::LaneBodyHistory {
                base_first: true,
                ..history
            });
    }
    base_first
}

/// The base route of a start (`jit_lane_body`): the stitched body's outcome, or `None` where a base-first
/// start the stencil tier refuses goes on to the lane tier.
fn base_route(
    vm: &mut Vm,
    code: &ResidualProgram,
    function: u32,
    parameters: &[Value],
    own: &LaneView,
    work: &crate::compiled::LaneBodyWork<'_>,
    base_first: bool,
    direct: &dyn Fn(&Vm) -> Vec<crate::compiled::DirectCandidates>,
) -> Option<crate::compiled::LaneBodyOutcome> {
    let crate::compiled::LaneBodyWork::Start { generic, .. } = work else {
        unreachable!("a stencil body never compiles in the background")
    };
    match vm.base_unit_or_outcome(code, function, parameters, own) {
        Ok(unit) => Some(vm.base_body_work(unit, code, function, generic, parameters, own, direct)),
        // A body the stencil tier refuses in default starts on the tier above it, never stays in the lane.
        Err(_) if base_first => {
            own.tier()
                .history
                .set(quench_runtime::vm::engine_types::LaneBodyHistory {
                    base_first: false,
                    promoted: true,
                    ..own.tier().history.get()
                });
            None
        }
        Err(outcome) => Some(outcome),
    }
}

/// Notes a published body's compile in the body statistics, under diagnostics (`jit_lane_body`).
fn note_published_body(
    own: &LaneView,
    function: u32,
    outcome: &crate::compiled::LaneBodyOutcome,
    diagnostics: bool,
) {
    if diagnostics && let crate::compiled::LaneBodyOutcome::Published(method) = outcome {
        if let Some(method) = method.lease() {
            own.tier().body_stats.compiled(function, &method.inlined);
        }
    }
}

/// Gives a loop site that will not enter native code again its plain backward jump back,
/// so each iteration takes the jump without the site's checks.
pub(super) fn loop_retire_in_lane(cx: *mut LaneContext, ip: Ip, site: &LoopSite) {
    // A hot loop no region runs makes its function worth a body past the entry warm-up: its
    // calls have run, so their sites have linked, and its next entry runs the loop natively.
    // A body still warming after the loop's trips asked for it is refused under the body's epoch
    // (`LoopSite::refuse_warming`): its back edges are plain jumps until the epoch moves or the
    // wait runs out, so a function whose entries do not advance costs no per-edge checks.
    // SAFETY: the program's views outlive the lane run.
    if unsafe { vm(cx) }.programs.js_jit_lane_methods_enabled()
        && let Some(own) = unsafe { &*(*cx).views }
            .get(site.function as usize)
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
    {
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
            return site.refuse_warming(own, site.tiers.loops.warmup_taken);
        }
    }
    // SAFETY: as `requicken`: the record lives in an `UnsafeCell` of the running view, and
    // the jump reads its distance from the operand, which the site kept (`LoopSite::jump`).
    // A header record the site holds gets its own handler back.
    let header = unsafe { ip.byte_offset(site.jump) };
    loop_release_header_in_lane(header, site);
    // A run of this site still on the stack (a native attempt that retired it) must not hold
    // the header again on its way out (`loop_hold_header_in_lane`).
    site.header_handler.set(RETIRED_HEADER);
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
    requicken(ip, jump_row::<JUMP>(true));
    // The site kept the update before the jump from fusing with it (`install_loop_sites`
    // runs before `fuse_rows`): the plain jump takes the loader's pair fusion now, with the
    // `FUSED_TARGET` record where the header's target run holds (`update_fusion`'s `target`).
    if site.backedge > site.header {
        refuse_fused_back_edge(cx, site, ip, header);
    }
}

/// Retires the fusion of a retired loop's forward-written back edge at `ip` to its header at `header`:
/// the header's comparison goes back to its plain row, and the update before the back edge fuses again.
fn refuse_fused_back_edge(cx: *mut LaneContext, site: &LoopSite, ip: Ip, header: Ip) {
    // A header comparison that ran while the site held its loop took its formed instance (`row_jump`),
    // which no target run names: it goes back to its plain row (and its record's `mode` to the zero of an
    // unfused record), as the loader's `fuse_rows` saw it, so the back edge fuses the test again.
    // SAFETY: the header is a record of the running view, on this thread.
    if let Some(plain) = lane_frame::unformed_compare_jump(unsafe { (*header).handler }) {
        unsafe { (*header.cast_mut()).mode = 0 };
        requicken(header, plain);
    }
    // SAFETY: the record before the backedge is the loop body's, in the same view as the jump.
    let update = unsafe { ip.sub(1) };
    if let Some((fused, mode)) = update_fusion(unsafe { &*update }, unsafe { &*ip }, Some(header)) {
        // SAFETY: the record is the running view's, on this thread; its handler is requickened next.
        unsafe { (*update.cast_mut()).mode = mode };
        requicken(
            update,
            int_steps::retired_step(cx, site, update, unsafe { &*header }, fused),
        );
    }
}

pub(super) fn loop_release_header_in_lane(header: Ip, site: &LoopSite) {
    let held = site.header_handler.replace(std::ptr::null());
    if !held.is_null() && held != RETIRED_HEADER {
        // SAFETY: the validated site owns this record on the running view's thread.
        unsafe {
            (*header.cast_mut()).handler = held;
        }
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
