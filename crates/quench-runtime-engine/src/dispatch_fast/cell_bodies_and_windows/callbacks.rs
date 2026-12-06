//! The callbacks a native calls from its lane: the activation of its callee, prepared or kept, and the
//! frameless target of a callee in another program (`Vm::native_callback_in_lane`).

use super::*;

/// The frameless target of another program's function `callee` a native calls from the
/// lane (`Vm::native_callback_in_lane`), as a trap's (`AccessorCall::trap_target`).
pub(in crate::dispatch_fast) fn cross_callback_target_in_lane(
    cx: *mut LaneContext,
    callee: Value,
) -> Option<(ScriptCallTarget, bool)> {
    AccessorCall::of(cx)
        .trap_target(callee)
        .filter(|&(_, crosses)| crosses)
}

/// The activation of a native's call of `target` with `args` from the lane's running
/// function (`Vm::native_callback_in_lane`), as the lane's own call would make it from the call
/// record `call`, completing to the native (`Completion::ReturnsToNative`): by its shape
/// (`PreparedShape`), or, for a gathering target, whose rest array it makes, or a call
/// without room, which grows the stack for the general path it takes, as
/// `activate_keeping_in_lane` makes it. Its first record, or `None` where the lane would not
/// activate the call.
pub(in crate::dispatch_fast) fn push_callback_in_lane(
    cx: *mut LaneContext,
    call: Ip,
    target: &ScriptCallTarget,
    args: &[Value],
    this: Value,
    crosses: bool,
) -> Option<Ip> {
    debug_assert_eq!(
        crosses,
        crosses_in_lane::<true>(cx, target),
        "a native's lane callee crosses where its program is another"
    );
    if !crosses && let Some(start) = push_prepared_callback(cx, call, target, args, this) {
        return Some(start);
    }
    let (r, arguments) = (
        unsafe { (*cx).registers },
        ActivationArguments::Kept(args.as_ptr(), args.len()),
    );
    let (_, start) = if crosses {
        activate_keeping_in_lane::<true>(cx, r, call, target, arguments, this, false, None).ok()?
    } else {
        activate_keeping_in_lane::<false>(cx, r, call, target, arguments, this, false, None).ok()?
    };
    let vm = unsafe { vm(cx) };
    // Given its completion where it is, a header's side record or the record (no spill).
    vm.lane_stack.recomplete_top(Completion::ReturnsToNative);
    Some(start)
}

/// The first record of the activation of a native's call of `target` with `args` that the lane
/// takes by the call's prepared shape (`push_callback_in_lane`); `None` where the shape does not
/// admit it.
fn push_prepared_callback(
    cx: *mut LaneContext,
    call: Ip,
    target: &ScriptCallTarget,
    args: &[Value],
    this: Value,
) -> Option<Ip> {
    // SAFETY: the running lane's context, which nothing else accesses.
    let shape = PreparedShape::of(unsafe { &*cx }, call, target, args.len());
    let shape = shape.as_ref()?;
    push_prepared_in_lane(cx, shape, &shape.entry(target, this), args)
}
