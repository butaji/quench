//! dispatch_fast: frame calls of the lane, entered directly or pushed as the general loop pushes them.
use super::*;

/// `frame_call_in_lane`'s call of `callee`, resolved to the in-loop `target`, with receiver
/// `this` and the call window's values past its first `skip` (a forwarded call's own
/// arguments, `Vm::forwarded_call`): entered directly when the JavaScript tier promoted it,
/// else pushed as the general loop's in-loop call pushes it.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn push_frame_call_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: (ProgramId, u32, Value),
    callee: Value,
    this: Value,
    passed: FrameCallArguments<'_>,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if !frame_call_admitted(cx, vm, target) {
        return Resumed::Exit(exit(ip));
    }
    // A function the JavaScript tier promoted is entered directly, as the general loop's
    // in-loop call enters it (`Vm::js_jit_compiled_call`); a guard miss pushes its frame. A
    // forwarded call is pushed, as the general loop's (`Vm::try_inline_call_apply`).
    if let Some(arguments) = direct_call_arguments(r, i, passed)
        && let Some(value) = vm.js_jit_compiled_call(code, (target.0, target.1), returns, arguments)
    {
        r.set(i.a, value);
        return Resumed::At(r, following(ip), Carried::script(cx));
    }
    vm.materialize_lane_activations(cx);
    // The caller is now the innermost frame, its registers the frame's.
    let (frame, r) = unsafe { ((*cx).frame(), (*cx).registers) };
    // SAFETY: the call record lies in the running view.
    let call_pc = unsafe { record_pc(cx, ip) } as usize;
    let destination = i.a & quench_runtime::bytecode::REGISTER_MASK;
    let arguments = pushed_call_arguments(r, i, passed);
    // SAFETY: the call's window is registers of the caller frame, which the push neither
    // moves nor frees before it copies them; a list outlives the push.
    let pushed = vm.push_in_loop_call(
        code,
        frame,
        call_pc + 1,
        target,
        callee,
        this,
        unsafe { &*arguments },
        destination,
    );
    pushed_frame_in_lane(cx, vm, ip, frame, call_pc, target, returns, pushed)
}

/// Whether the lane runs a frame call to `target` itself. A callee of another program runs in the
/// lane only where the lane admits its program. A callee that has not made its deferred runs takes
/// the general path, as a lane call's does (`ProgramStore::call_may_derive_in_lane`): entering its
/// frame here derived its view at its first call, a callee run once included (jiti npm scenario:
/// -2.1% instructions).
fn frame_call_admitted(cx: *mut LaneContext, vm: &mut Vm, target: (ProgramId, u32, Value)) -> bool {
    let same_program = target.0 == unsafe { (*cx).program };
    (same_program
        || vm
            .programs
            .residual(target.0)
            .is_some_and(|callee_code| vm.admits_in_lane(target.0, callee_code)))
        && vm.call_may_derive_in_lane(target.0, target.1)
}

/// The arguments a promoted callee is entered with directly: the call window's own, or the applied
/// list. `None` pushes the frame instead, as a forwarded call past its first arguments does.
fn direct_call_arguments<'a>(
    r: Registers,
    i: &LaneInstruction,
    passed: FrameCallArguments<'a>,
) -> Option<&'a [Value]> {
    match passed {
        FrameCallArguments::Window(skip) => (skip == 0).then(|| {
            let (window, argc) = call_window(i);
            // SAFETY: the call's window is registers of the running function, which the direct
            // call only reads.
            unsafe { std::slice::from_raw_parts(r.0.add(window), argc) }
        }),
        FrameCallArguments::List(list) => Some(list),
    }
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

/// The frame a pushed in-loop call makes (`Vm::push_in_loop_call`): its pending call completes the
/// caller on return, the callee's program runs executing where the callee belongs to another one,
/// and the callee is entered here. A failed push (the guest call depth) throws at the call, as the
/// general path's.
#[allow(clippy::too_many_arguments)]
fn pushed_frame_in_lane(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    frame: usize,
    call_pc: usize,
    target: (ProgramId, u32, Value),
    returns: bool,
    pushed: Option<Result<StepResult, JsError>>,
) -> Resumed {
    match pushed {
        Some(Ok(StepResult::PushFrame {
            destination,
            call_guard,
            completion,
            ..
        })) => {
            // A callee of another program runs in its own, which the push made active
            // and the loop's executing one sets aside as the loop's own push does.
            let caller_program = (target.0 != unsafe { (*cx).program })
                .then(|| enter_callee_program_in_lane(cx, vm, target.0));
            // SAFETY: the general loop's pending calls outlive the lane run.
            unsafe { &mut *(*cx).pending }.push(PendingGeneralCall {
                caller: frame,
                caller_cursor: None,
                call_pc: call_pc as u32,
                destination,
                completion,
                returns,
                call_guard: Some(call_guard),
                caller_program,
            });
            // The pushed frame's guard narrows the activations the thread admits.
            vm.lane_stack.refresh_activation_limit();
            // The tier observes the frame's entry as the general loop's would, and a
            // native result continues at the `Return` that completes the frame.
            let callee_frame = frame + 1;
            // SAFETY: the context's program, now the callee's, outlives the lane run.
            if let Some(return_pc) = vm.js_tier_frame_entry(unsafe { &*(*cx).code }, callee_frame) {
                vm.frames[callee_frame].pc = return_pc;
            }
            enter_script_frame_in_lane(cx, callee_frame)
        }
        Some(Err(error)) => {
            vm.lane_completion.raise(error);
            Resumed::Exit(exit(ip))
        }
        _ => Resumed::Exit(exit(ip)),
    }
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
