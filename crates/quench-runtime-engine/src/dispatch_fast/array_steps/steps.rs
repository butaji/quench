//! The return side of the array callback methods: each callback's return applies its step to the
//! innermost iteration and either enters the callback again for the next element in place or
//! retires the activation to its caller and finishes the iteration.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::array_iteration::{self as step_rules, Kind};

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
#[inline(always)]
fn apply_array_step_in_lane(cx: *mut LaneContext, mapped: Value) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    let step: *mut LaneArrayStep = vm
        .lane_stack
        .steps
        .last_mut()
        .expect("each array step activation has its entry");
    // SAFETY: the entry stays in place while the step, which reads no lane stack, runs.
    lane_apply_step_value(vm, unsafe { &mut *step }, mapped)
}

/// The step of the innermost iteration on `mapped` where its native applies results
/// (`applies_results`); a `forEach` applies nothing.
fn apply_step_if_results(vm: &mut Vm, step: &mut LaneArrayStep, mapped: Value) -> Option<Value> {
    if step_rules::applies_results(Kind::of(step.iteration.native)) {
        lane_apply_step_value(vm, step, mapped)
    } else {
        None
    }
}

/// The next element of `step`'s iteration, a present dense one, entered in place: the callback's
/// activation is entered again over the window its return left, as the lane's own loop of calls
/// would make the next one. `None` where the iteration has no such element, which an absent one
/// counts as visited.
#[inline]
fn reenter_next_element_in_place(
    cx: *mut LaneContext,
    vm: &mut Vm,
    step: &mut LaneArrayStep,
    depth: usize,
) -> Option<Resumed> {
    let index = step.iteration.advance()?;
    let receiver = step.iteration.receiver;
    let Some(element) = lane_dense_element(vm, receiver, index) else {
        step.iteration.visited -= 1;
        return None;
    };
    step.element = element;
    step.index = index;
    // The callback's completed loops close nothing more.
    vm.lanes.lane_stack.drop_owned_from(depth);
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
#[inline(always)]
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
    let depth = vm.lanes.lane_stack.activation_count() - 1;
    // The re-entry's admission is the callback family's depth row
    // (`staged::call_callback::admit_depth`); the window is the one its return left.
    if applied.is_none()
        && quench_runtime::staged::call_callback::concrete_below(
            depth as u64,
            vm.lanes.lane_stack.activation_limit.get() as u64,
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
#[inline(always)]
fn finish_array_step_in_lane(cx: *mut LaneContext, call: Ip, applied: Option<Value>) -> Resumed {
    let vm = unsafe { vm(cx) };
    let depth = vm.lanes.lane_stack.steps.len() - 1;
    let LaneArrayStep {
        iteration, to_body, ..
    } = vm.lanes.lane_stack.steps[depth];
    vm.lanes.lane_stack.steps.truncate(depth);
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
#[inline(always)]
pub(super) fn push_array_step_in_lane(
    cx: *mut LaneContext,
    shape: &PreparedShape,
    mut step: LaneArrayStep,
) -> Option<Ip> {
    let vm = unsafe { vm(cx) };
    let index = vm.lanes.lane_stack.steps.len();
    if let Some(header) = &mut step.header {
        header.plain.caller_base = index as u64;
    }
    vm.lanes.lane_stack.steps.push(step);
    let admitted = match &step.header {
        Some(header) => admit_step_header(cx, header, shape.room),
        None => admit_prepared_in_lane(cx, &shape.activation, shape.room),
    };
    let Some(window) = admitted else {
        vm.lanes.lane_stack.steps.pop();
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

/// `admit_prepared_in_lane` of an array step's callback header (`LaneStack::push_step_header`):
/// the callback family's admission row, then the header over a window at the values' top.
#[inline(always)]
fn admit_step_header(
    cx: *mut LaneContext,
    header: &CallbackHeader,
    room: usize,
) -> Option<*mut Value> {
    super::prepared_entries::admit_header::<true>(cx, header, room)
}

script_handler! {
    /// `steps[1]` of the return trampoline (`CallbackTrampoline`): an in-lane array step's
    /// callback, a plain activation, returned. Its plain return popped its header, released its
    /// window and wrote its value to the trampoline's result register; the innermost step takes
    /// it (`array_step_returned_in_lane`).
    pub(crate) fn array_step_returned<>(cx, r, ip, i, view) {
        resume!(cx, array_step_returned_in_lane(cx, r.get(i.a)))
    }
}

/// The innermost array step's plain callback returned `mapped` (`array_step_returned`): the
/// step applies it (`lane_apply_step_value`: a map's element stored, a filter's kept, a reducer's
/// accumulator, a find's answer; a `forEach` applies nothing), then the callback's header is
/// pushed again for the next element without leaving the handler (`step_header_again_in_lane`),
/// or the iteration finishes in the callback's caller (`finish_step_header_in_lane`). As
/// `step_array_iteration_in_place_in_lane` steps a callback that is a record, the same steps.
#[inline(always)]
fn array_step_returned_in_lane(cx: *mut LaneContext, mapped: Value) -> Resumed {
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
    // The pop named the trampoline's result window as the innermost plain one; it is the
    // callback's caller's where plain activations remain below it.
    vm.lanes
        .lane_stack
        .plain
        .registers
        .set(header.caller_registers.0);
    let applied = apply_step_if_results(vm, step, mapped);
    if applied.is_none()
        && let Some(start) = step_header_again_in_lane(cx, step, &header)
    {
        // SAFETY: the entry made the callback's registers the context's.
        return Resumed::At(unsafe { (*cx).registers }, start, Carried::script(cx));
    }
    finish_step_header_in_lane(cx, &header, applied)
}

/// `array_step_returned_in_lane` going on to `step`'s next element: where the activation limit
/// admits the callback again (the callback family's depth row, which a due collection refuses)
/// and the next element is a present dense one, `header` is pushed again over the window the
/// return released, at the values' top, which holds the room its first admission found (no
/// window moves while activations exist), and the callback entered for the element. `None`
/// leaves the step to finish with its iteration as it was.
#[inline(always)]
fn step_header_again_in_lane(
    cx: *mut LaneContext,
    step: &mut LaneArrayStep,
    header: &CallbackHeader,
) -> Option<Ip> {
    let vm = unsafe { vm(cx) };
    let depth = vm.lanes.lane_stack.activation_count();
    if !quench_runtime::staged::call_callback::concrete_below(
        depth as u64,
        vm.lanes.lane_stack.activation_limit.get() as u64,
    ) {
        return None;
    }
    let index = step.iteration.advance()?;
    let Some(element) = lane_dense_element(vm, step.iteration.receiver, index) else {
        step.iteration.visited -= 1;
        return None;
    };
    step.element = element;
    step.index = index;
    // The callback's completed loops close nothing more.
    vm.lanes.lane_stack.drop_owned_from(depth);
    let window = vm.lanes.lane_stack.values.top();
    // SAFETY: admitted above, over the window the callback's return released; its entry stays.
    unsafe { vm.lanes.lane_stack.push_step_header(header, window) };
    // SAFETY: the header was pushed over the window.
    Some(unsafe {
        enter_array_step_in_lane::<false>(cx, &step.entry, &step.iteration, element, index, window)
    })
}

/// `array_step_returned_in_lane` past the step's last callback, which `applied`: the callback's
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
    vm.lanes
        .lane_stack
        .drop_owned_from(vm.lanes.lane_stack.activation_count());
    finish_array_step_in_lane(cx, header.call, applied)
}

/// The callback activation of `iteration`'s step passed `element` at `index`: entered
/// (`enter_prepared_values_in_lane`), or, `AGAIN`, entered again in the window its return left
/// (`reenter_prepared_values_in_lane`). The callback is passed the element, its index and the
/// array, after a reducer's accumulator.
///
/// # Safety
/// As the entry's.
#[inline(always)]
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
