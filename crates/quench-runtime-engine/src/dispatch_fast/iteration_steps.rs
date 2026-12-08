//! Iteration steps the lane makes in place (`protocol_family::ITERATION`, `iteration_miss_of`). A for-of or
//! destructuring step over a plain array or a String, Map or Set iterator (`Vm::step_in_place`) writes the
//! `done` and `value` its reads would, with no result object; a generator's step resumes it as an activation;
//! any other step is the call it is. The general step would call the iterator's `next`, allocate its result
//! and read the result back, every step.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use protocol_misses::iteration::{READS_EMITTED, READS_THREADED, STEP};
use quench_runtime::staged::call_iteration;
use crate::engine_prelude::iterators::InPlaceStep;
use generator_windows::resume_generator_in_lane;
use quench_runtime::vm::iterators::IterationStep;

/// The realm's atoms an iteration step's `done` and `value` reads name (`call_iteration::reads_step`).
#[inline(always)]
fn step_atoms_of(vm: &Vm) -> call_iteration::StepAtoms {
    call_iteration::StepAtoms {
        done: u64::from(vm.atom.runtime.done),
        value: u64::from(vm.atom.runtime.value),
    }
}

/// `iterator_step_miss`'s step and result, out of line: the first result allocates.
#[inline(never)]
fn array_iteration_result_in_lane(vm: &mut Vm, iterator: Value) -> Option<Value> {
    let step = match vm.step_present_array_value(iterator) {
        Some(step) => step,
        None => Some(vm.step_collection_value(iterator)?),
    };
    let result = vm.reused_iterator_result(step.unwrap_or(Value::UNDEFINED), step.is_none());
    note_allocation(vm);
    Some(result)
}

script_handler! {
    /// An iteration step (`iteration_step_in_lane`) of this realm's array iterator `next` over a
    /// plain array (`Vm::step_present_array_value`): the step in place, with a result object
    /// only the step's `done` and `value` reads observe (`Vm::reused_iterator_result`). Any
    /// other step is the call it is.
    pub(crate) fn iterator_step_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        match vm.iteration_step(iterator, method) {
            IterationStep::Generator if unsafe { (*cx).script_calls } => {
                sibling!(generator_step_miss::<STEP>, r, ip, Carried::script_in(cx, view))
            }
            IterationStep::Call => sibling!(script_call_prove_miss::<ANY_ARGC, false>, r, ip, Carried::script_in(cx, view)),
            _ => {}
        }
        let Some(result) = array_iteration_result_in_lane(vm, iterator) else {
            sibling!(native_call_miss, r, ip, Carried::script_in(cx, view))
        };
        r.set(i.a, result);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// The completion a generator's step resumes with: a for-of step's reads form (`READS_EMITTED`,
/// `READS_THREADED`), whose `done` and `value` the generator's yields write, else a plain step's.
const fn step_completion(reads: u8) -> Completion {
    match reads {
        READS_EMITTED => Completion::StepReads(ForOfTest::Emitted),
        READS_THREADED => Completion::StepReads(ForOfTest::Threaded),
        _ => Completion::Steps,
    }
}

script_handler! {
    /// An iteration step (`iteration_step_in_lane`) of this realm's generator `next` of a
    /// generator that is not running: the generator resumes as an activation over its record
    /// (`resume_generator_step_in_lane`), or, where its function has no window, as the native
    /// `next` runs it (`Vm::generator_iteration_step`), with a result only the step's `done`
    /// and `value` reads observe. `READS` is the step's reads form (`step_completion`).
    #[inline(never)]
    pub(crate) fn generator_step_miss<READS: u8>(cx, r, ip, i, view) {
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        if let Some((registers, start)) = resume_generator_step_in_lane(cx, r, ip, i, (method, iterator), step_completion(READS)) {
            next!(cx, registers, start, Carried::script_in(cx, view))
        }
        let value = call_from_frame_in_lane(cx, ip, |vm, code| vm.generator_iteration_step(code, method, iterator));
        resume!(cx, native_complete_in_lane(cx, ip, i, value))
    }
}

/// `generator_step_miss`'s resumption of a generator the lane resumes as an activation
/// (`resume_generator_in_lane`); `None` leaves any other step, and a step that returns its result from
/// the frame, to the native `next`.
#[inline(never)]
fn resume_generator_step_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    (method, generator): (Value, Value),
    completion: Completion,
) -> Option<(Registers, Ip)> {
    if !call_iteration::resumes_at_site(i.a) {
        return None;
    }
    resume_generator_in_lane(cx, r, ip, generator, method, Value::UNDEFINED, (completion, lane_frames::SidePayload::None))
}

/// Where an in-place step that its reads take goes on: past its records with the value, or to its exit once done.
enum ReadStep {
    /// The step's value or its end (`Vm::step_in_place`).
    Made(Option<Value>),
    /// A generator's step, which resumes it (`generator_step_miss`).
    Generator,
    /// Any other step, the call it is (`iterator_step_miss`).
    Call,
}

/// The in-place step of `iterator`'s `method`, noting the allocation an item's step makes.
#[inline(always)]
fn read_step(vm: &mut Vm, iterator: Value, method: Value) -> ReadStep {
    match vm.step_in_place(iterator, method) {
        InPlaceStep::Element(step) => ReadStep::Made(step),
        InPlaceStep::Item(step) => {
            note_allocation(vm);
            ReadStep::Made(step)
        }
        InPlaceStep::Generator => ReadStep::Generator,
        InPlaceStep::Call => ReadStep::Call,
    }
}

script_handler! {
    /// `iterator_step_miss` of a for-of step (`lane_for_of_step`) over a plain array or a String, Map or Set
    /// iterator (`Vm::step_in_place`): the step's `done` and `value` go to the registers its reads of `done`
    /// and `value` write, and the step goes on where they would, into the body or out of the loop. The result
    /// object only those reads observe is not written. Any other step runs as `iterator_step_miss` and the
    /// records after it, a generator's as `generator_step_miss` in the step's reads form.
    pub(crate) fn iterator_step_reads_miss<THREADED: bool>(cx, r, ip, i, view) {
        let form = if THREADED { ForOfTest::Threaded } else { ForOfTest::Emitted };
        let vm = unsafe { vm(cx) };
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        // SAFETY: the view checked the step's records (`for_of_step_in_lane`).
        let (done_read, value_read) = unsafe { (&*ip.add(FOR_OF_DONE_READ), &*ip.add(form.value_read())) };
        let reads = call_iteration::StepReads { done: done_read.a, value: value_read.a, flag: None };
        let script_calls = unsafe { (*cx).script_calls };
        let step = match call_iteration::concrete_reads_step(done_read.imm(), value_read.imm(), step_atoms_of(vm)) {
            true => read_step(vm, iterator, method),
            false if script_calls && vm.steps_as_generator(iterator, method) => ReadStep::Generator,
            false => ReadStep::Call,
        };
        match step {
            ReadStep::Made(Some(value)) => {
                call_iteration::concrete_step_yielded(r.0, reads, value);
                // SAFETY: the step's records end at its `value` read, never the view's last.
                next!(cx, r, unsafe { ip.add(form.records()) }, Carried::script_in(cx, view))
            }
            ReadStep::Made(None) => {
                call_iteration::concrete_step_finished(r.0, reads);
                // The exit runs as its own record, a `Jump` or the threaded test of the `done` just written.
                next!(cx, r, unsafe { ip.add(form.exit()) }, Carried::script_in(cx, view))
            }
            ReadStep::Generator if script_calls && THREADED => sibling!(generator_step_miss::<READS_THREADED>, r, ip, Carried::script_in(cx, view)),
            ReadStep::Generator if script_calls => sibling!(generator_step_miss::<READS_EMITTED>, r, ip, Carried::script_in(cx, view)),
            ReadStep::Generator | ReadStep::Call => sibling!(iterator_step_miss, r, ip, Carried::script_in(cx, view)),
        }
    }
}

script_handler! {
    /// `iterator_step_miss` of a destructuring step (`binding_step_in_lane`) over a plain array or a String,
    /// Map or Set iterator: the step's `done` goes to the register its `done` read writes and the pattern's
    /// done flag the next record moves it to, its `value` to the register its `value` read writes, and the
    /// step goes on past them. The result object only those reads observe is not written. Any other step runs
    /// as `iterator_step_miss` and the records after it.
    pub(crate) fn iterator_step_binding_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        // SAFETY: the view checked the step's records (`binding_step_in_lane`).
        let (done_read, flag, value_read) =
            unsafe { (&*ip.add(BINDING_DONE_READ), &*ip.add(BINDING_DONE_MOVE), &*ip.add(BINDING_VALUE_READ)) };
        let reads = call_iteration::StepReads { done: done_read.a, value: value_read.a, flag: Some(flag.a) };
        let step = match call_iteration::concrete_reads_step(done_read.imm(), value_read.imm(), step_atoms_of(vm)) {
            true => read_step(vm, iterator, method),
            false => ReadStep::Call,
        };
        match step {
            ReadStep::Made(Some(value)) => {
                call_iteration::concrete_step_yielded(r.0, reads, value);
                // SAFETY: the step's records end at its `value` read, never the view's last.
                next!(cx, r, unsafe { ip.add(BINDING_VALUE_READ + 1) }, Carried::script_in(cx, view))
            }
            ReadStep::Made(None) => {
                call_iteration::concrete_step_finished(r.0, reads);
                // The threaded test of the `done` just written leaves the step.
                next!(cx, r, unsafe { ip.add(BINDING_DONE_TEST) }, Carried::script_in(cx, view))
            }
            ReadStep::Generator | ReadStep::Call => sibling!(iterator_step_miss, r, ip, Carried::script_in(cx, view)),
        }
    }
}
