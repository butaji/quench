//! Iterator misses: the slow paths of iterator steps and bindings.

use super::*;

script_handler! {
    /// An iteration step (`iteration_step_in_lane`) of this realm's array iterator `next` over a
    /// plain array (`Vm::step_present_array_value`): the step in place, with a result object
    /// only the step's `done` and `value` reads observe (`Vm::reused_iterator_result`). Any
    /// other step is the call it is.
    pub(super) fn iterator_step_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        match vm.iteration_step(iterator, method) {
            quench_runtime::vm::iterators::IterationStep::Generator if unsafe { (*cx).script_calls } => {
                sibling!(generator_step_miss::<0>, r, ip, Carried::script_in(cx, view))
            }
            quench_runtime::vm::iterators::IterationStep::Call => sibling!(script_call_prove_miss::<ANY_ARGC, false>, r, ip, Carried::script_in(cx, view)),
            _ => {}
        }
        let Some(result) = array_iteration_result_in_lane(vm, iterator) else {
            sibling!(native_call_miss, r, ip, Carried::script_in(cx, view))
        };
        r.set(i.a, result);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

script_handler! {
    /// An iteration step (`iteration_step_in_lane`) of this realm's generator `next` of a
    /// generator that is not running: the generator resumes as an activation over its record
    /// (`resume_generator_step_in_lane`), or, where its function has no window, as the native
    /// `next` runs it (`Vm::generator_iteration_step`), with a result only the step's `done`
    /// and `value` reads observe.
    /// `READS` names a for-of step whose `done` and `value` reads the generator's yields make
    /// (`Completion::StepReads`, the `ForOfTest` form `STEP_READS_EMITTED` or
    /// `STEP_READS_THREADED`), else `0`.
    #[inline(never)]
    pub(super) fn generator_step_miss<READS: u8>(cx, r, ip, i, view) {
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        let completion = match READS {
            STEP_READS_EMITTED => Completion::StepReads(ForOfTest::Emitted),
            STEP_READS_THREADED => Completion::StepReads(ForOfTest::Threaded),
            _ => Completion::Steps,
        };
        if let Some((registers, start)) = resume_generator_step_in_lane(cx, r, ip, i, method, iterator, completion) {
            next!(cx, registers, start, Carried::script_in(cx, view))
        }
        let value = call_from_frame_in_lane(cx, ip, |vm, code| vm.generator_iteration_step(code, method, iterator));
        resume!(cx, native_complete_in_lane(cx, ip, i, value))
    }
}

script_handler! {
    /// `iterator_step_miss` of a for-of step (`lane_for_of_step`) over a plain array or a
    /// String, Map or Set iterator (`Vm::step_in_place`): the
    /// step's `done` and `value` go to the registers its reads of `done` and `value` write,
    /// and the step goes on where they would, into the body or out of the loop. The result
    /// object only those reads observe is not written. Any other step runs as
    /// `iterator_step_miss` and the records after it.
    pub(super) fn iterator_step_reads_miss<THREADED: bool>(cx, r, ip, i, view) {
        let form = if THREADED { ForOfTest::Threaded } else { ForOfTest::Emitted };
        let vm = unsafe { vm(cx) };
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        // SAFETY: the view checked the step's records (`for_of_step_in_lane`).
        let (done_read, value_read) = unsafe { (&*ip.add(FOR_OF_DONE_READ), &*ip.add(form.value_read())) };
        let reads_step = call_iteration::concrete_reads_step(done_read.imm(), value_read.imm(), step_atoms_of(vm));
        let reads = call_iteration::StepReads { done: done_read.a, value: value_read.a, flag: None };
        let script_calls = unsafe { (*cx).script_calls };
        if !reads_step {
            if script_calls && vm.steps_as_generator(iterator, method) {
                sibling!(generator_step_miss::<0>, r, ip, Carried::script_in(cx, view))
            }
            sibling!(iterator_step_miss, r, ip, Carried::script_in(cx, view))
        }
        let step = match vm.step_in_place(iterator, method) {
            InPlaceStep::Element(step) => step,
            InPlaceStep::Item(step) => {
                note_allocation(vm);
                step
            }
            // A generator's step resumes it over its record, as `iterator_step_miss` makes it.
            InPlaceStep::Generator if script_calls && THREADED => {
                sibling!(generator_step_miss::<STEP_READS_THREADED>, r, ip, Carried::script_in(cx, view))
            }
            InPlaceStep::Generator if script_calls => {
                sibling!(generator_step_miss::<STEP_READS_EMITTED>, r, ip, Carried::script_in(cx, view))
            }
            _ => sibling!(iterator_step_miss, r, ip, Carried::script_in(cx, view)),
        };
        match step {
            Some(value) => {
                call_iteration::concrete_step_yielded(r.0, reads, value);
                // SAFETY: the step's records end at its `value` read, never the view's last.
                next!(cx, r, unsafe { ip.add(form.records()) }, Carried::script_in(cx, view))
            }
            None => {
                call_iteration::concrete_step_finished(r.0, reads);
                // The exit runs as its own record, a `Jump` or the threaded test of the `done`
                // just written, which the generated row runs as its own record.
                // makes that move before landing past it.
                next!(cx, r, unsafe { ip.add(form.exit()) }, Carried::script_in(cx, view))
            }
        }
    }
}

script_handler! {
    /// `iterator_step_miss` of a destructuring step (`binding_step_in_lane`) over a plain array
    /// or a String, Map or Set iterator: the step's `done` goes to the register its `done`
    /// read writes and the pattern's done flag the next record moves it to, its `value` to
    /// the register its `value` read writes, and the step goes on past them. The result
    /// object only those reads observe is not written. Any other step runs as
    /// `iterator_step_miss` and the records after it.
    pub(super) fn iterator_step_binding_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let (method, iterator) = (r.get(i.b), r.get(i.c));
        // SAFETY: the view checked the step's records (`binding_step_in_lane`).
        let (done_read, flag, value_read) =
            unsafe { (&*ip.add(BINDING_DONE_READ), &*ip.add(BINDING_DONE_MOVE), &*ip.add(BINDING_VALUE_READ)) };
        let reads_step = call_iteration::concrete_reads_step(done_read.imm(), value_read.imm(), step_atoms_of(vm));
        let reads = call_iteration::StepReads { done: done_read.a, value: value_read.a, flag: Some(flag.a) };
        if !reads_step {
            sibling!(iterator_step_miss, r, ip, Carried::script_in(cx, view))
        }
        let step = match vm.step_in_place(iterator, method) {
            InPlaceStep::Element(step) => step,
            InPlaceStep::Item(step) => {
                note_allocation(vm);
                step
            }
            InPlaceStep::Generator | InPlaceStep::Call => sibling!(iterator_step_miss, r, ip, Carried::script_in(cx, view)),
        };
        match step {
            Some(value) => {
                call_iteration::concrete_step_yielded(r.0, reads, value);
                // SAFETY: the step's records end at its `value` read, never the view's last.
                next!(cx, r, unsafe { ip.add(BINDING_VALUE_READ + 1) }, Carried::script_in(cx, view))
            }
            None => {
                call_iteration::concrete_step_finished(r.0, reads);
                // The threaded test of the `done` just written leaves the step.
                next!(cx, r, unsafe { ip.add(BINDING_DONE_TEST) }, Carried::script_in(cx, view))
            }
        }
    }
}
