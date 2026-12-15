//! dispatch_fast: frame calls of the lane, entered directly or pushed as the general loop pushes them.
use super::*;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;
use crate::dispatch_fast::proof::{self, Why};

/// One frame call of the lane: `callee`, resolved to the in-loop `target`, with receiver `this`
/// and the arguments `passed` (the call window's, or a forwarded call's list).
struct FrameCall<'a> {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &'a LaneInstruction,
    target: (ProgramId, u32, Value),
    callee: Value,
    this: Value,
    passed: FrameCallArguments<'a>,
}

impl FrameCall<'_> {
    /// Whether the call's result completes its caller (`RETURN_REGISTER`).
    fn returns(&self) -> bool {
        self.i.returns_from_frame()
    }
}

/// `frame_call_in_lane`'s call of `callee`, resolved to the in-loop `target`, with receiver
/// `this` and the call window's values past its first `skip` (a forwarded call's own
/// arguments, `Vm::forwarded_call`): entered directly when the JavaScript tier promoted it, else
/// activated in the lane where the lane has a frameless target, else pushed as the general loop's
/// in-loop call pushes it.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::dispatch_fast) fn push_frame_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: (ProgramId, u32, Value),
    callee: Value,
    this: Value,
    passed: FrameCallArguments<'_>,
) -> Resumed {
    let call = FrameCall {
        cx,
        r,
        ip,
        i,
        target,
        callee,
        this,
        passed,
    };
    let vm = unsafe { vm(cx) };
    if !frame_target_admitted(cx, vm, (target.0, target.1)) {
        return Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)));
    }
    if let Some(resumed) = enter_promoted_call_in_lane(&call, vm) {
        return resumed;
    }
    if let Some(resumed) = activate_frame_call_in_lane(&call) {
        return resumed;
    }
    loop_frame_in_lane(&call, vm)
}

/// Activates the callee as a lane activation, as the script call miss does, where the lane has a frameless
/// target for it (`passed_target_in_lane`): the arguments are copied out of the call window first, since the
/// activation may grow the lane's stacks. `None` leaves the callee to a frame.
fn activate_frame_call_in_lane(call: &FrameCall) -> Option<Resumed> {
    // SAFETY: the running lane's context outlives the call.
    let vm = unsafe { vm(call.cx) };
    let args = smallvec::SmallVec::<[Value; INLINE_ARGUMENTS]>::from_slice(direct_call_arguments(
        call.r,
        call.i,
        call.passed,
    ));
    let target = passed_target_in_lane(call.cx, call.callee)?;
    let this = call_this_in_lane(vm, &target, call.this)?;
    Some(
        match activate_passed_in_lane(call.cx, call.r, call.ip, &target, &args, this) {
            Ok((registers, base)) => Resumed::At(registers, base, Carried::script(call.cx)),
            Err(next) => Resumed::Exit(next),
        },
    )
}

/// The activation of a frame call row (`CallForm::frame`, `CallActivation`): the callee the general loop
/// pushes as a body (`Vm::in_loop_call_target`), pushed with the `this` the row bound
/// (`push_frame_call_in_lane`). A callee the loop starts instead (an async body's job, a generator's
/// window) starts here; any other leaves the lane, its record resolving anew.
///
/// # Safety
/// `context` is the running lane's context and `record` the call record at `ip` of the caller's registers `r`.
pub(in crate::dispatch_fast) unsafe fn frame_call_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    record: *const LaneInstruction,
    _target: *const ScriptCallTarget,
    _depth: usize,
    this: Value,
) -> Resumed {
    // SAFETY: the function's contract; the context's program outlives the lane run.
    let (vm, i, code) = unsafe { (vm(cx), &*record, &*(*cx).code) };
    let callee = r.get(Register::from_raw(i.b));
    // SAFETY: the context outlives the lane run.
    if unsafe { hosts_script_calls_in_lane(cx) }
        && let Some(target) = vm.in_loop_call_target(code, callee)
    {
        return push_frame_call_in_lane(
            cx,
            r,
            ip,
            i,
            target,
            callee,
            this,
            FrameCallArguments::Window(0),
        );
    }
    started_call_in_lane(cx, r, ip, i, callee)
}

/// A callee the general loop does not push as a body: an async body's job or a generator's window started
/// in place; any other leaves the lane, its record resolving anew.
fn started_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
) -> Resumed {
    super::start_async_call_in_lane(cx, r, ip, i, callee)
        .or_else(|| generator_windows::start_called_generator(cx, r, ip, i, callee))
        .unwrap_or_else(|| {
            requicken(cx, ip, script_call_handler(i.imm()), Why::WIDEN);
            Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)))
        })
}

/// `frame_call_row`, installed as record `i`'s handler at `ip` from now on.
pub(in crate::dispatch_fast) fn frame_call_form(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
) -> Option<LaneRow> {
    let (row, proof) = proof::calls::frame_call(cx, i)?;
    requicken(cx, ip, row, Why::quicken(proof));
    Some(row)
}

/// The frame call row of record `i` (`CallForm::frame`), returning its callee's completion where the record
/// does; `None` for a returning record the lane does not admit (`returning_call_admitted`).
pub(in crate::dispatch_fast) fn frame_call_row(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<LaneRow> {
    use protocol_misses::script_call::{FRAME, RETURNS};
    if !i.returns_from_frame() {
        return Some(call_row::<{ protocol_family::SCRIPT_CALL | FRAME as u16 }>());
    }
    returning_call_admitted(cx)
        .then(call_row::<{ protocol_family::SCRIPT_CALL | (FRAME | RETURNS) as u16 }>)
}

/// Whether the lane runs a frame call to its target itself. A callee of another program runs in the
/// lane only where the lane admits its program. A callee that has not made its deferred runs takes
/// the general path, as a lane call's does (`ProgramStore::call_may_derive_in_lane`): entering its
/// frame here derived its view at its first call, a callee run once included (jiti npm scenario:
/// -2.1% instructions).
fn frame_target_admitted(
    cx: *mut LaneContext,
    vm: &mut Vm,
    (program, function): (ProgramId, u32),
) -> bool {
    let same_program = program == unsafe { (*cx).program };
    (same_program
        || vm
            .programs
            .residual(program)
            .is_some_and(|callee_code| vm.admits_in_lane(program, callee_code)))
        && vm.call_may_derive_in_lane(program, function)
}

/// Enters a callee the JavaScript tier promoted directly, as the general loop's in-loop call enters
/// it (`Vm::js_jit_compiled_call`). `None` leaves the call to the lane activation or the frame: a guard
/// miss, or a call that returns its callee's completion.
fn enter_promoted_call_in_lane(call: &FrameCall, vm: &mut Vm) -> Option<Resumed> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*call.cx).code };
    let arguments = direct_call_arguments(call.r, call.i, call.passed);
    let (program, function, _) = call.target;
    let value = vm.js_jit_compiled_call(code, (program, function), call.returns(), arguments)?;
    call.r.set(call.i.a, value);
    Some(Resumed::At(
        call.r,
        following(call.ip),
        Carried::script(call.cx),
    ))
}

/// The values a promoted callee is entered with directly: the call window's values past its first
/// `skip` (a forwarded call's own arguments), or the applied list.
pub(in crate::dispatch_fast) fn direct_call_arguments<'a>(
    r: Registers,
    i: &LaneInstruction,
    passed: FrameCallArguments<'a>,
) -> &'a [Value] {
    match passed {
        FrameCallArguments::Window(skip) => {
            let (window, argc) = call_window(i);
            // SAFETY: the call's window is registers of the running function, which the direct
            // call only reads before any frame is pushed.
            unsafe { std::slice::from_raw_parts(r.0.add(window + skip), argc - skip) }
        }
        FrameCallArguments::List(list) => list,
    }
}

/// Pushes the callee's frame as the general loop's in-loop call pushes it, after the lane's
/// activations have become frames.
fn loop_frame_in_lane(call: &FrameCall, vm: &mut Vm) -> Resumed {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*call.cx).code };
    // SAFETY: the lane context is live while its run materializes.
    unsafe { vm.materialize_lane_activations(call.cx) };
    // The caller is now the innermost frame, its registers the frame's.
    let (frame, r) = unsafe { ((*call.cx).frame(), (*call.cx).registers) };
    // SAFETY: the call record lies in the running view.
    let call_pc = unsafe { record_pc(call.cx, call.ip) };
    let arguments = pushed_call_arguments(r, call.i, call.passed);
    // SAFETY: the call's window is registers of the caller frame, which the push neither
    // moves nor frees before it copies them; a list outlives the push.
    let pushed = vm.push_in_loop_call(
        code,
        frame,
        call_pc + 1,
        call.target,
        call.callee,
        call.this,
        unsafe { &*arguments },
        quench_runtime::bytecode::Register::from_raw(call.i.a & quench_runtime::bytecode::REGISTER_MASK),
    );
    pushed_frame_in_lane(
        call.cx,
        vm,
        (frame, call_pc, call.ip),
        call.returns(),
        pushed,
    )
}

/// The values a pushed frame copies: the call window's past the forwarded call's `skip` (its own
/// arguments, read again once the caller is a frame), or the applied list.
fn pushed_call_arguments(
    r: Registers,
    i: &LaneInstruction,
    passed: FrameCallArguments<'_>,
) -> *const [Value] {
    match passed {
        FrameCallArguments::Window(skip) => {
            let (window, argc) = call_window(i);
            // SAFETY: the call's window is registers of the caller frame, which the push neither
            // moves nor frees before it copies them; a list outlives the push.
            unsafe { std::ptr::slice_from_raw_parts(r.0.add(window + skip), argc - skip) }
        }
        FrameCallArguments::List(list) => list,
    }
}

/// The frame a pushed in-loop call made (`Vm::push_in_loop_call`) is entered here: its pending call
/// completes the caller on return, and the callee's program runs executing where the callee belongs
/// to another one. A failed push (the guest call depth) throws at the call, as the general path's.
fn pushed_frame_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    (frame, call_pc, ip): (usize, usize, Ip),
    returns: bool,
    pushed: Option<Result<StepResult, JsError>>,
) -> Resumed {
    match pushed {
        Some(Ok(StepResult::PushFrame {
            destination,
            callee,
            call_guard,
            completion,
        })) => {
            let caller_program = crossed_program_in_lane(cx, vm, frame + 1);
            // SAFETY: the general loop's pending calls outlive the lane run.
            unsafe { &mut *(*cx).pending }.push(PendingGeneralCall {
                callee,
                record: CallRecord {
                    caller: frame,
                    caller_cursor: None,
                    call_pc: call_pc as u32,
                    destination,
                    completion,
                    returns,
                    call_guard: Some(call_guard),
                    caller_program,
                },
            });
            enter_pushed_frame_in_lane(cx, vm, frame)
        }
        Some(Err(error)) => {
            vm.lane.completion.raise(error);
            Resumed::Exit(exit(cx, LaneExit::At((ip) as usize)))
        }
        _ => Resumed::Exit(exit(cx, LaneExit::At((ip) as usize))),
    }
}

/// Enters the frame a push made above `caller`: the pushed frame's guard narrows the activations
/// the thread admits, and the tier observes the frame's entry as the general loop's would.
fn enter_pushed_frame_in_lane(cx: *mut LaneContext, vm: &mut Vm, caller: usize) -> Resumed {
    vm.lane_stack.refresh_activation_limit();
    // A native result continues at the `Return` that completes the frame.
    let callee_frame = caller + 1;
    // SAFETY: the context's program, now the callee's, outlives the lane run.
    if let Some(return_pc) = vm.js_tier_frame_entry(unsafe { &*(*cx).code }, callee_frame) {
        vm.frames[callee_frame].pc = return_pc;
    }
    enter_script_frame_in_lane(cx, callee_frame)
}

/// The caller's program a call into the pushed frame `callee` restores on return, where the callee belongs
/// to another program: that one runs in its own, set aside as the loop's push does.
fn crossed_program_in_lane(
    cx: *mut LaneContext,
    vm: &Vm,
    callee: usize,
) -> Option<quench_runtime::vm::dispatch_frame::SavedProgram> {
    let program = vm.frames[callee].program;
    (program != unsafe { (*cx).program }).then(|| enter_callee_program_in_lane(cx, vm, program))
}

/// Makes `program` the executing program for a frame call into it, returning the caller's program
/// the call restores on return.
fn enter_callee_program_in_lane(
    cx: *mut LaneContext,
    vm: &Vm,
    program: ProgramId,
) -> quench_runtime::vm::dispatch_frame::SavedProgram {
    // SAFETY: the general loop's executing program outlives the lane run.
    let executing = unsafe { &mut *(*cx).executing };
    let saved = quench_runtime::vm::dispatch_frame::SavedProgram {
        id: executing.id,
        retained: std::mem::replace(&mut executing.retained, vm.programs.get(program)),
    };
    executing.id = program;
    enter_program_in_lane(cx, program);
    saved
}
