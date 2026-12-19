//! dispatch_fast: body exits.
#![allow(unused_imports)]
pub(crate) use crate::compiled::lane_words::region_payload_in_lane;
use super::*;
use quench_runtime::vm::engine_types::frame_handle::{Frame, Live, Retired};

/// Whether a body's run that ended at `exit` counts toward its feedback: a leave into a callee that only lacked a body while warming toward one
/// (`LaneContext::callee_warming`) does not, as the next run may find the callee's body. Only
/// a `Callee` leave reads the flag: the callee's own code may run nested bodies before the
/// leave resolves, whose other ends must not take it.
pub(super) fn leave_counts_in_lane(cx: *mut LaneContext, exit: crate::compiled::LaneExit) -> bool {
    // SAFETY: the running lane's context, read and reset by the run that left into the callee.
    exit != crate::compiled::LaneExit::Callee
        || !unsafe { std::mem::take(&mut (*cx).callee_warming) }
}

/// `LaneView::note_lane_body_end`, counting the retirement it makes in the VM's tier events.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn note_body_end_in_lane(
    cx: *mut LaneContext,
    own: &LaneView,
    exit: crate::compiled::LaneExit,
    left_new: impl FnOnce((Option<u32>, usize)),
) {
    // SAFETY: the context's code memo is read and moved on this thread, as at a run's end.
    if own.note_lane_body_end(unsafe { crate::compiled::lane_words::code_memo(cx) }, exit, false, left_new) {
        unsafe { vm(cx) }
            .programs
            .tier_events()
            .record(Event::Retired);
    }
}

pub(super) fn body_left_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    own: &LaneView,
    method: &crate::compiled::LaneMethod,
    exit: crate::compiled::LaneExit,
) -> (LaneBodyLeft, crate::compiled::LaneExit) {
    if exit == crate::compiled::LaneExit::Terminated {
        crate::compiled::u_jit::deopt::clear_deopt_frames();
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

/// The body left at a native call: the callee's activation the call made, entered at its entry.
fn callee_left_in_lane(cx: *mut LaneContext) -> LaneBodyLeft {
    let mut carried = Carried::script(cx);
    // SAFETY: `body_call_helper` set both before the body left.
    let (registers, resume) = unsafe { ((*cx).registers, (*cx).callee.callee_entry) };
    carried.acc = Slot::of(unsafe { (*cx).callee.callee_acc });
    LaneBodyLeft::Resume(registers, resume, carried)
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
            if let Some(children) = crate::compiled::u_jit::deopt::take_deopt_frames() {
                return own.resumed_leave(
                    cx,
                    (root, method),
                    exit,
                    resume_ujit_deopt_chain(cx, r, base, (own, method), pc, children),
                );
            }
            // The leaving body's sig at `pc` names the facts the frame holds there (`ExitTable::facts_of`).
            let held = method.map_or_else(Default::default, |body| body.exits.facts_of(crate::compiled::LaneExit::At(pc)));
            // SAFETY: `cx` is the running lane's context, as the body's exit passes it.
            let at = unsafe { loop_body::header_for_tier_up(cx, own, pc) }.unwrap_or(pc);
            let (frame, left) = body_resume_at_in_lane(cx, innermost_frame_in_lane(cx).retire(), r, own, at, &held);
            run_frame(cx, frame, left)
        }
        crate::compiled::LaneExit::Inlined { frame, pc } => {
            let method = method.expect("a leave inside an inlined callee is a lane body's");
            let (registers, resume, carried) = body_inlined_activation_in_lane(cx, r, base, InlinedRun::of_body(method), frame, pc);
            LaneBodyLeft::Resume(registers, resume, carried)
        }
        // A native call made its callee's activation and left the lane there.
        crate::compiled::LaneExit::Callee => callee_left_in_lane(cx),
        // SAFETY: the record that completes the activation is one of its function's.
        crate::compiled::LaneExit::Returned { pc, value } => LaneBodyLeft::Completed(unsafe { base.add(pc) }, value),
        crate::compiled::LaneExit::Retired { pc, value } => retired_at_in_lane(cx, r, pc, value),
    })
}

/// Reloads the heap bases the running body's rows read through the payload (`Vm::refresh_body_bases`), as
/// every call, construct and step helper of the body ends: the callee's run or an allocation may have
/// moved them.
///
/// # Safety
/// `context` is the running lane's.
#[unsafe(export_name = "quench_lane_refresh_body_bases")]
pub(crate) unsafe fn refresh_body_bases(context: u64) {
    let cx = context as usize as *mut LaneContext;
    // SAFETY: the caller's contract.
    unsafe { vm(cx).refresh_body_bases() };
}
const _: [unsafe fn(u64); 2] = [refresh_body_bases, crate::compiled::lane_interface::refresh_body_bases];


/// The helper a loop region's call row runs (`LaneHelper::RegionCall`): the call at `call_pc` of the
/// activation the lane context names, whose registers the region runs on, as `body_call_helper`
/// makes it, then the heap bases the region's payload holds reloaded (`LaneContext::region_payload`)
/// besides the body frame's, which the callee's run or an allocation may have moved.
///
/// # Safety
/// `context` is the running lane's, which the region entered (`region_payload_in_lane`), and `call_pc` a call record of its function.
#[unsafe(export_name = "quench_lane_region_call_in_lane")]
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
#[unsafe(export_name = "quench_lane_refresh_region_bases_of")]
pub(crate) unsafe fn refresh_region_bases_of(context: u64) {
    let cx = context as usize as *mut LaneContext;
    // SAFETY: the caller's contract.
    let payload = unsafe { (*cx).region_payload };
    if payload != 0 {
        unsafe { super::vm(cx).refresh_region_bases(payload, direct_calls_in_lane(cx)) };
    }
}
const _: [unsafe fn(u64); 2] = [refresh_region_bases_of, crate::compiled::lane_interface::refresh_region_bases_of];

/// Leaves the lane at `record`, where the running activation's body raised the exception in
/// `Vm::lane_raised`: the general loop unwinds from there, from the frames frameless
/// activations become first (`in_place_in_lane`).
pub(super) fn raised_exit_in_lane(cx: *mut LaneContext, record: Ip) -> Ip {
    let vm = unsafe { vm(cx) };
    let (function, throw_pc) = crate::compiled::raise_site_parts(vm.lane.raise_site);
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    if let Some(error) = vm.lane.completion.raised_mut() {
        error.capture_source_location(code, function, throw_pc);
    }
    if let Some(settled) = raised_windows::settle_raised_window(cx, record) {
        return settled;
    }
    if vm.lane_stack.has_frames() {
        // SAFETY: `record` is one of the running function's records.
        let call_pc = unsafe { record_pc(cx, record) };
        vm.defer_lane_call(cx, call_pc);
        vm.materialize_deferred_lane();
    }
    exit(cx, LaneExit::At((record) as usize))
}


/// `retired_left_in_lane` for the leave `LaneExit::Retired { pc, value }`: the retired caller's session, minted from the
/// decoded leave, which names the call and its value together.
pub(super) fn retired_at_in_lane(cx: *mut LaneContext, r: Registers, pc: usize, value: Value) -> LaneBodyLeft {
    let session = quench_rows::session::Session::<quench_rows::session::Retired<Value>>::retired(cx as usize as u64, pc, value);
    retired_left_in_lane(cx, r, session)
}
/// Where the lane continues an activation whose body was retired during its call at record `pc` (`LaneExit::Retired`):
/// the callee's `value` is written to the register the call names, and the activation resumes at the record after the
/// call on registers `r`, through the lens of its view (`body_resume_at_in_lane`): the residual for the current facts,
/// else the interpreter at that record (spec(p, ∅)). The running activation is the retired caller, the lane's innermost.
pub(super) fn retired_left_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    retired: quench_rows::session::Session<quench_rows::session::Retired<Value>>,
) -> LaneBodyLeft {
    // The retired caller resumes only through its session: the value lands at its call record first.
    let running = retired.resume(|call, value| {
        // SAFETY: the running activation's records start at the context's base, and `call` is a call record of its function.
        let record = unsafe { (*cx).base.add(call) };
        let register = usize::from(unsafe { (*record).a } & quench_runtime::bytecode::REGISTER_MASK);
        // SAFETY: the call names a register of its activation's window.
        unsafe { r.0.add(register).write(value) };
    });
    // SAFETY: the context's views outlive the lane run, and the running function's view is derived.
    let own = unsafe { own_view_in_lane(cx, running_function_in_lane(cx)) }
        .expect("a retired caller's activation runs in its own view");
    // A retired call's leave is a loop residual's, whose sig is not carried here: the frame enters the checked entry.
    let (frame, left) =
        body_resume_at_in_lane(cx, innermost_frame_in_lane(cx).retire(), r, own, running.at(), &Default::default());
    run_frame(cx, frame, left)
}

/// The lane takes the live frame a body's transfer resumed (`body_resume_at_in_lane`) together with the leave it
/// continues at: the handle names the activation the lane runs next, which must still stand on the lane stack. Taking
/// it here, rather than discarding it, keeps the one owner of the live handle until the lane resumes.
pub(super) fn run_frame(cx: *mut LaneContext, frame: Frame<Live>, left: LaneBodyLeft) -> LaneBodyLeft {
    debug_assert!(
        frame.index() < unsafe { vm(cx) }.lane_stack.activation_count(),
        "a resumed frame names an activation the lane stack holds"
    );
    left
}

/// The lane's innermost activation as a live handle: the frame a body's leave retires before it transfers.
pub(super) fn innermost_frame_in_lane(cx: *mut LaneContext) -> Frame<Live> {
    Frame::innermost(unsafe { vm(cx) }.lane_stack.activation_count())
}

/// Where the lane continues after a body left at `pc` of `own`'s function on registers `r`: the
/// target of the leave (`loop_resume::target`), its published BaseJIT code where that code
/// re-enters at `pc` and reads no accumulator, else the interpreter at the record, with the
/// accumulator that record reads. `held` are the facts of the leaving frame, which pick the entry
/// the residual is entered at (`resume_residual`). The retired `frame` is consumed by the transfer;
/// the live handle it returns is the frame resuming at `pc`.
pub(super) fn body_resume_at_in_lane(
    cx: *mut LaneContext,
    frame: Frame<Retired>,
    r: Registers,
    own: &LaneView,
    pc: usize,
    held: &quench_runtime::vm::engine_types::FrameFacts,
) -> (Frame<Live>, LaneBodyLeft) {
    let memo = unsafe { vm(cx) }.specializations();
    let target = loop_resume::target(cx, r, own, memo, pc as u32);
    frame.transfer(
        target,
        pc,
        |entered, at| loop_resume::resume_residual(cx, r, entered, at as u32, held),
        |pc| {
            let mut carried = Carried::script(cx);
            if let Some(register) = loop_resume::accumulator_at(own, pc) {
                carried.acc = Slot::of(r.get(Register::from_raw(register)));
            }
            // SAFETY: the body leaves at a PC of the function, whose records are contiguous.
            LaneBodyLeft::Resume(r, unsafe { (*cx).base.add(pc) }, carried)
        },
    )
}

/// Whether activating `target` leaves the running program. A target from
/// `LaneStack::resolved.script_targets` never does: `Vm::script_call_holds` admitted it for the VM's
/// active program, which is the lane's (`enter_program_in_lane` sets both), so the fast call
/// forms take that fact as proven (`MAY_CROSS` false) and only the general activation asks.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn crosses_in_lane<const MAY_CROSS: bool>(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
) -> bool {
    MAY_CROSS && target.program() != unsafe { (*cx).program }
}

fn resume_ujit_deopt_chain(
    cx: *mut LaneContext,
    mut cur_regs: Registers,
    mut cur_base: Ip,
    (own, root_method): (&LaneView, Option<&crate::compiled::LaneMethod>),
    mut cur_call_pc: usize,
    children: Vec<crate::compiled::u_jit::deopt::DeoptFrame>,
) -> LaneBodyLeft {
    let vm_ref = unsafe { vm(cx) };
    let code = unsafe { &*(*cx).code };
    let mut cur_view: *const LaneView = own;
    let mut iter = children.into_iter().rev().peekable();
    while let Some(frame) = iter.next() {
        let Some((next_regs, next_base, next_view)) =
            push_deopt_frame(cx, vm_ref, code, (cur_regs, cur_base, cur_call_pc), &frame)
        else {
            break;
        };
        (cur_regs, cur_base, cur_view, cur_call_pc) =
            (next_regs, next_base, next_view, frame.pc as usize);
        if iter.peek().is_none()
            && let Some((inl_frame, inl_pc)) = frame.inlined_exit
        {
            return resume_deopt_inlined(
                cx,
                (cur_regs, cur_base, cur_view),
                (own, root_method, frame.function_id),
                (inl_frame, inl_pc, &frame.inlined_scratch),
            );
        }
    }
    let carried = carried_at_in_lane(cx, cur_view, cur_regs, cur_call_pc as u32);
    LaneBodyLeft::Resume(cur_regs, unsafe { cur_base.add(cur_call_pc) }, carried)
}

fn push_deopt_frame(
    cx: *mut LaneContext,
    vm_ref: &mut Vm,
    code: &ResidualProgram,
    (mut cur_regs, cur_base, cur_call_pc): (Registers, Ip, usize),
    frame: &crate::compiled::u_jit::deopt::DeoptFrame,
) -> Option<(Registers, Ip, *const LaneView)> {
    if vm_ref.lane_stack.activation_count() >= quench_runtime::stack::GuestCallGuard::remaining() {
        return None;
    }
    let target = resolve_deopt_target(vm_ref, code, frame);
    if !activation_room_in_lane(vm_ref, &target) {
        vm_ref.lane_stack.make_room(cx, usize::from(target.room));
        cur_regs = unsafe { (*cx).registers };
    }
    let call_ip = unsafe { cur_base.add(cur_call_pc) };
    let this = Value::from_bits(frame.this_bits);
    let (next_regs, _) = LanePlainEntry::<false, false>::new(
        cx,
        (cur_regs, call_ip),
        &target,
        cur_regs.0.cast_const(),
        (this, false),
    )
    .enter(0);
    let copy_len = frame.regs.len().min(usize::from(target.registers));
    if copy_len > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(frame.regs.as_ptr(), next_regs.0, copy_len);
        }
    }
    Some((next_regs, unsafe { (*cx).base }, target.view))
}

fn resolve_deopt_target(
    vm_ref: &mut Vm,
    code: &ResidualProgram,
    frame: &crate::compiled::u_jit::deopt::DeoptFrame,
) -> ScriptCallTarget {
    if frame.callee_bits != 0 {
        let callee = Value::from_bits(frame.callee_bits);
        if let Some(target) = vm_ref.script_call_entry(callee) {
            return unsafe { *target };
        }
        if let Some(target) = vm_ref.resolve_call_target_in_lane(code, callee, true) {
            return target;
        }
    }
    vm_ref
        .lane_stack
        .function_target(vm_ref.active.program, frame.function_id, false)
        .expect("deopted u-jit frame target resolves")
}

fn resume_deopt_inlined(
    cx: *mut LaneContext,
    (regs, base, view): (Registers, Ip, *const LaneView),
    (own, root_method, fn_id): (&LaneView, Option<&crate::compiled::LaneMethod>, u32),
    (inl_frame, inl_pc, src_scratch): (u32, u32, &[Value]),
) -> LaneBodyLeft {
    let scratch = &mut unsafe { &mut *crate::compiled::lane_body_context::frame_in_lane() }.scratch;
    if scratch.len() < src_scratch.len() {
        scratch.resize(src_scratch.len(), Value::UNDEFINED);
    }
    scratch[..src_scratch.len()].copy_from_slice(src_scratch);
    let view_ref = unsafe { &*view };
    let is_root = fn_id == own.function.raw();
    let owned_pub = (!is_root).then(|| {
        view_ref
            .installed()
            .map(|live| live.method.clone())
            .or_else(|| view_ref.tier().retired.borrow().last().cloned())
    });
    let leased = owned_pub.flatten().and_then(|m| m.lease());
    let pinned = (!is_root && leased.is_none())
        .then(|| view_ref.tier().pinned.borrow().last().cloned())
        .flatten();
    let last_method = if is_root {
        root_method
    } else {
        leased.as_deref().or(pinned.as_deref())
    }
    .expect("inlined deopt frame has published LaneMethod");
    let (r, resume, carried) = body_inlined_activation_in_lane(
        cx,
        regs,
        base,
        InlinedRun::of_body(last_method),
        inl_frame as usize,
        inl_pc,
    );
    LaneBodyLeft::Resume(r, resume, carried)
}
