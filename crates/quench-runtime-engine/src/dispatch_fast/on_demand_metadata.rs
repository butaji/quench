//! Lane metadata made only once a reader needs it: interpreted execution keeps what the
//! interpreter reads, not what a tier it never runs would.
use super::*;
use crate::compiled::lane_words::code_memo;

#[quench_macros::ext(DispatchFastOnDemandMetadataVm)]
impl Vm {
    /// Records `target` as a callee of the site `link` in `LaneStack` in every mode. Only the
    /// JavaScript tiers read the history (`site_targets_in_lane`), so interpreted execution
    /// records it although it reads none; the history's memory (mandreel: 12.5 MB at its peak)
    /// is therefore paid in every mode.
    pub(crate) fn note_site_callee(
        &self,
        link: &std::cell::Cell<u16>,
        target: crate::compiled::CallTarget,
    ) {
        self.lane_stack.note_site_callee(link, target);
    }
}

/// Whether the lane completes `call`, the general path's call of the innermost `frame`,
/// itself: an async callee's promise settles on the general path
/// (`PendingGeneralCall::completion`), and a caller the general path runs without a view
/// (`ProgramStore::entry_lane_view` deferred it) resumes there, rather than deriving a view of
/// every instruction of a function that may run once (mandreel's `global_init`: 614K records,
/// 14 MB; babylonjs's module scope: 124K records, each iteration). Only a caller that loops
/// takes its view here; any other frame returns at its call record on the general path
/// (`frame_return`).
pub(crate) fn completes_return_in_lane(
    cx: *mut LaneContext,
    call: &PendingGeneralCall,
    frame: usize,
) -> bool {
    let vm = unsafe { vm(cx) };
    call.caller + 1 == frame
        && frame + 1 == vm.frames.len()
        && !call.completion.completes_on_general_path()
        && (!caller_runs_general(cx, call) || caller_loops(cx, call))
}

/// Whether `call`'s caller runs without a derived view, so the general path runs it. A caller
/// in another program (`PendingGeneralCall::caller_program`) is read in that program's table:
/// mandreel's `global_init` calls its emitters across programs, and returning into it derived a
/// view of all its 614K records for one run (peak RSS 110.9 -> 84.4 MB, no-jit).
fn caller_runs_general(cx: *mut LaneContext, call: &PendingGeneralCall) -> bool {
    let vm = unsafe { vm(cx) };
    let function = vm.frames[call.caller].function as usize;
    let views = match &call.caller_program {
        // SAFETY: the context's table holds the running program's views for the lane run.
        None => unsafe { &*(*cx).views },
        Some(saved) => match vm.programs.views_in_lane(saved.id) {
            Some(views) => views,
            None => return false,
        },
    };
    views
        .get(function)
        .is_some_and(|view| quench_runtime::vm::program_store::derived_lane_view(view).is_none())
}

/// Whether `call`'s caller loops, so its view repays itself where its loop runs on.
fn caller_loops(cx: *mut LaneContext, call: &PendingGeneralCall) -> bool {
    let vm = unsafe { vm(cx) };
    let program = call
        .caller_program
        .as_ref()
        .map_or(unsafe { (*cx).program }, |saved| saved.id);
    vm.programs
        .function_loops(program, vm.frames[call.caller].function)
}

/// A helper call to a callee the caller's code could call by its entry, which it compiled before: past
/// `late_call_calls` the body specializes again and a calling loop region's code goes (`LoopTier::late_callee`),
/// answered true so the call leaves the region. A settled site (`LaneContext::late_settled`) counts no more.
pub(crate) fn record_late_call(
    cx: *mut LaneContext,
    ip: Ip,
    target: &ScriptCallTarget,
    argc: u16,
) -> bool {
    // A loop region's direct call of another closure of the function it plans rebinds to it (`DirectCallee::bound`): the
    // site's plan stands, so the call counts as no late callee.
    // SAFETY: `cx` is the running lane's context, as the caller's lane run passes it.
    if unsafe { crate::compiled::direct_callee::rebind_closure(cx, ip, target, argc) } {
        return false;
    }
    if unsafe { (*cx).callee.late_settled } == ip {
        return false;
    }
    let vm = unsafe { vm(cx) };
    let Some(function) = innermost_function(cx, vm) else {
        return false;
    };
    let Some(caller) = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(super::program_store::derived_lane_view)
    else {
        return false;
    };
    if !caller.owns_record(ip) {
        return false;
    }
    if caller.note_late_call() {
        return late_callee_in_loops(cx, vm, ip, caller, function, target, argc);
    } else if caller.late_calls_settled() {
        unsafe { (*cx).callee.late_settled = ip }
    }
    false
}

/// The function of the innermost frame a late call is made from: a native callee's frame is linked, so it is
/// the activation's.
fn innermost_function(cx: *mut LaneContext, vm: &Vm) -> Option<u32> {
    match vm.lane_stack.top_frame() {
        Some(activation) => Some(activation.function()),
        None => vm
            .frames
            .get(unsafe { (*cx).frame() })
            .map(|frame| frame.function),
    }
}

/// The late call that `caller` counted past `late_call_calls` (`record_late_call`): a callee still warming is
/// counted again, else the caller respecializes and the loops of its region at `ip` answer whether the call
/// leaves them.
fn late_callee_in_loops(
    cx: *mut LaneContext,
    vm: &Vm,
    ip: Ip,
    caller: &LaneView,
    function: u32,
    target: &ScriptCallTarget,
    argc: u16,
) -> bool {
    // A callee still warming toward its body is called by its entry once it has one: count again until then.
    if callee_is_warming(cx, target) {
        caller.recount_late_calls();
        return false;
    }
    if direct_callee_in_lane(vm, caller, function, 0, argc, *target).is_none() {
        return false;
    }
    // SAFETY: the context's code memo is read and moved on this thread, as `LaneView::respecialize` requires.
    caller.respecialize(unsafe { code_memo(cx) });
    loops_at_call_leave(cx, caller, ip)
}

/// Whether the callee of a late call still warms toward its body: one the cost layer holds at its depth
/// (`held_at_depth`) warms toward none, so its callers plan the call as it is.
fn callee_is_warming(cx: *mut LaneContext, target: &ScriptCallTarget) -> bool {
    unsafe { &*(*cx).views }
        .get(target.function as usize)
        .and_then(super::program_store::derived_lane_view)
        .is_some_and(|own| own.warming() && !own.held_at_depth())
}

/// Whether a loop region of `caller` containing the call at `ip` leaves on it, each loop's
/// tier answering for itself.
fn loops_at_call_leave(cx: *mut LaneContext, caller: &LaneView, ip: Ip) -> bool {
    let (pc, region) = (
        unsafe { pc_in_view(caller.records(), ip) } as u32,
        unsafe { (*cx).region_payload } != 0,
    );
    caller
        .loops
        .iter()
        .filter(|site| region && (site.header..=site.backedge).contains(&pc))
        .fold(false, |left, site| {
            // SAFETY: as `caller.respecialize`; each transition borrows the code memo alone.
            site.tier.borrow_mut().late_callee(unsafe { code_memo(cx) }, site) | left
        })
}
