//! dispatch_fast: the edges and jumps a loop run's lane takes.
use super::*;

/// The edge a decided comparison takes: the jump is taken where it fails.
#[inline(always)]
pub(in crate::dispatch_fast) const fn holds_edge(holds: bool) -> quench_runtime::staged::Edge {
    if holds {
        quench_runtime::staged::Edge::Following
    } else {
        quench_runtime::staged::Edge::Target
    }
}

/// A taken jump. Backward jumps, the only ones that close a loop, are
/// safepoints: they leave the lane when a collection is due; forward jumps
/// dispatch directly. Every jump's direction is fixed when the view is
/// derived. Leaving hands the whole instruction to the general path, so
/// `commit`, the register write the instruction makes before its jump,
/// applies only when the lane takes the jump itself.
#[inline(always)]
pub(in crate::dispatch_fast) fn take_jump(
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
pub(in crate::dispatch_fast) fn count_backedge(cx: *mut LaneContext) {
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
    let function = machine.lanes.lane_stack.top_frame().map_or_else(
        || machine.call_stack.frames[unsafe { (*cx).frame() }].function,
        |activation| activation.function(),
    );
    machine
        .program_state
        .programs
        .note_wasm_tier_backedges(program, function);
    unsafe {
        (*cx).backedges_left = Some(
            machine
                .program_state
                .programs
                .tiers()
                .wasm
                .backedges_per_entry,
        )
    };
}
