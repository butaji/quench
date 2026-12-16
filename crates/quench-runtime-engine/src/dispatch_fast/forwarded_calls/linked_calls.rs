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

/// A register window is stable for the activation. An array's backing can only
/// be borrowed after the callee has been resolved.
pub(in crate::dispatch_fast) enum PassedValues<'a> {
    Window(&'a [Value]),
    Spread(Value, usize, &'a mut [Value; INLINE_ARGUMENTS]),
}

impl PassedValues<'_> {
    /// The pointer, argument count and readable prefix. A narrow spread may
    /// only fit part of its elements in the decoding buffer.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn read(self, vm: &Vm) -> Option<(*const Value, u16, u16)> {
        let (list, length, decoded) = match self {
            Self::Window(values) => {
                let count = u16::try_from(values.len()).ok()?;
                return Some((values.as_ptr(), count, count));
            }
            Self::Spread(list, length, decoded) => (list, length, decoded),
        };
        let argc = u16::try_from(length).ok()?;
        let elements = vm.heap_reads().array_elements(list)?;
        let arena = vm.heap_reads().element_arena();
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
        Some((passed, argc, valid))
    }
}

/// Link the callee before borrowing array storage. A gathering entry binds
/// its rest window, while a plain entry may drop unused arguments.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::dispatch_fast) fn passed_linked_binding_in_lane<'a>(
    cx: *mut LaneContext,
    (r, ip): (Registers, Ip),
    i: &LaneInstruction,
    values: PassedValues<'a>,
    slot: &'a mut Option<ScriptCallTarget>,
) -> Option<LinkedCall<'a>> {
    let runtime = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    if constructing_in_lane(runtime, callee) {
        return None;
    }
    let entry = match runtime.linked_script_call_entry(callee, &i.call_link) {
        Some(entry) => entry,
        None => link_passed_target(cx, callee, i)?,
    };
    // SAFETY: read only the final link. No resolution or collection occurs before
    // activation. A gathering window that allocates first copies its target to slot.
    let (passed, argc, valid) = values.read(unsafe { vm(cx) })?;
    let target = unsafe { &*entry };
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

/// A callee reached only through argument windows has no ordinary call to seed
/// its link. Use the same admission and warmup as a list call. Resolution can move
/// the target cache, so acquire the site's link only after it succeeds.
#[cold]
#[inline(never)]
fn link_passed_target(
    cx: *mut LaneContext,
    callee: Value,
    i: &LaneInstruction,
) -> Option<*const ScriptCallTarget> {
    script_target_in_lane(cx, callee)?;
    unsafe { vm(cx) }.linked_script_call_entry(callee, &i.call_link)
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
    let this = call_this_in_lane(vm, target, r.get(Register::from_raw(i.c)))?;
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
    let this = call_this_in_lane(vm, target, r.get(Register::from_raw(i.c)))?;
    let argc = argc.min(target.params);
    if valid < argc {
        return None;
    }
    Some(LinkedCall::Plain(
        LanePlainEntry::<true, false>::new(cx, (r, ip), target, passed, (this, false)),
        argc,
    ))
}

/// Whether `target` takes the `argc` values of the linked call `i` as a plain call's push: it keeps
/// none of them, is passed at most its parameters or drops the rest, and the lane has room for it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
