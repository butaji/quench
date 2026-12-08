//! The lane's iteration steps (`protocol_family::ITERATION`): the `Call` of a for-of or destructuring
//! step (`iteration_step_in_lane`), made in place where the iterator is built in and runs no guest code.
//! An array values step is the staged row's (`Vm::array_values_next`); a for-of site
//! (`for_of_step_in_lane`, its form a site parameter) takes its element into the registers its own
//! `done` and `value` reads write and goes on into the body, with no result object.
use super::*;
use super::protocol_misses::iteration::{READS_EMITTED, READS_THREADED};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::engine_types::ForOfTest;
use quench_runtime::vm::iterators::InPlaceStep;

/// The miss body of an iteration step whose site parameters are `parameters`.
pub(crate) const fn iteration_miss_of(parameters: u8) -> Handler {
    match parameters {
        READS_EMITTED => for_of_step_miss::<READS_EMITTED> as Handler,
        READS_THREADED => for_of_step_miss::<READS_THREADED> as Handler,
        _ => iteration_step_miss as Handler,
    }
}

/// The for-of form a site parameter names.
const fn for_of_form(reads: u8) -> ForOfTest {
    match reads {
        READS_THREADED => ForOfTest::Threaded,
        _ => ForOfTest::Emitted,
    }
}

script_handler! {
    /// A for-of step at a site of form `READS` (`for_of_step_in_lane`): an array values step the staged
    /// row proves writes `false` and the element to the registers of the step's `done` and `value`
    /// reads (`call_iteration::step_yielded`) and goes on past them into the body; any other step
    /// is the step with a result object (`iteration_step_miss`).
    #[inline(never)]
    pub(crate) fn for_of_step_miss<READS: u8>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let Some(element) = vm.array_values_next(r.get(i.c), r.get(i.b)) else {
            sibling!(iteration_step_miss, r, ip, view)
        };
        let form = for_of_form(READS);
        // SAFETY: the step's records follow its call in the live view (`for_of_step_in_lane`).
        // A read's `a` may carry its site's flags above the register (`carries_property_flags`).
        let register = |offset: usize| unsafe { (*ip.add(offset)).a } & quench_runtime::bytecode::REGISTER_MASK;
        let (done, value) = (register(FOR_OF_DONE_READ), register(form.value_read()));
        r.set(done, Value::FALSE);
        r.set(value, element);
        next!(cx, r, unsafe { ip.add(form.records()) }, Carried::script(cx))
    }
}

script_handler! {
    /// An iteration step made by `Vm::step_in_place`, its result the one object only the step's own
    /// `done` and `value` reads take (`Vm::reused_iterator_result`). A generator, a patched `next`, a
    /// hole a prototype may fill and any other iterator take the general step.
    #[inline(never)]
    pub(crate) fn iteration_step_miss<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        let item = match vm.step_in_place(r.get(i.c), r.get(i.b)) {
            InPlaceStep::Element(item) | InPlaceStep::Item(item) => item,
            InPlaceStep::Generator | InPlaceStep::Call => sibling!(general_step_in_lane, r, ip, view),
        };
        let result = vm.reused_iterator_result(item.unwrap_or(Value::UNDEFINED), item.is_none());
        r.set(i.a, result);
        note_allocation(vm);
        next!(cx, r, following(ip), Carried::script(cx))
    }
}
