//! The calls of a loop's region: which of them a direct row runs, and when such a region may compile.

#[allow(unused_imports)]
use crate::ext_traits::*;
use super::*;
use crate::compiled::LoopRegion;
use super::loop_tier::loop_function_in_lane;

/// Whether the region of `site`'s loop may be compiled now: every script call it runs by a callee's
/// entry names a callee whose body is published (`inlined` says the region runs its calls inlined
/// instead, which names no entry). A region compiled before a callee's body publishes holds a validity
/// word its cell no longer carries, so the row refuses for the code's whole life (`admit_native`
/// compares it once); the loop interprets until the callees are ready, demanding their bodies
/// meanwhile so they warm on their own entries.
#[inline(never)]
pub(crate) fn direct_callees_ready(cx: *mut LaneContext, site: &LoopSite, inlined: bool) -> bool {
    if inlined { return true }
    let ready = callee_entries_published(cx, site);
    // Not due yet: the site asks again after a backoff (`callee_publish_polls`), not at every back edge.
    if !ready {
        let lane = &site.tiers.lane_body;
        site.back_off(u32::from(lane.compile_poll_interval).saturating_mul(lane.callee_publish_polls));
    }
    ready
}

/// Whether a region admitted by its mode still waits for a callee's body (`direct_callees_ready`):
/// the site keeps entering and asks again after the backoff, where a decision retires it.
pub(crate) fn waits_for_callee(cx: *mut LaneContext, site: &LoopSite, region: &LoopRegion, admitted: bool) -> bool {
    admitted && !direct_callees_ready(cx, site, region.inlining.is_some())
}

/// `direct_callees_ready`'s test: every callee a row of `site`'s loop would name holds its entry.
fn callee_entries_published(cx: *mut LaneContext, site: &LoopSite) -> bool {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let Some((function_index, function, _, _)) = loop_function_in_lane(cx, code) else { return true };
    let machine = unsafe { vm(cx) };
    let views = unsafe { (*cx).views };
    let Some(own) = (unsafe { &*views }).get(function_index as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view) else { return true };
    (site.header as usize..=site.backedge as usize).all(|pc| {
        let Some(packed) = function.code.get(pc) else { return true };
        if !quench_runtime::staged::calls(function.widened(*packed).op()) { return true }
        crate::dispatch_fast::body_tier_in_lane::site_targets(machine, own, pc).all(|target| {
            // SAFETY: a resolved target's view outlives its program.
            let Some(view) = (unsafe { target.view.as_ref() }) else { return true };
            if view.entry_published() || view.declined_in_lane() { return true }
            // The region's rows will name it: its body is demanded now, and its compile started. One
            // start serves them all: a body already compiling only counts its poll down (`awaits_look`).
            view.note_caller(own);
            if view.demand_body() { super::specialize_in_lane(cx, view, target.function, true, &[], None); }
            false
        })
    })
}

/// The plain region of `site`'s loop, which leaves at each method call the inliner declined
/// (`MethodCalls::Exit`).
#[inline(never)]
pub(crate) fn method_call_region_in_lane(cx: *mut LaneContext, site: &LoopSite) -> Option<LoopRegion> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let (function_index, function, decoded, constants) = loop_function_in_lane(cx, code)?;
    // A native method the loop holds inline is run in place by the lane (`intrinsic_call`), so its call
    // is no exit of the region (`native_method_call`). The lane run owns the VM here.
    // A member of a Stable global read by name (`Math.abs`) is one too (`Vm::native_callees`).
    let machine = unsafe { vm(cx) };
    let members = machine.native_callees(code, function_index, &decoded);
    let mut natives = quench_runtime::bitset::BitSet::new(decoded.len());
    for (pc, member) in members.iter().enumerate() {
        if crate::compiled::native_method_call(machine, &decoded, pc)
            || member.is_some_and(|(_, native, _)| crate::compiled::inlines_in_loop_call(native,
                quench_runtime::bytecode::ImmediateLayout::argument_count(decoded[pc].imm())))
        {
            natives.insert(pc);
        }
    }
    // A script call the site reached a callee for runs by that callee's entry (`CallCode::direct`,
    // `unit_region_calls`), not through the helper: it is no exit of the iteration either. The
    // entry holds the callee's body (`direct_callees_ready` gated the compile on it).
    let views = unsafe { (*cx).views };
    let mut directs = quench_runtime::bitset::BitSet::new(decoded.len());
    if let Some(own) = (unsafe { &*views }).get(function_index as usize).and_then(quench_runtime::vm::program_store::derived_lane_view) {
        for (pc, callees) in crate::compiled::direct_callee::direct_callees_in_lane(machine, own, function_index, code, function).iter().enumerate() {
            if !callees.is_empty() { directs.insert(pc); }
        }
    }
    crate::compiled::analyze_osr_region_detailed(function, &decoded, &constants, &code.field_sites,
        code.shared_register_root_masks(function_index), site.header, site.backedge,
        crate::compiled::MethodCalls::Exit,
        &|pc| natives.contains(pc) || directs.contains(pc)).ok()
}
