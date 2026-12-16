//! Cross-program call misses: the slow paths of calls into another program.

use super::*;
use super::row_outcome::resolve_script_call_cross_miss;
use crate::dispatch_fast::proof::{self, Why};

script_handler! {
    /// A JavaScript `Call` of another program's frameless callee (`LaneStack::resolved.cross_targets`):
    /// its activation runs in the callee's program, which its return leaves
    /// (`Completion::Cross`). A site whose callee is no such target calls `script_call_prove_miss`
    /// again.
    #[inline(never)]
    pub(super) fn script_call_cross_miss<>(cx, r, ip, i, view) {
        finish_row!(cx, r, ip, i, Carried::script_in(cx, view), resolve_script_call_cross_miss(cx, r, ip, i, view));
    }
}

miss_projection! {
    /// `script_call_cross_miss` at a site whose last callee was another program's plain
    /// activation (`CallEntry::Activates`) of `ARGC` arguments, which no completion of its
    /// caller follows: that activation alone, with the fixed copy of its window. Any other
    /// call takes the general cross form.
    pub(super) fn script_call_cross_plain_miss<ARGC: u16>(cx, r, ip, i, view) chain [
        let vm = unsafe { vm(cx) };
        let callee = r.get(Register::from_raw(i.b));
        // The link proves the call (`PLAIN_LINK`, set where the general form requickened to
        // this one): its admission (`Admission::admits_across`) that the run calls script
        // functions with no construction pending, and, for this callee in this generation, a
        // plain entry whose window takes `ARGC`. A link without the bit names no entry, so any
        // other callee or a refused run falls to the general form, which decides and relinks.
        let index = usize::from(i.call_link.get() ^ PLAIN_LINK);
        when !vm.cross_call_holds(index, callee) => sibling!(script_call_cross_miss);
        // SAFETY: `cross_call_holds` found the entry within the cache; nothing below resolves a
        // target or collects.
        let target = unsafe { &*std::ptr::from_ref(vm.lane_stack.resolved.cross_targets.entries.get_unchecked(index)) };
        step debug_assert!(target.entry == CallEntry::Activates && quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(ARGC)));
        // The stack's room is the one test that stays per call: it is the push's depth check.
        when !activation_room_in_lane(vm, target) => sibling!(script_call_cross_miss);
        let Some(this) = direct_call_this_in_lane(vm, target, r.get(Register::from_raw(i.c))), else sibling!(script_call_cross_miss);
        // SAFETY: the record's window of `r` holds its values.
        let passed = unsafe { r.0.add(ImmediateLayout::call_window_base(i.imm()).index()).cast_const() };
        let (registers, base) = LanePlainEntry::<true, false>::new(cx, (r, ip), target, passed, (this, false)).enter(ARGC);
        resume Resumed::At(registers, base, Carried::script(cx))
    ]
}

/// The row of a call to the running program's own callee, which admission proves: under a pending
/// construction no cached target admits a call (`LaneStack::set_refused`), and nor in a run that
/// makes no script calls (`NO_SCRIPT_HOST`), whose admission no target carries, so the call leaves
/// the lane here, as it would; otherwise the miss would resolve the target again forever
/// (zlib-wasm, tsf-wasm under `--no-jit`).
fn same_program_row<T>(admitted: Option<T>) -> Option<LaneRow> {
    admitted.map(|_| lane_row!(script_call_prove_miss::<ANY_ARGC, false>; ANY_ARGC, false))
}

/// Where a call of `callee` at `ip`, whose target cache does not hold it, continues: resolving it
/// (`Vm::resolve_script_call_target`) makes a call, so it runs out of line, and the call continues at
/// `script_call_prove_miss`, which then finds it, at the cross or frame call of another program's, or
/// at `native_call_miss`. `None` leaves the lane.
#[cold]
#[inline(never)]
pub(super) fn resolved_call_form(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let vm = unsafe { vm(cx) };
    let cross: LaneRow =
        call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::CROSS as u16 }>();
    if let Some(proof) = proof::calls::cross_entry(vm, callee) {
        requicken(cx, ip, cross, Why::quicken(proof));
        return Some(lane_row!(script_call_cross_miss));
    }
    let Some(target) = vm.resolve_script_call_target(code, callee) else {
        return Some(native_call_form(cx, ip, i, callee));
    };
    let admitted = proof::calls::cross_admitted(vm);
    if target.program() == vm.active.program {
        return same_program_row(admitted);
    }
    // Another program's callee that needs a frame takes it by the frame call row.
    if target.entry.takes_frame_across() {
        return frame_call_form(cx, ip, i);
    }
    // A cross target admits no call under a refusal or in a run that makes no script calls
    // (`Admission::admits_across`), so the call leaves the lane as the target's own program's does.
    // Without this the cross miss resolves the target again and again, never admitted.
    let proof = admitted?;
    requicken(cx, ip, cross, Why::quicken(proof));
    Some(lane_row!(script_call_cross_miss))
}

/// Links a plain call site of a leaf host function (`Vm::linkable_leaf_host`) once: its record
/// keeps the function's index in its call link, and its row calls the leaf directly
/// (`host_leaf_call_miss`). A returning call or a forwarding record (`forward_return_window`)
/// keeps the general native row.
fn link_leaf_host_call(cx: *mut LaneContext, i: &LaneInstruction, callee: Value) -> Option<LaneRow> {
    if i.mode != 0
        || quench_runtime::staged::call_complete::concrete_returns_callee_completion(Register::from_raw(i.a))
    {
        return None;
    }
    let index = unsafe { vm(cx) }.linkable_leaf_host(callee)?;
    i.call_link.set(index);
    Some(protocol_handler::<
        { quench_runtime::bytecode::index::CALL },
        ACC_NONE,
        { protocol_family::NATIVE_CALL | protocol_misses::native_call::HOST_LEAF as u16 },
    >())
}

/// `resolved_call_form` of a callee no script target resolves: a site calling a native takes the
/// native handler from now on, which hands any other callee back; the call runs at `native_call_miss`.
fn native_call_form(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, callee: Value) -> LaneRow {
    if let Some((native, proof)) = proof::calls::native_callee(unsafe { vm(cx) }, callee) {
        if let Some(handler) = link_leaf_host_call(cx, i, callee) {
            requicken(cx, ip, handler, Why::quicken(proof));
            return lane_row!(host_leaf_call_miss);
        }
        let handler = native_call_handler(native, i, || regexp_calls::length_read(cx, ip, i));
        requicken(cx, ip, handler, Why::quicken(proof));
        // A returning call keeps the general native row (`native_call_handler`), which no fused field read runs.
        if !quench_runtime::staged::call_complete::concrete_returns_callee_completion(Register::from_raw(i.a)) {
            native_calls::install_math_field_call(cx, ip, native);
        }
    }
    lane_row!(native_call_miss)
}
