//! The rebinding of a direct call's record to another closure of its function: the closure site's guard (`rebind_closure`)
//! and the region's planned record (`rebind_region_call`), which name the callee the lane would call by its entry.
use super::*;
use quench_runtime::vm::pinned::Pinned;

/// Rebinds the running region's direct calls at `ip` (`LaneContext::region_calls`) to `target`, another closure of the
/// function they call (`DirectCallee::bound`): the guard of a closure made per call of the caller misses once, not on
/// every call. Only a closure the lane would call the same way rebinds: the same cell, receiver binding, window and
/// capture slots, and only where the code reads the bound words (a b-jit record rebinds itself, `rebind_region_call`).
/// True where the site calls `target` by its entry now: the call is no late callee (`record_late_call`).
///
/// # Safety
/// `cx` is the running lane's context, whose region names a live `CallCode`.
pub unsafe fn rebind_closure(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
    ip: quench_runtime::vm::engine_types::Ip,
    target: &crate::compiled::lane_interface::ScriptCallTarget,
    argc: u16,
) -> bool {
    // SAFETY: the running region's code (and its `CallCode`) outlives its run, which named it.
    let Some(calls) = (unsafe { running_region_calls(cx) }) else {
        return false;
    };
    let (call, word) = (ip.addr(), target.callee.to_bits());
    let sites = calls
        .direct
        .iter()
        .filter(|direct| rebindable_site(direct, call, target));
    // SAFETY: the running lane's context, whose decoded site is the call being made.
    let Some((vm, caller, function, pc)) = (unsafe { running_site(cx) }) else {
        return false;
    };
    rebind_sites(sites, word, || {
        crate::compiled::direct_callee::direct_callee_in_lane(
            vm,
            caller,
            function,
            pc as usize,
            argc,
            *target,
        )
    })
}

/// The running region's `CallCode` (`LaneContext::region_calls`), where the running region carries a payload.
///
/// # Safety
/// `cx` is the running lane's context; the region's code (and its `CallCode`) outlives its run.
unsafe fn running_region_calls<'a>(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
) -> Option<&'a quench_runtime::vm::engine_types::CallCode> {
    // SAFETY: the contract above.
    unsafe {
        ((*cx).region_calls as *const quench_runtime::vm::engine_types::CallCode).as_ref()
    }
    .filter(|_| unsafe { (*cx).region_payload } != 0)
}

/// Whether `direct` is a site of `call` that may rebind to another closure of its function: a bound closure the code
/// reads, of the function `target` belongs to.
fn rebindable_site(direct: &DirectCallee, call: usize, target: &ScriptCallTarget) -> bool {
    direct.call == call && direct.bound.read.get() && direct.target.function == target.function
}

/// The VM, the caller's lane view and the decoded site `(function, pc)` of the running call `cx` names.
///
/// # Safety
/// `cx` is the running lane's context, and its decoded site is the call being made.
unsafe fn running_site<'a>(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
) -> Option<(&'a Vm, &'a LaneView, u32, u64)> {
    // SAFETY: the contract above; the VM and the views outlive the run.
    let (vm, Some((_, function, pc, _))) =
        (unsafe { &*(*cx).vm }, unsafe { (*cx).callee.body_site })
    else {
        return None;
    };
    let caller = (unsafe { &*(*cx).views })
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)?;
    Some((vm, caller, function, pc))
}

/// Rebinds the sites of `sites` that call the way the fresh callee `fresh_at` makes does (`same_way`) to `word`, the
/// closure they now call, and reports whether any site is or was rebound. `fresh_at` makes the callee once, on the first
/// site that needs it.
fn rebind_sites<'a>(
    sites: impl Iterator<Item = &'a DirectCallee>,
    word: u64,
    mut fresh_at: impl FnMut() -> Option<DirectCallee>,
) -> bool {
    let (mut fresh, mut planned) = (None, false);
    for direct in sites {
        if direct.bound.callee.get() == word {
            planned = true;
            continue;
        }
        let Some(fresh) = fresh.get_or_insert_with(&mut fresh_at).as_ref() else {
            return planned;
        };
        if !same_way(fresh, direct) {
            continue;
        }
        direct.bound.callee.set(word);
        direct.bound.captures.set(fresh.capture_word());
        planned = true;
    }
    planned
}

/// Whether the fresh callee `fresh` calls the way the site `direct` does: the same call, cell, receiver binding, window
/// and capture slots.
fn same_way(fresh: &DirectCallee, direct: &DirectCallee) -> bool {
    fresh.call == direct.call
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
pub unsafe fn rebind_region_call(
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
    let Some(record) = rebindable_record(calls, site, target) else {
        return;
    };
    let mut rebound = calls.rebound.borrow_mut();
    if rebound.len() >= REGION_REBINDS {
        return;
    }
    let Some(direct) = fresh_region_callee(cx, vm, argc, target, site, record.cell) else {
        return;
    };
    rebound.push(Pinned::new(direct));
    let Some(direct) = rebound.last() else { return };
    // SAFETY: `direct` is boxed in the region's `rebound`, and `record` is the region's, named by its code.
    unsafe { point_record_at(record, direct) };
}

/// The region's record of the call at `site` that rebinds to `target`: one that names another closure of the function
/// the record was planned for.
fn rebindable_record<'a>(
    calls: &'a quench_runtime::vm::engine_types::CallCode,
    site: u64,
    target: &ScriptCallTarget,
) -> Option<&'a quench_facts::call_record::CallRecord> {
    let record = calls
        .records
        .iter()
        .map(|record| &**record)
        .find(|record| record.call == site && record.callee != 0)?;
    (record.callee != target.callee.to_bits()
        && record.packed & u64::from(u32::MAX) == u64::from(target.function))
    .then_some(record)
}

/// The callee the running call (`cx`'s decoded site) makes to `target`, boxed for the region's `rebound` where it calls
/// the way the record at `site` of `cell` does: the same call site and cell.
fn fresh_region_callee(
    cx: *mut quench_runtime::vm::engine_types::LaneContext,
    vm: &Vm,
    argc: u16,
    target: &ScriptCallTarget,
    site: u64,
    cell: u64,
) -> Option<crate::compiled::DirectCallee> {
    // SAFETY: the context's decoded site is the call being made.
    let (_, function, pc, _) = unsafe { (*cx).callee.body_site }?;
    let view = (unsafe { &*(*cx).views })
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)?;
    let mut direct = direct_callee_in_lane(vm, view, function, pc as usize, argc, *target)?;
    if direct.call as u64 != site || direct.cell as u64 != cell {
        return None;
    }
    (direct.method, direct.body) = (None, None);
    Some(direct)
}

/// Points the region's `record` at the rebound callee `direct`: its run-time words become the callee's identity,
/// captures, receiver binding, context words and descriptor, which its code reads from now on.
///
/// # Safety
/// `record` is the running region's, read in place by its code on this thread, none of which runs while this helper
/// does; `direct` is boxed in the region's `rebound`, which keeps its descriptor for the code's life.
unsafe fn point_record_at(
    record: &quench_facts::call_record::CallRecord,
    direct: &crate::compiled::DirectCallee,
) {
    let (env, capture) = crate::compiled::lane_interface::target_context_words(&direct.target);
    let words = std::ptr::from_ref(record).cast_mut();
    // SAFETY: the contract above: the record's words are written in place, and no other code reads them meanwhile.
    unsafe {
        (*words).captures = direct.capture_word();
        (*words).global_this = direct.sloppy.map_or(0, Value::to_bits);
        (*words).descriptor = std::ptr::from_ref(direct) as u64;
        (*words).env = env;
        (*words).capture = capture;
        (*words).callee = direct.callee.to_bits();
    }
}
