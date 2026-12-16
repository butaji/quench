//! The return side of the array callback methods: each callback's return applies its step to the
//! innermost iteration and either enters the callback again for the next element in place or
//! retires the activation to its caller and finishes the iteration.
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::array_iteration::{self as step_rules, Kind};
use quench_runtime::staged::call_callback::{CallbackReturned, step_callback_returned_of};

/// The return of an array callback method's callback `activation` with `mapped`, its
/// caller restored (`restore_caller_in_lane`): the step of the innermost lane iteration, then
/// the rest of its loop (`finish_array_step_in_lane`).
pub(crate) fn step_array_iteration_in_lane(
    cx: *mut LaneContext,
    frame: &ActivationView,
    mapped: Value,
) -> Resumed {
    let applied = apply_array_step_in_lane(cx, mapped);
    finish_array_step_in_lane(cx, frame.call(), applied)
}

/// The step of the innermost lane iteration whose callback returned `mapped`
/// (`staged::array_iteration::apply`): the method's value where the step ends it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn apply_array_step_in_lane(cx: *mut LaneContext, mapped: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let step: *mut LaneArrayStep = vm
        .lane_stack
        .steps
        .last_mut()
        .expect("each array step activation has its entry");
    // SAFETY: the entry stays in place while the step, which reads no lane stack, runs.
    apply_step_value_in_lane(vm, unsafe { &mut *step }, mapped)
}

/// The step of the innermost iteration on `mapped` where its native applies results
/// (`applies_results`); a `forEach` applies nothing.
fn apply_step_if_results(vm: &mut Vm, step: &mut LaneArrayStep, mapped: Value) -> Option<Value> {
    if step_rules::applies_results(Kind::of(step.iteration.native)) {
        apply_step_value_in_lane(vm, step, mapped)
    } else {
        None
    }
}

/// The next element of `step`'s iteration, a present dense one, entered in place: the callback's
/// activation is entered again over the window its return left, as the lane's own loop of calls
/// would make the next one. `None` where the iteration has no such element, which an absent one
/// counts as visited.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn reenter_next_element_in_place(
    cx: *mut LaneContext,
    vm: &mut Vm,
    step: &mut LaneArrayStep,
    depth: usize,
) -> Option<Resumed> {
    let index = step.iteration.advance()?;
    let receiver = step.iteration.receiver;
    let Some(element) = dense_element_in_lane(vm, receiver, index) else {
        step.iteration.visited -= 1;
        return None;
    };
    step.element = element;
    step.index = index;
    // The callback's completed loops close nothing more.
    vm.lane_stack.drop_owned_from(depth);
    // The innermost's window read where it is (no spill, one-frame-one-call.md F4): a
    // plain callback's header or its record.
    let window = vm
        .lane_stack
        .top_frame()
        .expect("an array step's activation runs")
        .window_ptr();
    // SAFETY: the window the activation held, which its return left in place.
    let start = unsafe {
        enter_array_step_in_lane::<true>(cx, &step.entry, &step.iteration, element, index, window)
    };
    Some(Resumed::At(
        unsafe { (*cx).registers },
        start,
        Carried::script(cx),
    ))
}

/// `step_array_iteration_in_lane` of the innermost activation, a callback that returned
/// `mapped`: where the step goes on to a present dense element and no collection is due,
/// the activation is entered again for it in place, as the lane's own loop of calls would
/// make its next one (`enter_prepared_in_lane`); otherwise the activation retires to its
/// caller first.
///
/// The step runs inside the returning handler: a `forEach` applies nothing, and the next
/// element is read from the receiver's dense storage by its index alone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_array_iteration_in_place_in_lane(
    cx: *mut LaneContext,
    mapped: Value,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let step: *mut LaneArrayStep = vm
        .lane_stack
        .steps
        .last_mut()
        .expect("each array step activation has its entry");
    // SAFETY: the entry stays in place while the step, which reads no lane stack, runs and
    // the callback's window is filled again.
    let step = unsafe { &mut *step };
    let applied = apply_step_if_results(vm, step, mapped);
    let depth = vm.lane_stack.activation_count() - 1;
    // The re-entry's admission is the callback family's depth row
    // (`staged::call_callback::admit_depth`); the window is the one its return left.
    if applied.is_none()
        && quench_runtime::staged::call_callback::concrete_below(
            depth as u64,
            vm.lane_stack.activation_limit.get() as u64,
        )
        && let Some(resumed) = reenter_next_element_in_place(cx, vm, step, depth)
    {
        return Some(resumed);
    }
    Some(retire_array_step_in_lane(cx, applied))
}

/// `step_array_iteration_in_place_in_lane` past the in-place step: the callback's activation
/// retires to its caller, then the iteration finishes (`finish_array_step_in_lane`).
#[inline(never)]
fn retire_array_step_in_lane(cx: *mut LaneContext, applied: Option<Value>) -> Resumed {
    let vm = unsafe { vm(cx) };
    let frame = vm
        .lane_stack
        .pop_activation()
        .expect("an array step's activation runs");
    restore_caller_in_lane(cx, &frame);
    finish_array_step_in_lane(cx, frame.call(), applied)
}

/// The iteration of the call record `call` (its callback's activation's), its caller
/// restored, after a step that `applied`: the iteration retires, and the call completes with
/// the method's value where the step ended it, else goes on as `resume_array_iteration_in_lane`
/// does.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn finish_array_step_in_lane(cx: *mut LaneContext, call: Ip, applied: Option<Value>) -> Resumed {
    let vm = unsafe { vm(cx) };
    let depth = vm.lane_stack.steps.len() - 1;
    let LaneArrayStep {
        iteration, to_body, ..
    } = vm.lane_stack.steps[depth];
    vm.lane_stack.steps.truncate(depth);
    match applied {
        None => resume_array_iteration_in_lane(cx, call, iteration, to_body),
        value => array_complete_in_lane(cx, call, to_body, value),
    }
}

/// `begin_array_iteration_in_lane`'s push of `step`'s first callback: its plain header where the
/// shape has one (`LaneStack::push_step_header`), which returns through the array steps'
/// trampoline (`array_step_returned`), else its header with a side record (`admit_prepared_in_lane`); then the
/// callback entered for the step's element. The entry is pushed first, so a spill of the
/// header finds its step (`LaneStack::plain_frame`). `None`, which changes nothing, where the
/// lane stack lacks room.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn push_array_step_in_lane(
    cx: *mut LaneContext,
    shape: &PreparedShape,
    mut step: LaneArrayStep,
) -> Option<Ip> {
    let vm = unsafe { vm(cx) };
    let index = vm.lane_stack.steps.len();
    if let Some(header) = &mut step.header {
        header.plain.caller_base = index as u64;
    }
    vm.lane_stack.steps.push(step);
    let admitted = match &step.header {
        Some(header) => super::prepared_entries::admit_header::<true>(cx, header, shape.room),
        None => admit_prepared_in_lane(cx, &shape.activation, shape.room),
    };
    let Some(window) = admitted else {
        vm.lane_stack.steps.pop();
        return None;
    };
    // SAFETY: the admission pushed the activation over the window.
    Some(unsafe {
        enter_array_step_in_lane::<false>(
            cx,
            &step.entry,
            &step.iteration,
            step.element,
            step.index,
            window,
        )
    })
}

/// The innermost step's completion for its callback's return.
fn array_step_returned_step(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> Resumed {
    let mut call = LaneCallbackReturned::innermost(cx);
    step_callback_returned_of(&mut read_stage(cx), &mut call, r.get(Register::from_raw(i.a)).to_bits(), ())
}

miss_projection! {
    /// `steps[1]` of the return trampoline (`CallbackTrampoline`): an in-lane array step's
    /// callback, a plain activation, returned. Its plain return popped its header, released its
    /// window and wrote its value to the trampoline's result register; the innermost step takes
    /// it (`array_step_returned_in_lane`).
    pub(crate) fn array_step_returned<>(cx, r, ip, i, view)
        chain [ resume array_step_returned_step(cx, r, i) ]
}
/// The innermost array step whose plain callback returned (`array_step_returned`), as the staged step
/// reads it (`step_callback_returned_of`): the step applies the result (`apply_step_value_in_lane`: a
/// map's element stored, a filter's kept, a reducer's accumulator, a find's answer), pushes the
/// callback's header again for the next element without leaving the handler (`again`), or finishes
/// the iteration in the callback's caller (`finish_step_header_in_lane`). As
/// `step_array_iteration_in_place_in_lane` steps a callback that is a record, the same steps.
struct LaneCallbackReturned<'a> {
    cx: *mut LaneContext,
    step: &'a mut LaneArrayStep,
    header: CallbackHeader,
}

impl LaneCallbackReturned<'_> {
    /// The innermost step of the lane, whose callback's caller's registers the plain pop named: the
    /// trampoline's result window was the innermost plain one; it is the caller's where plain
    /// activations remain below it.
    fn innermost(cx: *mut LaneContext) -> Self {
        let vm = unsafe { vm(cx) };
        let step: *mut LaneArrayStep = vm
            .lane_stack
            .steps
            .last_mut()
            .expect("each array step activation has its entry");
        // SAFETY: the entry stays in place while the step, which pushes no entry, runs and the
        // callback's window is filled again.
        let step = unsafe { &mut *step };
        let header = step
            .header
            .expect("an array step's plain callback has its header");
        vm.lane_stack.plain.registers.set(header.caller_registers.0);
        Self { cx, step, header }
    }
}

impl CallbackReturned<Concrete<Arenas>> for LaneCallbackReturned<'_> {
    type Out = Resumed;

    fn kind(&self) -> Kind {
        Kind::of(self.step.iteration.native)
    }

    fn apply(&mut self, _: &mut Concrete<Arenas>, result: u64) -> Option<u64> {
        apply_step_value_in_lane(unsafe { vm(self.cx) }, self.step, Value::from_bits(result))
            .map(Value::to_bits)
    }

    fn depth(&mut self, _: &mut Concrete<Arenas>) -> (u64, u64) {
        let stack = &unsafe { vm(self.cx) }.lane_stack;
        (
            stack.activation_count() as u64,
            stack.activation_limit.get() as u64,
        )
    }

    fn again(&mut self, _: &mut Concrete<Arenas>) -> Option<Resumed> {
        let start = step_header_again_in_lane(self.cx, self.step, &self.header)?;
        // SAFETY: the entry made the callback's registers the context's.
        Some(Resumed::At(
            unsafe { (*self.cx).registers },
            start,
            Carried::script(self.cx),
        ))
    }

    fn finish(&mut self, _: &mut Concrete<Arenas>, applied: Option<u64>) -> Resumed {
        finish_step_header_in_lane(self.cx, &self.header, applied.map(Value::from_bits))
    }
}

/// `LaneCallbackReturned::again`: where the next element is a present dense one, `header` is pushed
/// again over the window the return released, at the values' top, which holds the room its first
/// admission found (no window moves while activations exist), and the callback entered for the
/// element. `None` leaves the step to finish with its iteration as it was.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_header_again_in_lane(
    cx: *mut LaneContext,
    step: &mut LaneArrayStep,
    header: &CallbackHeader,
) -> Option<Ip> {
    let vm = unsafe { vm(cx) };
    let depth = vm.lane_stack.activation_count();
    let index = step.iteration.advance()?;
    let Some(element) = dense_element_in_lane(vm, step.iteration.receiver, index) else {
        step.iteration.visited -= 1;
        return None;
    };
    step.element = element;
    step.index = index;
    // The callback's completed loops close nothing more.
    vm.lane_stack.drop_owned_from(depth);
    let window = vm.lane_stack.values.top();
    // SAFETY: admitted above, over the window the callback's return released; its entry stays.
    unsafe { vm.lane_stack.push_step_header(header, window) };
    // SAFETY: the header was pushed over the window.
    Some(unsafe {
        enter_array_step_in_lane::<false>(cx, &step.entry, &step.iteration, element, index, window)
    })
}

/// `LaneCallbackReturned::finish`: past the step's last callback, which `applied`: the callback's
/// caller's registers and records the context's again (`header`'s call record and registers,
/// its step's base), what the callback owned dropped, as a record's retirement
/// (`retire_array_step_in_lane`) restores them, then the iteration finishes
/// (`finish_array_step_in_lane`).
#[inline(never)]
fn finish_step_header_in_lane(
    cx: *mut LaneContext,
    header: &CallbackHeader,
    applied: Option<Value>,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    let caller_base = vm
        .lane_stack
        .steps
        .last()
        .expect("each array step activation has its entry")
        .caller_base;
    // SAFETY: the running lane's context, which nothing else accesses.
    unsafe {
        (*cx).registers = header.caller_registers;
        (*cx).base = caller_base;
    }
    vm.lane_stack
        .drop_owned_from(vm.lane_stack.activation_count());
    finish_array_step_in_lane(cx, header.call, applied)
}

/// The callback activation of `iteration`'s step passed `element` at `index`: entered
/// (`enter_prepared_values_in_lane`), or, `AGAIN`, entered again in the window its return left
/// (`reenter_prepared_values_in_lane`). The callback is passed the element, its index and the
/// array, after a reducer's accumulator.
///
/// # Safety
/// As the entry's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn enter_array_step_in_lane<const AGAIN: bool>(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    iteration: &quench_runtime::vm::array_indexed::ArrayIteration,
    element: Value,
    index: usize,
    window: *mut Value,
) -> Ip {
    let (index, receiver) = (Value::length(index), iteration.receiver);
    unsafe {
        if step_rules::takes_accumulator(Kind::of(iteration.native)) {
            let values = [iteration.result, element, index, receiver];
            if AGAIN {
                reenter_prepared_values_in_lane(cx, entry, values, window)
            } else {
                enter_prepared_values_in_lane(cx, entry, values, window)
            }
        } else {
            let values = [element, index, receiver];
            if AGAIN {
                reenter_prepared_values_in_lane(cx, entry, values, window)
            } else {
                enter_prepared_values_in_lane(cx, entry, values, window)
            }
        }
    }
}
