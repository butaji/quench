//! dispatch_fast: loop native runs' lane body specialization, on the ahead image or the JIT's routes.
use super::*;

/// Counts an entry of `function`'s lane activation toward its lane body (`own`), or, `now`,
/// specializes it at once, from the targets and callees the program's views hold now. Whether the body
/// is still warming or specialized (`LaneView::specialize_lane_body`).
pub(in crate::dispatch_fast) fn specialize_in_lane(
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
    if lane_takes_ahead_image(cx, own, code, vm) {
        return install_ahead_in_lane(cx, own, function, code, vm);
    }
    body_on_jit_routes(cx, own, function, now, parameters, looped)
}

/// Specializes `function`'s lane body on the JIT's routes, now or as the lane's warm-up counts (`specialize_in_lane`).
/// The JIT's routes link only into a binary whose runtimes it serves (`jit_routes`): without them, a function with no
/// ahead image declines its lane body, as under `--no-jit`.
fn body_on_jit_routes(
    cx: *mut LaneContext,
    own: &LaneView,
    function: u32,
    now: bool,
    parameters: &[Value],
    looped: Option<(u64, u64)>,
) -> bool {
    let jit = crate::jit_routes::jit().map(|routes| routes.lane);
    let specialize = |work: crate::compiled::LaneBodyStart| {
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

/// Whether `own`'s body comes from the program's ahead image at entry, rather than the JIT's routes: where the
/// body comes from is the specializer's decision (`admission::route_for_lane`). An ahead image serves the ladder's
/// first body with no warm-up, unless the body left too often and `respecializes` on the JIT's route.
fn lane_takes_ahead_image(
    cx: *mut LaneContext,
    own: &LaneView,
    code: &ResidualProgram,
    vm: &mut Vm,
) -> bool {
    let base_only = true;
    let ahead_image = !own.respecializes()
        && code.kind != quench_runtime::bytecode::ProgramKind::Wasm
        && vm
            .programs
            .ahead_images(unsafe { (*cx).program }, code)
            .is_some();
    crate::compiled::admission::route_for_lane(crate::compiled::admission::LaneRouteFacts {
        ahead_image,
        base_only,
    }) == crate::compiled::admission::LaneRoute::Ahead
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
    work: crate::compiled::LaneBodyStart<'_>,
) -> crate::compiled::LaneBodyOutcome {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let diagnostics = vm.programs.js_jit_diagnostics_enabled();
    let work = with_looped(work, looped);
    let direct = |vm: &Vm| direct_callees_of(vm, own, function, code);
    if let Some(outcome) = jit_route_outcome(vm, code, function, parameters, own, &work, &direct) {
        return outcome;
    }
    let started = work.generic.to_vec();
    let outcome = run_lane_body(cx, vm, code, function, work, &direct);
    if let Some(rebased) = rebase_started(
        vm, code, function, parameters, own, &started, &outcome, &direct,
    ) {
        return rebased;
    }
    note_published_body(own, function, &outcome, diagnostics);
    outcome
}

/// The direct callees of `function`'s body, which its lane body calls by their compiled entries (`jit_lane_body`).
fn direct_callees_of(
    vm: &Vm,
    own: &LaneView,
    function: u32,
    code: &ResidualProgram,
) -> Vec<crate::compiled::DirectCandidates> {
    code.function_get(function as usize)
        .map(|body| direct_callees_in_lane(vm, own, function, code, body))
        .unwrap_or_default()
}

/// The outcome a start's route on the JIT's routes decides, or `None` where the body goes on to the lane body
/// tier (`jit_lane_body`).
fn jit_route_outcome(
    vm: &mut Vm,
    code: &ResidualProgram,
    function: u32,
    parameters: &[Value],
    own: &LaneView,
    work: &crate::compiled::LaneBodyStart<'_>,
    direct: &dyn Fn(&Vm) -> Vec<crate::compiled::DirectCandidates>,
) -> Option<crate::compiled::LaneBodyOutcome> {
    let base_only = true;
    let base_first = base_first_start(own, vm);
    match crate::compiled::admission::route_for_lane(crate::compiled::admission::LaneRouteFacts {
        ahead_image: false,
        base_only: base_only || base_first,
    }) {
        // `--b-jit` stitches its body at once: it calls the callees its sites recorded by their entries and waits for none.
        crate::compiled::admission::LaneRoute::Base => base_route(
            vm, code, function, parameters, own, work, base_first, direct,
        ),
        crate::compiled::admission::LaneRoute::Ahead => {
            unreachable!("an ahead image's program returned above")
        }
        crate::compiled::admission::LaneRoute::Lane => None,
    }
}

/// Runs `work` on the lane body tier: the outcome the lane's hooks and `direct` callees give it (`jit_lane_body`).
fn run_lane_body(
    cx: *mut LaneContext,
    vm: &mut Vm,
    code: &ResidualProgram,
    function: u32,
    work: crate::compiled::LaneBodyStart<'_>,
    direct: &dyn Fn(&Vm) -> Vec<crate::compiled::DirectCandidates>,
) -> crate::compiled::LaneBodyOutcome {
    vm.body_work_in_lane(
        code,
        function,
        &|function, pc| unit_targets_in_lane(cx, function, pc),
        &|function, header| unit_trips_in_lane(cx, function, header),
        &|callee| callee_captures_in_lane(cx, callee),
        direct,
        work,
        None,
    )
}

/// The base body a started body's `outcome` rebases to, where the tier model keeps the stencil tier for
/// good, or a b-jit start's u-jit compile is refused (`jit_lane_body`); `None` where the outcome stands.
fn rebase_started(
    vm: &mut Vm,
    code: &ResidualProgram,
    function: u32,
    parameters: &[Value],
    own: &LaneView,
    started: &[crate::compiled::LaneExit],
    outcome: &crate::compiled::LaneBodyOutcome,
    direct: &dyn Fn(&Vm) -> Vec<crate::compiled::DirectCandidates>,
) -> Option<crate::compiled::LaneBodyOutcome> {
    // The tier model picked b-jit for good: u-jit stays ahead of
    // b-jit, so a function it would not beat takes the stencil body, stitched at once. A body
    // promoted from b-jit whose u-jit compile is refused goes back to b-jit, never down to the lane.
    let back_to_base = matches!(
        outcome,
        crate::compiled::LaneBodyOutcome::Short | crate::compiled::LaneBodyOutcome::Declined
    ) && false;
    if !matches!(outcome, crate::compiled::LaneBodyOutcome::Base) && !back_to_base {
        return None;
    }
    let unit = match vm.base_unit_or_outcome(code, function, parameters, own) {
        Ok(unit) => unit,
        Err(outcome) => return Some(outcome),
    };
    Some(vm.base_body_work(unit, code, function, started, parameters, own, direct))
}

/// The work of a start with its trips counted as the caller's `looped` (`jit_lane_body`).
fn with_looped(
    work: crate::compiled::LaneBodyStart<'_>,
    looped: Option<(u64, u64)>,
) -> crate::compiled::LaneBodyStart<'_> {
    // A looping caller's trips pay for the body as its own iterations do (`looped`).
    crate::compiled::LaneBodyStart {
        looped: looped.or(work.looped),
        ..work
    }
}

/// Whether a start runs on the base tier first, recording the choice in the view's history (`jit_lane_body`).
fn base_first_start(own: &LaneView, vm: &Vm) -> bool {
    // The default mode starts each body on the tier below u-jit: its b-jit body's completions then weigh the
    // u-jit compile over it (`LaneView::promote_base_body`), so the default is never costlier than b-jit.
    let history = own.tier().history.get();
    let base_first = own.starts_on_base(history) && !vm.programs.tiers().admits_all && false;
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
    work: &crate::compiled::LaneBodyStart<'_>,
    base_first: bool,
    direct: &dyn Fn(&Vm) -> Vec<crate::compiled::DirectCandidates>,
) -> Option<crate::compiled::LaneBodyOutcome> {
    let generic = work.generic;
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
