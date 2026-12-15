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
    serve_keyed_demands(cx, own, function);
    let vm = unsafe { vm(cx) };
    if !now && own.counted_warming_entry() {
        return true;
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let epoch = vm.programs.js_jit_diagnostics_enabled().then(|| own.body_epoch());
    let warming = if lane_takes_ahead_image(cx, own, code, vm) {
        install_ahead_in_lane(cx, own, function, code, vm)
    } else {
        body_on_jit_routes(cx, own, function, now, parameters, looped)
    };
    // A new epoch can also mean a refusal. Only published code owns exit sites.
    if let Some(before) = epoch
        && before != own.body_epoch()
        && let Some(body) = own.body_view_in_lane()
    {
        own.tier().body_stats.compiled(function, &body.inlined);
    }
    warming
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
    let specialize = || {
        jit.map_or(crate::compiled::LaneBodyOutcome::Declined, |jit| {
            jit(cx, own, function, parameters)
        })
    };
    let published = own.entry_published();
    let warming = if now {
        own.specialize_lane_body_now(unsafe { body_memo(cx) }, body_entry_row(), looped.is_some(), specialize);
        own.body_view_in_lane().is_some()
    } else {
        own.specialize_lane_body(unsafe { body_memo(cx) }, body_entry_row(), false, specialize)
    };
    // Every cell body is published here (`tier_machine::publish` from `pin_native_entry`): the
    // proved calls of the view, which skip the cell body, lose their proof.
    if !published && own.entry_published() {
        unsafe { super::vm(cx) }.unprove_view_entries(own);
    }
    warming
}

/// Whether `own`'s body comes from the program's ahead image at entry, rather than the stencil tier: an ahead
/// image serves the ladder's first body with no warm-up, unless the body left too often and `respecializes`.
fn lane_takes_ahead_image(
    cx: *mut LaneContext,
    own: &LaneView,
    code: &ResidualProgram,
    vm: &mut Vm,
) -> bool {
    !own.respecializes()
        && code.kind != quench_runtime::bytecode::ProgramKind::Wasm
        && vm.holds_ahead_image(unsafe { (*cx).program }, code)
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
        && unsafe { (*own.prologue.get()).handler() }.is_null()
    {
        own.claim_for_tier(tier_prologue_row(), function, body.params, !body.is_arrow);
    }
    let published = own.entry_published();
    let quick_ir =
        crate::compiled::ahead_images::ahead_quick_ir(vm.programs.tiers(), code, function);
    let installed = own.install_ahead_lane_body(unsafe { body_memo(cx) }, body_entry_row(), quick_ir, || {
        crate::compiled::admission::ahead_unit()
            .and_then(|unit| vm.install_ahead_body(unit, code, function, None, &[]))
    });
    if !published && own.entry_published() {
        unsafe { super::vm(cx) }.unprove_view_entries(own);
    }
    installed
}

/// Works toward `function`'s lane body on the JIT's route: the stencil tier stitches it at once, calling the
/// callees its sites recorded by their entries and waiting for none.
pub(crate) fn jit_lane_body(
    cx: *mut LaneContext,
    own: &LaneView,
    function: u32,
    parameters: &[Value],
) -> crate::compiled::LaneBodyOutcome {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let direct = |vm: &Vm| direct_callees_of(vm, own, function, code);
    let entered = quench_rows::call_facts::ArgFacts::forget(quench_rows::call_facts::Forget::Entry);
    vm.base_body_work(code, function, parameters, own, &direct, entered)
}

/// Whether `own` holds the keyed body of `key`.
fn keyed_held(own: &LaneView, key: quench_rows::call_facts::ArgFacts) -> bool {
    own.keyed.borrow().as_deref().is_some_and(|body| body.key == key)
}

/// Compiles the keyed bodies `own`'s callers demanded (`LaneView::demand_keyed`) and publishes each one, then re-plans the
/// callers that demanded it (`respecialize`), so their plans call it by its entry. A key with a keyed body already is served.
pub(in crate::dispatch_fast) fn serve_keyed_demands(cx: *mut LaneContext, own: &LaneView, function: u32) {
    let demands = own.take_keyed_demands();
    if demands.is_empty() {
        return;
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let direct = |vm: &Vm| direct_callees_of(vm, own, function, code);
    for demand in &demands {
        if !keyed_held(own, demand.key) {
            vm.base_body_work(code, function, &[], own, &direct, demand.key);
        }
        if !keyed_held(own, demand.key) {
            continue;
        }
        for waiting in demands.iter().filter(|waiting| waiting.key == demand.key) {
            // SAFETY: a demanding caller's view outlives the demand it made (`LaneView::demand_keyed`).
            unsafe { &*waiting.caller }.respecialize(unsafe { body_memo(cx) });
        }
    }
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
