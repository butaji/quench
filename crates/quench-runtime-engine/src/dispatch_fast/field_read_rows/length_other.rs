//! Length-miss resolution (`row_length_other`): direct array, string, typed view, or plain own length.
use super::*;

/// How `requicken_length_other` leaves the miss after inspecting the receiver and requickening
/// any site whose `length` row handles it on subsequent runs.
enum LengthOther {
    Value(Value),
    General,
    Miss,
}

fn requicken_string_length(vm: &Vm, cx: *mut LaneContext, ip: Ip, receiver: Value) -> Option<LengthOther> {
    let proof = prove_string_length(vm, receiver)?;
    requicken(
        cx,
        ip,
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, STRING_LENGTH_SITE, false),
        Why::quicken(proof),
    );
    Some(vm.string_length_value(receiver).map_or(LengthOther::General, LengthOther::Value))
}

fn requicken_typed_length(vm: &mut Vm, cx: *mut LaneContext, ip: Ip, receiver: Value) -> Option<LengthOther> {
    let proof = prove_typed_length(vm, receiver)?;
    requicken(
        cx,
        ip,
        lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, TYPED_LENGTH_SITE, false),
        Why::quicken(proof),
    );
    Some(crate::dispatch_fast::length_read(vm, receiver).map_or(LengthOther::General, LengthOther::Value))
}

fn requicken_plain_length(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    receiver: Value,
) -> Option<LengthOther> {
    let proof = prove_plain_own_length(cx, i, receiver)?;
    requicken(cx, ip, own_formed_handler::<false>(None), Why::quicken(proof));
    // SAFETY: the context's program outlives the lane run.
    let value = unsafe { vm(cx) }.primary_own_field_hit(unsafe { &*(*cx).code }, receiver, i.c);
    Some(value.map_or(LengthOther::General, LengthOther::Value))
}

fn requicken_length_other(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> LengthOther {
    let vm = unsafe { vm(cx) };
    let receiver = r.get(Register::from_raw(i.b));
    if let Some(length) = vm.array_length_value(receiver) {
        return LengthOther::Value(length);
    }
    requicken_string_length(vm, cx, ip, receiver)
        .or_else(|| requicken_typed_length(vm, cx, ip, receiver))
        .or_else(|| requicken_plain_length(cx, ip, i, receiver))
        .unwrap_or(LengthOther::Miss)
}

/// `row_length_other`'s outcome: a receiver whose `length` answers cleanly in-lane completes
/// directly; any other receiver (an inherited `length` method, a getter) names an ordinary field,
/// which the field-read miss moves to the row its site's tier calls for and reads through the caches.
pub(super) fn length_other_resumed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Resumed {
    match requicken_length_other(cx, r, ip, i) {
        LengthOther::Value(value) if i.returns_from_frame() => {
            crate::dispatch_fast::return_value_general_in_lane(cx, ip, value)
        }
        LengthOther::Value(value) => {
            r.set(Register::from_raw(i.a), value);
            Resumed::At(r, following(ip), Carried::script_in(cx, view))
        }
        LengthOther::General => general_step(cx, r, ip, Carried::script_in(cx, view)),
        LengthOther::Miss => get_field_miss_resumed(cx, r, ip, i, view),
    }
}
