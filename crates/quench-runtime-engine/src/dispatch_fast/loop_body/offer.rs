//! The offer of a loop's body: whether a loop no region runs pays for a body of its own (`offer_body`).
use super::*;

/// The warm-ups of iterations per entry past which a loop no region runs runs long (`offer_body`).
const LONG_TRIP_WARMUPS: u64 = 4;

/// Makes `site`'s loop a body's once, where its call boundary has no region (no inlinable
/// script callee): loop bodies are off where a region runs the loop,
/// but here none can, and without a body the loop interprets every iteration. Whether it did.
/// Each call must be one the body runs inline (a Math function, a string builtin) or a script
/// function's, which it inlines or calls by its entry, by the callee its register holds now: a
/// body's general native call costs more than the lane's own.
pub(crate) fn offer_body(cx: *mut LaneContext, r: Registers, site: &LoopSite) -> bool {
    let vm = unsafe { vm(cx) };
    if (site.call_boundary_pcs.is_empty() && site.analysis_failure.is_none())
        || site.body_offered.replace(true)
        || !vm.program_state.programs.js_jit_lane_methods_enabled()
        || true
    {
        return false;
    }
    // SAFETY: the context's program outlives the lane run.
    let Some(function) = unsafe { &*(*cx).code }.function_get(site.function as usize) else {
        return false;
    };
    if !loop_body_pays(cx, vm, r, function, site) {
        return false;
    }
    let mut body = site.body.borrow_mut();
    if !matches!(*body, LoopBody::Declined) {
        return false;
    }
    *body = LoopBody::IDLE;
    true
}

/// Whether `site`'s loop pays for a body of its own (`offer_body`). Every call of the loop must be one
/// the body runs inline. A loop no region runs (its analysis rejected an instruction) also pays when it
/// holds an inner loop, which its body runs natively whatever its calls are, or when it runs long per
/// entry of its function with its calls inline.
fn loop_body_pays(
    cx: *mut LaneContext,
    vm: &Vm,
    r: Registers,
    function: &Function,
    site: &LoopSite,
) -> bool {
    if site.analysis_failure.is_none() {
        return loop_calls_inline(vm, r, function, site);
    }
    let nests = nests_inner_loop(function, site);
    // A body pays where the loop runs long per entry of its function and its calls run inline: its
    // entry from the header is paid once per run, and the body runs natively the rows the region
    // cannot (a dense `switch`, `instanceof`). A loop of a few trips per entry is its function's
    // body's to run, and one whose calls leave interprets as well.
    let long = long_per_entry(cx, site);
    nests || (long && loop_calls_inline(vm, r, function, site))
}

/// Whether every call in `site`'s loop, from its header to its backedge, is one the body runs
/// inline: a Math function or a string builtin, or a script function.
fn loop_calls_inline(vm: &Vm, r: Registers, function: &Function, site: &LoopSite) -> bool {
    let inline = |pc: usize| {
        function.code.get(pc).is_some_and(|packed| {
            let call = function.widened(*packed);
            vm.function_record(r.get(call.register_b()))
                .is_some_and(|callee| match callee.kind {
                    FunctionKind::Native(native) => crate::compiled::inlines_in_loop(native),
                    _ => true,
                })
        })
    };
    (site.header as usize..=site.backedge as usize)
        .filter(|pc| {
            function.code.get(*pc).is_some_and(|packed| {
                crate::compiled::meaning_compiled::is_call(function.widened(*packed))
            })
        })
        .all(inline)
}

/// Whether the loop of `site` holds an inner loop: a jump in its body back to a pc past its header.
fn nests_inner_loop(function: &Function, site: &LoopSite) -> bool {
    (site.header as usize + 1..site.backedge as usize).any(|pc| {
        function.code.get(pc).is_some_and(|packed| {
            let instruction = function.widened(*packed);
            instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::JumpTarget
                && (instruction.imm() as usize) <= pc
                && instruction.imm() as usize > site.header as usize
        })
    })
}

/// Whether the loop of `site` runs long per entry of its function: its iterations per entry reach the
/// warm-up trips times `LONG_TRIP_WARMUPS`.
fn long_per_entry(cx: *mut LaneContext, site: &LoopSite) -> bool {
    // SAFETY: the program's views outlive the lane run.
    let entries = unsafe { &*(*cx).views }
        .get(site.function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .and_then(|own| own.body_detail_in_lane().1);
    entries.is_some_and(|entries| {
        site.body_iterations() / u64::from(entries.max(1))
            >= u64::from(site.tiers.loops.warmup_taken) * LONG_TRIP_WARMUPS
    })
}
