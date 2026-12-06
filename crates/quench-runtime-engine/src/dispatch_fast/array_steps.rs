//! Array callback methods (`forEach`, `map`, the finds, the reducers) run as their
//! callbacks' activations in the calling lane, each return stepping the loop
//! (`begin_array_iteration_in_lane`).
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::array_iteration::{self as step_rules, Kind};
#[path = "array_steps/steps.rs"]
mod steps;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) use steps::{
    array_step_returned, step_array_iteration_in_lane, step_array_iteration_in_place_in_lane,
};
use steps::{enter_array_step_in_lane, push_array_step_in_lane};

/// The values an array callback method passes its callback: the element, its index and the
/// array, after a reducer's accumulator (`step_rules::takes_accumulator`).
fn array_callback_argument_count(native: Native) -> usize {
    const ELEMENT_INDEX_ARRAY: usize = 3;
    ELEMENT_INDEX_ARRAY + usize::from(step_rules::takes_accumulator(Kind::of(native)))
}

pub(crate) use quench_runtime::vm::engine_types::LaneArrayStep;

/// An array callback method's callback and `thisArg` among the values it was passed; a
/// reducer's second value is its initial accumulator, and its callback's `thisArg` is
/// `undefined`.
#[inline(always)]
fn array_callback_arguments(native: Native, args: &[Value]) -> Option<(Value, Value)> {
    let this_arg = if step_rules::takes_accumulator(Kind::of(native)) {
        None
    } else {
        args.get(1).copied()
    };
    Some((*args.first()?, this_arg.unwrap_or(Value::UNDEFINED)))
}

/// The activation of an array callback method `native`'s `callback` called with `this_arg`
/// from the call record `ip`, passed its values (`array_callback_argument_count`),
/// completing as `completion` says: its shape and entry (`PreparedShape`). `None` for a
/// callback no lane call activates.
#[inline(always)]
fn array_callback_activation_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    callback: Value,
    this_arg: Value,
    completion: Completion,
) -> Option<(PreparedShape, PreparedEntry)> {
    let mut resolved = None;
    let target = callback_target_in_lane(cx, ip, callback, &mut resolved)?;
    let this = call_this_in_lane(unsafe { vm(cx) }, target, this_arg)?;
    // SAFETY: the running lane's context, which nothing else accesses.
    let mut shape = PreparedShape::of(
        unsafe { &*cx },
        ip,
        target,
        array_callback_argument_count(native),
    )?;
    if let ActivationKind::Script(script) = shape.activation.kind_mut() {
        script.completion = completion;
    }
    // A callback that keeps nothing may be pushed as a plain activation returning through the
    // array steps' trampoline record (`array_step_returned`), not a native's callback's: its
    // header is the shape's with that call record (`push_array_step_in_lane`). Its record, which
    // a keeping callback and a lane body's iteration push, has the step's completion.
    if let Some(header) = &mut shape.header {
        header.plain.call = unsafe { vm(cx) }.lane_stack.callback_return.step_call();
    }
    let entry = shape.entry(target, this);
    Some((shape, entry))
}

/// `script_target_in_in_lane` of an array callback method's `callback` at its call record `ip`,
/// whose read memo slot (`CallOperand::memo`), which no native's call reads, links the
/// callback's cache entry as a script call's `call_link` links its callee's: the link, tested
/// first, skips the set's hash. The record's `call_link` stays its own callee's, which a lane
/// body reads (`site_targets_in_lane`); a read memo the slot named once is another site's or
/// this one's, as `site_read_memo` tells.
#[inline(always)]
fn callback_target_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    callback: Value,
    resolved: &mut Option<ScriptCallTarget>,
) -> Option<&ScriptCallTarget> {
    let vm = unsafe { vm(cx) };
    // SAFETY: a call record's operand is `call`.
    let link = unsafe { (*ip).operand.call.memo } as usize;
    if vm.script_call_holds(link, callback) && !constructing_in_lane(vm, callback) {
        // SAFETY: `script_call_holds` found the entry within the cache, which nothing
        // resolves into before the caller reads it.
        let target = unsafe {
            &*std::ptr::from_ref(
                vm.lanes
                    .lane_stack
                    .resolved
                    .script_targets
                    .entries
                    .get_unchecked(link),
            )
        };
        return admits_activation_in_lane(target).then_some(target);
    }
    let target = script_target_in_in_lane(cx, callback, resolved)?;
    if let Some(index) = vm.script_call_index(callback) {
        // SAFETY: as `requicken`: the record's operand is the call's, written in place.
        unsafe { (*ip.cast_mut()).operand.call.memo = index as u32 };
    }
    Some(target)
}

/// Whether a target of the running program activates in the lane from a path besides a
/// plain call (`script_target_in_in_lane`): not a frame, an environment or a settling one.
#[inline(always)]
pub(crate) fn admits_activation_in_lane(target: &ScriptCallTarget) -> bool {
    !matches!(
        target.entry,
        CallEntry::Frame | CallEntry::Environment | CallEntry::Settles
    )
}

/// `forEach` at the lane `Call` record `ip`, whose result nothing reads
/// (`call_result_dead_in_lane`), over a dense array `receiver` whose storage holds one element (the
/// caller tested it), with `args`: where the element is present, the callback's one call with
/// it, its index and the array, a plain activation (`Completion::Plain`) whose value the dead
/// register takes. The method's own value, `undefined`, is never read, and the length it read
/// bounds its loop to that call. `None` leaves the call to `begin_array_iteration_in_lane`.
#[inline(never)]
pub(crate) fn call_for_each_once_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    receiver: Value,
    args: &[Value],
) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    // The callback's target is found through the admission word (`callback_target_in_lane`).
    if vm.call_stack.with_scope_entered || vm.own_array_length(receiver) != Some(1) {
        return None;
    }
    let element = lane_dense_element(vm, receiver, 0)?;
    let (callback, this_arg) = array_callback_arguments(Native::ArrayForEach, args)?;
    let (shape, entry) = array_callback_activation_in_lane(
        cx,
        ip,
        Native::ArrayForEach,
        callback,
        this_arg,
        Completion::Plain,
    )?;
    let window = admit_prepared_in_lane(cx, &shape.activation, shape.room)?;
    // SAFETY: the admission pushed the activation over the window.
    let start = unsafe {
        enter_prepared_values_in_lane(cx, &entry, [element, Value::length(0), receiver], window)
    };
    // SAFETY: the entry made the callback's registers the context's.
    Some((unsafe { (*cx).registers }, start))
}

/// The call of an array callback method `native` at the lane `Call` record `ip` over a dense
/// array `receiver` with `args`, run in the lane as the bytecode JSC's builtin runs: each
/// element's callback is an activation of the caller's lane (`Completion::ArrayStep`) whose
/// return steps the loop and enters the activation again for the next element
/// (`step_array_iteration_in_place_in_lane`), with no native frame and no nested run. `None`
/// leaves the call to the native: another receiver, a callback no lane call activates, or a
/// result the species makes.
#[inline(never)]
pub(crate) fn begin_array_iteration_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Resumed> {
    let (mut iteration, shape, entry) =
        array_iteration_setup_in_lane(cx, ip, native, receiver, args)?;
    let vm = unsafe { vm(cx) };
    let Some(index) = iteration.advance() else {
        // SAFETY: `ip` is the call record of the running function's view.
        return Some(native_complete_in_lane(
            cx,
            ip,
            unsafe { &*ip },
            Some(iteration.completion()),
        ));
    };
    if let Some(element) = lane_dense_element(vm, receiver, index)
        && let Some(resumed) = push_first_step_in_lane(cx, &shape, entry, iteration, element, index)
    {
        return Some(resumed);
    }
    iteration.visited -= 1;
    Some(resume_array_iteration_in_lane(cx, ip, iteration, false))
}

/// `begin_array_iteration_in_lane`'s first callback, for the element at `index`: its step pushed
/// (`push_array_step_in_lane`) and entered. `None`, which changes nothing, where the lane stack
/// lacks room.
fn push_first_step_in_lane(
    cx: *mut LaneContext,
    shape: &PreparedShape,
    entry: PreparedEntry,
    iteration: quench_runtime::vm::array_indexed::ArrayIteration,
    element: Value,
    index: usize,
) -> Option<Resumed> {
    // SAFETY: the running lane's context.
    let caller_base = unsafe { (*cx).base };
    let step = LaneArrayStep {
        iteration,
        element,
        index,
        entry,
        to_body: false,
        header: shape.header,
        caller_base,
    };
    let start = push_array_step_in_lane(cx, shape, step)?;
    // SAFETY: the entry made the callback's registers the context's.
    Some(Resumed::At(
        unsafe { (*cx).registers },
        start,
        Carried::script(cx),
    ))
}

/// `begin_array_iteration_in_lane`'s setup: the iteration, with a reducer's accumulator, and
/// its callback's activation. `None` where the lane leaves the call to the native.
#[inline(always)]
fn array_iteration_setup_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<(
    quench_runtime::vm::array_indexed::ArrayIteration,
    PreparedShape,
    PreparedEntry,
)> {
    let vm = unsafe { vm(cx) };
    if !unsafe { (*cx).script_calls } || vm.call_stack.with_scope_entered {
        return None;
    }
    let length = array_object_in_lane(vm, receiver)?.elements().len();
    if vm.own_array_length(receiver) != Some(length) {
        return None;
    }
    let (callback, this_arg) = array_callback_arguments(native, args)?;
    let (shape, entry) = array_callback_activation_in_lane(
        cx,
        ip,
        native,
        callback,
        this_arg,
        Completion::ArrayStep,
    )?;
    let mut iteration = vm.fresh_array_iteration(native, receiver, callback, this_arg, length)?;
    note_allocation(vm);
    if step_rules::takes_accumulator(Kind::of(native)) {
        seed_reducer_result(vm, &mut iteration, receiver, args)?;
    }
    Some((iteration, shape, entry))
}

/// A reducer's accumulator: its initial value, or without one its first element, which a dense
/// array holds present; anything else leaves the call to the native (`None`).
fn seed_reducer_result(
    vm: &Vm,
    iteration: &mut quench_runtime::vm::array_indexed::ArrayIteration,
    receiver: Value,
    args: &[Value],
) -> Option<()> {
    iteration.result = match args.get(1) {
        Some(initial) => *initial,
        None => lane_dense_element(vm, receiver, iteration.advance()?)?,
    };
    Some(())
}

/// The array `receiver` names: a direct array's record, found inline as
/// `Vm::own_array_length` finds it, or a slot's.
#[inline(always)]
pub(crate) fn array_object_in_lane(
    vm: &Vm,
    receiver: Value,
) -> Option<&quench_runtime::tier_surface::ArrayObject> {
    match vm.heap_reads().record_array(receiver) {
        Some(object) => Some(object),
        None => vm.heap_reads().array(receiver),
    }
}

/// The present element at `index` of `receiver`'s dense storage: an own data property,
/// which HasProperty finds and Get reads observing nothing.
#[inline(always)]
// HAND-WRITTEN [lane handler]
// Why: reads a dense array element at an index by hand for the array step fast path.
// Delete by: an edge fact minted at publish that the array is dense replaces this per-read check.
fn lane_dense_element(vm: &Vm, receiver: Value, index: usize) -> Option<Value> {
    step_rules::present(array_object_in_lane(vm, receiver)?.elements().get(index)?)
}

/// `apply_array_step_in_lane` of the innermost entry `step` already holds, so the in-place step
/// does not look the entry up again: the step applied to the callback's `mapped`.
#[inline(always)]
// HAND-WRITTEN [lane handler]
// Why: applies an iteration effect and allocation note by hand to the array step value.
// Delete by: a staged iteration row (staged/array_iteration.rs) should apply the effect; this hand sequence goes.
fn lane_apply_step_value(vm: &mut Vm, step: &mut LaneArrayStep, mapped: Value) -> Option<Value> {
    let effect = vm.iteration_effect(&mut step.iteration, step.index, step.element, mapped);
    let applied = vm.apply_fresh_effect(&mut step.iteration, effect);
    note_allocation(vm);
    applied
}

/// The iteration `iteration` of the call at `ip`, whose caller runs, past its last element:
/// the call completes with the method's value; else the rest of its loop on the native's
/// path from the caller's frame (`Vm::array_iteration_run`), which reads holes and anything
/// else generically.
#[inline(always)]
fn resume_array_iteration_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    iteration: quench_runtime::vm::array_indexed::ArrayIteration,
    to_body: bool,
) -> Resumed {
    if step_rules::exhausted(iteration.visited, iteration.length) {
        return array_complete_in_lane(cx, ip, to_body, Some(iteration.completion()));
    }
    run_array_iteration_from_frame_in_lane(cx, ip, iteration, to_body)
}

/// The call at `ip` of an array callback method completed with `value` (`None`: it raised):
/// the lane continues at the next record, or, for a lane body's call (`to_body`), the nested
/// run the body made ends with the value in the call's register, as a body's callee's return
/// ends it (`body_calls::ends_run`).
#[inline(always)]
fn array_complete_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    to_body: bool,
    value: Option<Value>,
) -> Resumed {
    // SAFETY: `ip` is the call record of the running function's view.
    let i = unsafe { &*ip };
    if !to_body {
        return native_complete_in_lane(cx, ip, i, value);
    }
    let Some(value) = value else {
        return Resumed::Exit(exit(ip));
    };
    unsafe { (*cx).registers }.set(i.a, value);
    unsafe { vm(cx) }
        .lane_completion
        .set(LaneCompletion::NativeReturned(value));
    Resumed::Exit(exit(ip))
}

/// `resume_array_iteration_in_lane` of an iteration with elements left: the native's loop.
#[inline(never)]
fn run_array_iteration_from_frame_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    mut iteration: quench_runtime::vm::array_indexed::ArrayIteration,
    to_body: bool,
) -> Resumed {
    let value = call_from_frame_in_lane(cx, ip, |vm, code| {
        vm.array_iteration_run(code, &mut iteration)
    });
    // SAFETY: `ip` is the call record of the running function's view.
    let i = unsafe { &*ip };
    if !to_body {
        return native_complete_in_lane(cx, ip, i, value);
    }
    // The loop made the body's activations frames, which the general path continues after
    // the call.
    let Some(value) = value else {
        return Resumed::Exit(exit(ip));
    };
    unsafe { (*cx).registers }.set(i.a, value);
    Resumed::Exit(exit(following(ip)))
}

/// `begin_array_iteration_in_lane` for a lane body's call of the array callback method `native` at
/// `ip` (`native_calls::body_native_out_in_lane`): the first element's callback is an activation
/// above the body, run nested (`body_calls::finish_array_iteration`) until the iteration
/// completes, which writes the call's register, so the body continues after the call. `None`
/// leaves the call to the native's call out: what the lane iteration declines, an empty array,
/// a hole at the first element, or no native stack for a nested run.
pub(crate) fn body_array_iteration_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<u64> {
    let _stack = quench_runtime::stack::StackGuard::enter().ok()?;
    let (mut iteration, shape, entry) =
        array_iteration_setup_in_lane(cx, ip, native, receiver, args)?;
    let vm = unsafe { vm(cx) };
    let index = iteration.advance()?;
    let element = lane_dense_element(vm, receiver, index)?;
    // A body's iteration keeps its callback off the trampoline: the nested run's boundaries read
    // its completion, which its side record holds (`Completion::ArrayStep`, one-frame-one-call.md F4 (3)).
    let caller_base = unsafe { (*cx).base };
    let window = admit_prepared_in_lane(cx, &shape.activation, shape.room)?;
    // SAFETY: the admission pushed the activation over the window.
    let start = unsafe {
        enter_array_step_in_lane::<false>(cx, &entry, &iteration, element, index, window)
    };
    vm.lanes.lane_stack.steps.push(LaneArrayStep {
        iteration,
        element,
        index,
        entry,
        to_body: true,
        header: None,
        caller_base,
    });
    Some(body_calls::finish_array_iteration(cx, start))
}
