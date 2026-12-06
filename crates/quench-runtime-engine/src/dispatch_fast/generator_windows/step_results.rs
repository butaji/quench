//! How a generator's step ends: its suspension and its return complete the step of the caller
//! that resumed it (`resume_generated_in_lane`), and a `yield*`'s delegate steps in place.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::engine_types::ForOfTest;

/// `yield` (or the pass-on of a `yield*`) of the running generator activation: its frame, resuming
/// at `pc`, suspends into its record, where the value the generator receives next goes to
/// `destination`, and the activation pops. The caller resumes with the step's result: the
/// iterator result of a yield of `value`, or `passed_on`, a delegate's own result object.
#[inline(never)]
pub(crate) fn suspend_generator_in_lane(
    cx: *mut LaneContext,
    pc: usize,
    destination: quench_runtime::bytecode::Register,
    value: Value,
    passed_on: Option<Value>,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    let depth = vm.lanes.lane_stack.activation_count() - 1;
    // Read where it is (no spill): a generator's frame is a heap-window record. It is read once,
    // as it pops, after its frame took back what it held.
    let running = vm
        .lane_stack
        .top_frame()
        .and_then(|frame| frame.script())
        .expect("a generator runs as a script activation");
    vm.suspend_generator_window(
        (running.callee, running.record),
        pc,
        destination,
        value,
        depth,
    );
    let frame = vm
        .lane_stack
        .pop_activation()
        .expect("a running generator's activation");
    let (memory, _) = restore_caller_in_lane(cx, &frame);
    resume_generated_in_lane(vm, &frame, memory, (value, false), passed_on)
}

/// The return of the generator activation (`frame`, its return words), popped with its caller
/// restored (`memory`), with `value`: the generator completes, and its caller resumes with the
/// step's final result.
pub(crate) fn generator_returned_in_lane(
    cx: *mut LaneContext,
    frame: &ActivationView,
    memory: MemoryView,
    value: Value,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    vm.finish_generator_window(frame.callee());
    resume_generated_in_lane(vm, frame, memory, (value, true), None)
}

/// The caller of a generator `frame` it left (`suspend_generator_in_lane`,
/// `generator_returned_in_lane`) resumes with the step's `value` and `done`, or the delegate's own
/// result `passed_on`: a for-of step's reads take them in their registers and the caller goes
/// on past them (`Completion::StepReads`, `resume_step_reads_in_lane`); any other caller takes the
/// step's result object after its call, in the call's register, or, for a delegate's step, at the
/// `yield*` itself in its state register.
fn resume_generated_in_lane(
    vm: &mut Vm,
    frame: &ActivationView,
    memory: MemoryView,
    (value, done): (Value, bool),
    passed_on: Option<Value>,
) -> Resumed {
    let completion = frame.completion();
    if let (Some(Completion::StepReads(form)), None) = (completion, passed_on) {
        return resume_step_reads_in_lane(frame, memory, form, (value, done));
    }
    let call = frame.call();
    let result = passed_on.unwrap_or_else(|| {
        vm.generator_step_result(
            value,
            done,
            completion.is_some_and(Completion::reuses_result),
        )
    });
    // The result may be a fresh allocation, which the caller's safepoints collect after.
    note_allocation(vm);
    if completion == Some(Completion::Delegates) {
        // SAFETY: the `yield*` record belongs to the caller's live view.
        let (state, _) = ImmediateLayout::register_pair(unsafe { (*call).imm() });
        return resume_at_in_lane(frame, memory, call, Some((state, result)));
    }
    resume_after_call_in_lane(frame, memory, result)
}

/// The caller of a for-of step's `next` (`Completion::StepReads`) that `frame` leaves: the step's
/// `done` and value are read into the caller's registers, and the caller goes on past them, or
/// past the loop's exit once the step is done.
fn resume_step_reads_in_lane(
    frame: &ActivationView,
    memory: MemoryView,
    form: ForOfTest,
    (value, done): (Value, bool),
) -> Resumed {
    let (call, caller) = (frame.call(), frame.caller_registers());
    // SAFETY: the step's records follow its call in the caller's live view (`for_of_step_in_lane`).
    let (done_read, value_read) =
        unsafe { (&*call.add(FOR_OF_DONE_READ), &*call.add(form.value_read())) };
    caller.set(done_read.a, if done { Value::TRUE } else { Value::FALSE });
    if done {
        return resume_at_in_lane(frame, memory, unsafe { call.add(form.exit()) }, None);
    }
    caller.set(value_read.a, value);
    resume_at_in_lane(frame, memory, unsafe { call.add(form.records()) }, None)
}

/// The `next` step of the delegate `delegate` by `method` with `input`, a `yield*` at `ip` of
/// the running generator activation with registers `r` makes in place (the lane frame's answer to
/// `CallFrame::delegation_in_place`): a delegate generator resumes as an activation whose fresh
/// result waits in the record's state register for this record, run again
/// (`Completion::Delegates`, `resume_generated_in_lane`). `None`, before any effect, where the
/// delegate is no generator `method` steps, or the lane has no room or view for it.
pub(crate) fn delegate_in_place_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    (delegate, method, input): (Value, Value, Value),
) -> Option<Resumed> {
    if !unsafe { vm(cx) }.steps_as_generator(delegate, method) {
        return None;
    }
    let (registers, start) = resume_generator_in_lane(
        cx,
        r,
        ip,
        delegate,
        method,
        input,
        (Completion::Delegates, super::lane_frames::SidePayload::None),
    )?;
    Some(Resumed::At(registers, start, Carried::script(cx)))
}
