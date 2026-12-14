//! dispatch_fast: the bindings of forwarded calls of the callee a call site links, passed their values
//! as a spread's or a forwarded call's (`passed_linked_binding_in_lane`); the handler runs the staged
//! activation of the binding (`call_misses::linked_step`).
use super::*;
use quench_runtime::vm::call_arguments::INLINE_ARGUMENTS;

/// The activation a linked call binds: a plain call's push of `.1` values (`step_entry_of`), or a
/// rest body's gathering window (`step_activation_of`).
pub(in crate::dispatch_fast) enum LinkedCall<'a> {
    Plain(LanePlainEntry<'a, true, false>, u16),
    Window(LaneWindowCall<'a, false>),
}

/// `call_spread_miss` of a callee the site links: the elements of the intact `list`, `length`
/// of them, passed as `passed_linked_binding_in_lane` passes values, read in place from a wide
/// backing, decoded from a narrow one. `None` for any other call, which the general spread
/// path makes.
#[inline(always)]
pub(in crate::dispatch_fast) fn spread_linked_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (list, length): (Value, usize),
    decoded: &'a mut [Value; INLINE_ARGUMENTS],
    slot: &'a mut Option<ScriptCallTarget>,
) -> Option<LinkedCall<'a>> {
    let argc = u16::try_from(length).ok()?;
    let elements = unsafe { vm(cx) }.heap_reads().array_elements(list)?;
    let arena = unsafe { vm(cx) }.heap_reads().element_arena();
    let (passed, valid) = match elements.wide_values(arena) {
        Some(values) => (values.as_ptr(), argc),
        None => {
            let mut valid = 0;
            for (slot, value) in decoded.iter_mut().zip(elements.iter(arena).take(length)) {
                *slot = value;
                valid += 1;
            }
            (decoded.as_ptr(), valid)
        }
    };
    passed_linked_binding_in_lane(cx, (r, ip), i, (passed, argc, valid), slot)
}

/// A spread call of a callee the site links (`Vm::linked_script_call_entry`, as a plain
/// call's), passed the `argc` values at `passed`, of which the first `valid` may be read: a
/// rest body that keeps nothing as a gathering window (`LaneWindowCall::gathering`), else a target
/// keeping nothing (`ScriptCallTarget::forwards`) activated as a plain call is
/// (`LanePlainEntry`), taking the values as its parameters or dropping those past them.
/// `passed` stays valid until the activation is made: no collection runs inside it. `None`
/// for any other call.
#[inline(always)]
pub(in crate::dispatch_fast) fn passed_linked_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    (passed, argc, valid): (*const Value, u16, u16),
    slot: &'a mut Option<ScriptCallTarget>,
) -> Option<LinkedCall<'a>> {
    let vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    if constructing_in_lane(vm, callee) {
        return None;
    }
    // SAFETY: as `Vm::script_call_entry`: read in place, not copied (64 bytes a call), since
    // nothing before the activation is made resolves a target or collects; a gathering window
    // that makes a rest array holds a copy in `slot` (`gathering_linked_binding_in_lane`).
    let target = vm
        .linked_script_call_entry(callee, &i.call_link)
        .map(|target| unsafe { &*target })?;
    if target.entry == CallEntry::Gathers && target.forms & TARGET_GATHERS_KEEPING == 0 {
        return gathering_linked_binding_in_lane(
            cx,
            (r, ip),
            i,
            target,
            (passed, argc, valid),
            slot,
        );
    }
    plain_linked_binding_in_lane(cx, (r, ip), i, target, (passed, argc, valid))
}

/// `passed_linked_binding_in_lane` of a rest-gathering target that keeps nothing: its rest array is
/// made by the window's entry, once the lane has room for it, so a target whose window makes one
/// is the copy in `slot`, which the allocation cannot move.
#[inline]
fn gathering_linked_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    target: &'a ScriptCallTarget,
    (passed, argc, valid): (*const Value, u16, u16),
    slot: &'a mut Option<ScriptCallTarget>,
) -> Option<LinkedCall<'a>> {
    let vm = unsafe { vm(cx) };
    if !admits_activation_in_lane(target) || valid < argc {
        return None;
    }
    // Refused here, not by the activation: without room it makes the lane's activations
    // frames (`script_call_frame_in_lane`), after which the caller may not go on in the lane.
    if plain_activation_refused(cx, ip)
        || !admits_room_in_lane(vm, gathering_room(target, argc))
    {
        return None;
    }
    let this = call_this_in_lane(vm, target, r.get(i.c))?;
    let target = if target.forms & TARGET_REST_VIEW != 0 {
        target
    } else {
        &*slot.insert(*target)
    };
    Some(LinkedCall::Window(LaneWindowCall::gathering(
        cx,
        (r, ip),
        target,
        (passed, argc),
        this,
    )))
}

/// The room a gathering activation of `target` takes for `argc` values: its own, plus the values
/// themselves when its rest view keeps them (`TARGET_REST_VIEW`).
#[inline(always)]
fn gathering_room(target: &ScriptCallTarget, argc: u16) -> usize {
    usize::from(target.room)
        + if target.forms & TARGET_REST_VIEW != 0 {
            usize::from(argc)
        } else {
            0
        }
}

/// `passed_linked_binding_in_lane` of a linked target that takes the values as a plain call's push
/// (`LanePlainEntry`): its parameters, the values past them dropped.
#[inline]
fn plain_linked_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    target: &'a ScriptCallTarget,
    (passed, argc, valid): (*const Value, u16, u16),
) -> Option<LinkedCall<'a>> {
    let vm = unsafe { vm(cx) };
    if !plain_linked_admits_in_lane(cx, i, target, argc) {
        return None;
    }
    let this = call_this_in_lane(vm, target, r.get(i.c))?;
    let argc = argc.min(target.params);
    if valid < argc {
        return None;
    }
    Some(LinkedCall::Plain(
        LanePlainEntry::<true, false> {
            cx,
            r,
            ip,
            target,
            passed,
            this,
            constructs: false,
        },
        argc,
    ))
}

/// Whether `target` takes the `argc` values of the linked call `i` as a plain call's push: it keeps
/// none of them, is passed at most its parameters or drops the rest, and the lane has room for it.
#[inline(always)]
fn plain_linked_admits_in_lane(
    cx: *mut LaneContext,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
    argc: u16,
) -> bool {
    let vm = unsafe { vm(cx) };
    let returns = i.returns_from_frame();
    admits_activation_in_lane(target)
        && !target.forwards()
        && (argc <= target.params || target.drops_extra_arguments())
        && (!returns || returning_call_admitted(cx))
        && activation_room_in_lane(vm, target)
}
