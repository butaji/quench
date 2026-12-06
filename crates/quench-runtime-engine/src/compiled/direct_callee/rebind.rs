//! Rebinding a lane's direct calls to the closure the call now names: a site's closure
//! (`rebind_closure`) and the record of a loop region's call (`rebind_region_call`).

use super::*;
use quench_bjit::call_record::CallRecord;

/// Rebinds the running region's direct calls at `ip` (`LaneContext::region_calls`) to `target`, another closure of the
/// function they call (`DirectCallee::bound`): the guard of a closure made per call of the caller misses once, not on
/// every call. Only a closure the lane would call the same way rebinds: the same cell, receiver binding, window and
/// capture slots, and only where the code reads the bound words (a b-jit record rebinds itself, `rebind_region_call`).
/// True where the site calls `target` by its entry now: the call is no late callee (`record_late_call`).
pub(crate) fn rebind_closure(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
    ip: quench_runtime::vm::engine_types::Ip,
    target: &crate::dispatch_fast::ScriptCallTarget,
    argc: u16,
) -> bool {
    let (call, word) = (ip.addr(), target.callee.to_bits());
    // SAFETY: the running region's code (and its `CallCode`) outlives its run, which named it.
    let Some(sites) = (unsafe { planned_sites(cx, call, target) }) else {
        return false;
    };
    // SAFETY: the running lane's context; its decoded site is the call being made.
    let vm = unsafe { &*(*cx).vm };
    let Some((function, pc, caller)) = (unsafe { decoded_site_in_lane(cx) }) else {
        return false;
    };
    let (mut cached, mut planned) = (None, false);
    for direct in sites {
        if direct.bound.callee.get() != word {
            let fresh = cached.get_or_insert_with(|| {
                crate::dispatch_fast::direct_callee_in_lane(vm, caller, function, pc, argc, *target)
            });
            let Some(fresh) = fresh.as_ref() else {
                return planned;
            };
            if !same_planned_call(fresh, direct, call) {
                continue;
            }
            direct.bound.callee.set(word);
            direct.bound.captures.set(fresh.capture_word());
        }
        planned = true;
    }
    planned
}

/// The running region's direct calls at `call` that plan a closure of `target`'s function, where the region has its
/// payload and one such call exists; `None` otherwise, so the rebind stops before it reads the lane.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn planned_sites<'a>(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
    call: usize,
    target: &crate::dispatch_fast::ScriptCallTarget,
) -> Option<std::iter::Peekable<impl Iterator<Item = &'a DirectCallee>>> {
    // SAFETY: the running region's code (and its `CallCode`) outlives its run, which named it.
    let calls = unsafe {
        ((*cx).region_calls as *const quench_runtime::vm::engine_types::CallCode).as_ref()
    }?;
    let live = unsafe { (*cx).region_payload } != 0;
    let function = target.function;
    let mut sites = calls
        .direct
        .iter()
        .filter(move |direct| {
            direct.call == call && direct.bound.read.get() && direct.target.function == function
        })
        .peekable();
    (live && sites.peek().is_some()).then_some(sites)
}

/// The function, PC and lane view of the call the running lane decoded (`LaneContext::body_site`).
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn decoded_site_in_lane<'a>(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
) -> Option<(u32, usize, &'a quench_runtime::vm::engine_types::LaneView)> {
    // SAFETY: the context's decoded site is the call being made.
    let (_, function, pc, _) = unsafe { (*cx).body_site }?;
    let view = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)?;
    Some((function, pc as usize, view))
}

/// Whether `fresh` is the closure `direct` was planned for at `call`: the same cell, receiver binding, window and capture
/// slots, so the lane calls it the same way.
fn same_planned_call(fresh: &DirectCallee, direct: &DirectCallee, call: usize) -> bool {
    fresh.call == call
        && (
            fresh.cell,
            fresh.sloppy,
            fresh.lexical,
            fresh.registers,
            fresh.capture_len,
            fresh.capture_stores,
        ) == (
            direct.cell,
            direct.sloppy,
            direct.lexical,
            direct.registers,
            direct.capture_len,
            direct.capture_stores,
        )
}

/// The most closures one region's records rebind to (`rebind_region_call`): past it the site's calls keep the
/// helper, so code calling a fresh closure each time does not grow its descriptors without end.
const REGION_REBINDS: usize = 64;

/// Rebinds the running loop region's record of `call` (`LaneContext::region_calls`) to `target`, a closure of the
/// function the record was planned for whose identity guard missed: the record's run-time words become the new
/// closure's (its identity, captures, receiver binding, context words and descriptor), as `BoundCalls::bind` makes
/// an image's, so its row calls this closure by its entry from now on instead of this helper. A closure made per
/// call of the region's function (`const f = (x) => ..` above the loop) is the common case.
///
/// # Safety
/// `target` is the resolved script target of the call at `ip`, a call of the running region's activation.
pub(crate) unsafe fn rebind_region_call(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
    vm: &Vm,
    ip: quench_runtime::vm::engine_types::Ip,
    argc: u16,
    target: &ScriptCallTarget,
) {
    let calls = unsafe { (*cx).region_calls } as *const quench_runtime::vm::engine_types::CallCode;
    // SAFETY: the region's code (and its `CallCode`) outlives its run, which named it.
    let Some(calls) = (unsafe { calls.as_ref() }) else {
        return;
    };
    let site = ip.addr() as u64;
    let Some(record) = region_record_of(calls, site, target) else {
        return;
    };
    let mut rebound = calls.rebound.borrow_mut();
    if rebound.len() >= REGION_REBINDS {
        return;
    }
    let Some(direct) = (unsafe { rebinding_callee(cx, vm, site, argc, target, record) }) else {
        return;
    };
    rebound.push(Box::new(direct));
    let Some(direct) = rebound.last() else { return };
    // SAFETY: see `write_region_record`.
    unsafe { write_region_record(record, direct) };
}

/// The record of the call at `site` in the running region that calls a closure, where it plans a closure of `target`'s
/// function other than `target` itself.
fn region_record_of<'a>(
    calls: &'a quench_runtime::vm::engine_types::CallCode,
    site: u64,
    target: &ScriptCallTarget,
) -> Option<&'a CallRecord> {
    let record = calls
        .records
        .iter()
        .find(|record| record.call == site && record.callee != 0)?;
    let same_function = record.packed & u64::from(u32::MAX) == u64::from(target.function);
    (record.callee != target.callee.to_bits() && same_function).then_some(&**record)
}

/// The lane's direct callee of `target` for the call at `site` of the running region, unbound from its method and body
/// (the record's descriptor pins neither), where it calls the record's own site and cell.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn rebinding_callee(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
    vm: &Vm,
    site: u64,
    argc: u16,
    target: &ScriptCallTarget,
    record: &CallRecord,
) -> Option<DirectCallee> {
    // SAFETY: the context's decoded site is the call being made.
    let (function, pc, view) = unsafe { decoded_site_in_lane(cx) }?;
    let mut direct = direct_callee_in_lane(vm, view, function, pc, argc, *target)?;
    if direct.call as u64 != site || direct.cell as u64 != record.cell {
        return None;
    }
    (direct.method, direct.body) = (None, None);
    Some(direct)
}

/// Writes `direct`'s words into the region's `record` in place, as `BoundCalls::bind` makes an image's: its identity,
/// captures, receiver binding, context words and descriptor, so the record's row calls the closure by its entry.
///
/// # Safety
/// The record is the region's, read in place by its code on this thread, none of which runs while this helper does; the
/// descriptor is boxed in `rebound`, which keeps it for the code's life.
unsafe fn write_region_record(record: &CallRecord, direct: &DirectCallee) {
    let (env, capture) = direct.target.context_words();
    let words = std::ptr::from_ref(record).cast_mut();
    // SAFETY: see the `# Safety` section above.
    unsafe {
        (*words).captures = direct.capture_word();
        (*words).global_this = direct.sloppy.map_or(0, Value::to_bits);
        (*words).descriptor = std::ptr::from_ref(direct) as u64;
        (*words).env = env;
        (*words).capture = capture;
        (*words).callee = direct.callee.to_bits();
    }
}
