//! dispatch_fast: body exits.
#![allow(unused_imports)]
use super::*;

/// Whether a body's run that ended at `exit` counts toward its retirement and
/// reoptimization: a leave into a callee that only lacked a body while warming toward one
/// (`LaneContext::callee_warming`) does not, as the next run may find the callee's body. Only
/// a `Callee` leave reads the flag: the callee's own code may run nested bodies before the
/// leave resolves, whose other ends must not take it.
pub(super) fn leave_counts_in_lane(cx: *mut LaneContext, exit: crate::compiled::LaneExit) -> bool {
    // SAFETY: the running lane's context, read and reset by the run that left into the callee.
    exit != crate::compiled::LaneExit::Callee
        || !unsafe { std::mem::take(&mut (*cx).callee_warming) }
}

/// With diagnostics, counts a leave of `own`'s body into a warming callee, which
/// `leave_counts_in_lane` keeps from its feedback, in the view's report.
pub(super) fn note_warming_leave_in_lane(cx: *mut LaneContext, own: &LaneView) {
    if unsafe { vm(cx) }.programs.js_jit_diagnostics_enabled() {
        own.tier()
            .body_stats
            .warming_leaves
            .set(own.tier().body_stats.warming_leaves.get() + 1);
    }
}

/// Counts a run of `own`'s body that ended at `exit` on its typed edge (`ExitTable::cross`), and in the diagnostics leave table.
#[inline(always)]
pub(super) fn record_end_in_lane(
    cx: *mut LaneContext,
    own: &LaneView,
    method: &crate::compiled::LaneMethod,
    exit: crate::compiled::LaneExit,
) {
    crate::compiled::fallback_sites::body_ended(cx, method, exit);
    method.exits.cross(exit);
    if unsafe { vm(cx) }.programs.js_jit_diagnostics_enabled() {
        own.tier().body_stats.ended(
            exit,
            &method.exits,
            &method.inlined,
            crate::compiled::take_lane_exit_line(),
        );
    }
}

/// `LaneView::note_lane_body_end`, counting the retirement it makes in the VM's tier events.
#[inline(always)]
pub(super) fn note_body_end_in_lane(
    cx: *mut LaneContext,
    own: &LaneView,
    exit: crate::compiled::LaneExit,
    left_new: impl FnOnce((Option<u32>, usize)),
) {
    if own.note_lane_body_end(exit, false, left_new) {
        unsafe { vm(cx) }
            .programs
            .tier_events()
            .record(Event::Retired);
    }
}

/// Counts an entry whose body the lane could not leave inside of (`body_admits_in_lane`): in the VM's
/// tier events and, with diagnostics, the view's report.
#[cold]
pub(super) fn body_refused_in_lane(vm: &Vm, own: &LaneView) {
    vm.program_state
        .programs
        .tier_events()
        .record(Event::Refused);
    if vm.program_state.programs.js_jit_diagnostics_enabled() {
        own.tier()
            .body_stats
            .refused
            .set(own.tier().body_stats.refused.get() + 1);
    }
}

pub(super) fn body_left_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    own: &LaneView,
    method: &crate::compiled::LaneMethod,
    exit: crate::compiled::LaneExit,
) -> (LaneBodyLeft, crate::compiled::LaneExit) {
    record_end_in_lane(cx, own, method, exit);
    if exit == crate::compiled::LaneExit::Terminated {
        // A fault can bypass the native exit's register snapshots. Discard its
        // native frames instead of materializing stale homes for guest execution.
        native_frames::discard_frames(cx);
        return (LaneBodyLeft::Terminated, exit);
    }
    crate::compiled::admission::retire_after_native(unsafe { vm(cx) }, || {
        !matches!(exit, crate::compiled::LaneExit::Returned { .. })
            || native_frames::left_native_frames(cx)
    });
    let feedback = method.feedback(exit, unsafe { &*(*cx).code });
    (
        frames_resumed_in_lane(cx, r, (own, Some(method)), exit),
        feedback,
    )
}

/// The activation a leave resumes in: the one the leaving body ran in for a native call's callee, else
/// the innermost frame a native-frame advance made the running one, where there is one.
pub(super) fn resumed_activation_in_lane<'a>(
    cx: *mut LaneContext,
    r: Registers,
    (own, root): (&'a LaneView, Option<&'a crate::compiled::LaneMethod>),
    callee: bool,
) -> (
    Registers,
    &'a LaneView,
    Option<&'a crate::compiled::LaneMethod>,
) {
    if callee {
        return (r, own, root);
    }
    match native_frames::advance_into_frames(cx) {
        // SAFETY: the advance made the innermost frame the running activation.
        Some((own, method)) => (unsafe { (*cx).registers }, own, Some(method)),
        None => (r, own, root),
    }
}

/// Where the lane continues after native code of the activation with registers `r`, a body of
/// `root`'s or a region's, left with `exit`: in the innermost of the native frames it left inside, which
/// the lane links and continues in first (`native_frames::advance_into_frames`; a leave into a callee's
/// activation already linked them and went on in it), then at the record `exit` names there, or the
/// innermost's completion. `own` is the activation's view; `root` the body that ran, where one did,
/// whose inlined frames an `exit` that was not inside a native frame names.
pub(super) fn frames_resumed_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    (own, root): (&LaneView, Option<&crate::compiled::LaneMethod>),
    exit: crate::compiled::LaneExit,
) -> LaneBodyLeft {
    let callee = matches!(exit, crate::compiled::LaneExit::Callee);
    let (r, own, method) = resumed_activation_in_lane(cx, r, (own, root), callee);
    // SAFETY: the running activation's records start at the context's base.
    let base = unsafe { (*cx).base };
    own.resumed_leave(cx, (root, method), exit, match exit.resumed() {
        // SAFETY: the record that raised is one of the activation's function.
        crate::compiled::LaneExit::Threw { pc } => LaneBodyLeft::Raised(unsafe { base.add(pc) }),
        crate::compiled::LaneExit::Terminated | crate::compiled::LaneExit::Entry | crate::compiled::LaneExit::Stub => unreachable!("termination leaves before recovery; an entry leave or an unentered call resumes at its first record"),
        crate::compiled::LaneExit::At(pc) => {
            body_resume_at_in_lane(cx, r, own, loop_body::header_for_tier_up(cx, own, pc).unwrap_or(pc))
        }
        crate::compiled::LaneExit::Inlined { frame, pc } => {
            let method = method.expect("a leave inside an inlined callee is a lane body's");
            let (registers, resume, carried) = body_inlined_activation_in_lane(cx, r, base, InlinedRun::of_body(method), frame, pc);
            LaneBodyLeft::Resume(registers, resume, carried)
        }
        // A native call made its callee's activation and left the lane there.
        crate::compiled::LaneExit::Callee => {
            let mut carried = Carried::script(cx);
            // SAFETY: `body_call_helper` set both before the body left.
            let (registers, resume) = unsafe { ((*cx).registers, (*cx).callee.callee_entry) };
            carried.acc = Slot::of(unsafe { (*cx).callee.callee_acc });
            LaneBodyLeft::Resume(registers, resume, carried)
        }
        // SAFETY: the record that completes the activation is one of its function's.
        crate::compiled::LaneExit::Returned { pc, value } => LaneBodyLeft::Completed(unsafe { base.add(pc) }, value),
    })
}

/// Reloads the heap bases the running body's rows read through the payload (`Vm::refresh_body_bases`), as
/// every call, construct and step helper of the body ends: the callee's run or an allocation may have
/// moved them.
///
/// # Safety
/// `context` is the running lane's.
pub(crate) unsafe fn refresh_body_bases(context: u64) {
    let cx = context as usize as *mut LaneContext;
    // SAFETY: the caller's contract.
    unsafe { vm(cx).refresh_body_bases() };
}

/// Names `payload`, the dispatch of the native loop region that runs on the activation of the lane
/// `context`, to the helpers its rows call (`region_call_in_lane`), and returns the one it replaces:
/// a region's calls run lane code that may enter regions of its own.
///
/// # Safety
/// `context` is the running lane's.
pub(crate) unsafe fn region_payload_in_lane(context: usize, payload: usize) -> usize {
    // SAFETY: the caller's contract.
    std::mem::replace(
        unsafe { &mut (*(context as *mut LaneContext)).region_payload },
        payload,
    )
}

/// The helper a loop region's call row runs (`LaneHelper::RegionCall`): the call at `call_pc` of the
/// activation the lane context names, whose registers the region runs on, as `body_call_helper`
/// makes it, then the heap bases the region's payload holds reloaded (`LaneContext::region_payload`)
/// besides the body frame's, which the callee's run or an allocation may have moved.
///
/// # Safety
/// `context` is the running lane's, which the region entered (`region_payload_in_lane`), and `call_pc` a call record of its function.
pub(crate) unsafe extern "C" fn region_call_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    // SAFETY: the caller's contract.
    let (status, _) = unsafe { body_calls::body_call_status(context, call_pc) };
    // The heap bases may have moved, and a call that went through the lane zeroed the bound the
    // run's direct calls check (`LaneStack::frames_changed`), in place or not: both are bound again
    // (`refresh_region_bases`), else every later call of the run takes this helper.
    // SAFETY: the caller's contract.
    unsafe { refresh_region_bases_of(context) };
    status
}

/// Reloads the heap bases of the native loop region the lane context `context` names (`region_payload_in_lane`), where
/// one runs: the one refresh every lane helper a region's rows call ends with (`region_call_in_lane`, `body_general_step`,
/// `vm_operation_step`), so a row after any of them reads current bases (`Vm::refresh_region_bases`). Zero payload: no-op.
///
/// # Safety
/// `context` is the running lane's.
pub(crate) unsafe fn refresh_region_bases_of(context: u64) {
    let cx = context as usize as *mut LaneContext;
    // SAFETY: the caller's contract.
    let payload = unsafe { (*cx).region_payload };
    if payload != 0 {
        unsafe { super::vm(cx).refresh_region_bases(payload, direct_calls_in_lane(cx)) };
    }
}

/// Leaves the lane at `record`, where the running activation's body raised the exception in
/// `Vm::lane_raised`: the general loop unwinds from there, from the frames frameless
/// activations become first (`in_place_in_lane`).
pub(super) fn raised_exit_in_lane(cx: *mut LaneContext, record: Ip) -> Ip {
    let vm = unsafe { vm(cx) };
    let (function, throw_pc) = crate::compiled::raise_site_parts(vm.lanes.lane_raise_site);
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if let Some(error) = vm.lanes.lane_completion.raised_mut() {
        error.capture_source_location(code, function, throw_pc);
    }
    if let Some(settled) = raised_windows::settle_raised_window(cx, record) {
        return settled;
    }
    if vm.lanes.lane_stack.has_frames() {
        // SAFETY: `record` is one of the running function's records.
        let call_pc = unsafe { record_pc(cx, record) } as usize;
        vm.lanes.lane_deferred = Some(DeferredLaneCall {
            cx: cx.cast(),
            call_pc,
            frames: vm.call_stack.frames.len(),
        });
        vm.materialize_deferred_lane();
    }
    exit(record)
}

/// Where the lane continues after a body left at `pc` of `own`'s function on registers `r`: in
/// the loop's published BaseJIT code where it has a resume stub for `pc` (`loop_resume`),
/// else at the record, with the accumulator that record reads.
pub(super) fn body_resume_at_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    own: &LaneView,
    pc: usize,
) -> LaneBodyLeft {
    let accumulator = own
        .accumulator_registers
        .get(pc)
        .copied()
        .filter(|&register| register != NO_ACCUMULATOR);
    if accumulator.is_none()
        && let Some(left) = loop_resume::resume_loop(cx, r, own, pc)
    {
        return left;
    }
    let mut carried = Carried::script(cx);
    if let Some(register) = accumulator {
        carried.acc = Slot::of(r.get(register));
    }
    // SAFETY: the body leaves at a PC of the function, whose records are contiguous.
    LaneBodyLeft::Resume(r, unsafe { (*cx).base.add(pc) }, carried)
}

/// Whether activating `target` leaves the running program. A target from
/// `LaneStack::resolved.script_targets` never does: `Vm::script_call_holds` admitted it for the VM's
/// active program, which is the lane's (`enter_program_in_lane` sets both), so the fast call
/// forms take that fact as proven (`MAY_CROSS` false) and only the general activation asks.
#[inline(always)]
pub(super) fn crosses_in_lane<const MAY_CROSS: bool>(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
) -> bool {
    MAY_CROSS && target.program() != unsafe { (*cx).program }
}
