//! A plain call of another program's leaf, run on a window at the lane stack's top without an activation.
use super::*;

/// A plain call record `i` of `target`, another program's leaf (`CallEntry::leaf`), run as
/// `script_call_leaf_prove_miss` runs its own program's: its records on a window at the lane
/// stack's top without an activation, in its program, which its return leaves
/// (`complete_leaf_in_lane`) and its materialization records as a crossing activation's
/// (`Completion::Cross`). `None`, which changes nothing, for a call the leaf form does not
/// make (more values than `FIXED_ARGUMENT_COPIES` or past the parameters, a receiver whose
/// binding reads the heap, no room, a call returning its completion, refused cached calls).
#[inline(always)]
pub(crate) fn cross_leaf_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
) -> Option<(Registers, Ip)> {
    let form = target.entry.leaf_form();
    let argc = ImmediateLayout::argument_count(i.imm());
    if form == NOT_LEAF
        || argc > FIXED_ARGUMENT_COPIES
        || i.a & quench_runtime::bytecode::RETURN_REGISTER != 0
    {
        return None;
    }
    let vm = unsafe { vm(cx) };
    if vm.call_stack.with_scope_entered
        || vm.lanes.lane_stack.refuses()
        || !unsafe { (*cx).leaf.call }.is_null()
    {
        return None;
    }
    let this = leaf_this_in_lane(vm, target, form, r.get(i.c))?;
    if !admits_window_in_lane(vm, target, argc) {
        return None;
    }
    vm.program_state
        .programs
        .record_js_jit_lane_entry(target.program(), target.function);
    Some(enter_cross_leaf_in_lane(
        cx, r, ip, i, target, form, argc, this,
    ))
}

/// The admitted cross-program leaf call of `target` (`cross_leaf_call_in_lane`): its window at the
/// lane stack's top, its leaf record entered as a crossing activation, then the target's program
/// entered.
#[allow(clippy::too_many_arguments)]
#[inline]
fn enter_cross_leaf_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    form: LeafForm,
    argc: u16,
    this: Value,
) -> (Registers, Ip) {
    // SAFETY: as `script_call_leaf_prove_miss`'s window and leaf.
    unsafe {
        let window = Registers(vm(cx).lanes.lane_stack.values.top());
        let passed =
            r.0.add(usize::from(ImmediateLayout::call_window_base(i.imm())));
        let caller_program = (*cx).program;
        let entered = lane_enter_leaf(
            cx,
            AdmittedWindow::of(target, passed, argc),
            window,
            ip,
            r,
            target,
            form,
            argc,
            this,
            Some(caller_program),
            false,
        );
        enter_program_in_lane(cx, target.program());
        entered
    }
}
