//! A realm native's call: the effect its rows state, or the callback it calls.

use crate::heap::Native;
use crate::staged::abstract_frame::Slot;
use crate::staged::abstract_host::callbacks;
use crate::staged::abstract_objects::ELEMENTS;
use crate::staged::abstract_program::Calls;
use crate::staged::abstract_stage::Abstract;
use crate::staged::program_set::ProgramSet;
use crate::typed_ir::Type;

use super::heritage;
use super::{Call, Passed, invoke, released, script_call};

/// A call of realm natives, by the effect their rows state: `call` and `apply` call their
/// receiver; a `Math` function of Numbers answers a Number, reading its arguments only as Numbers
/// (an object argument's `valueOf` runs, so it is released); `push` and `unshift` add their
/// arguments to the receiver's elements and answer the length; `pop` and `shift` answer one of
/// its elements or `undefined`. Any other native, or a construction, is code the solve does not see.
#[cold]
pub(super) fn native_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    call: Call,
    (natives, passed): (&[Native], Passed),
) -> Slot {
    let all = |rule: fn(Native) -> bool| natives.iter().all(|native| rule(*native));
    let Some(receiver) = call.this else {
        return released(stage, &call, &passed);
    };
    let forwarded = match (all(Native::forwards), all(Native::forwards_list)) {
        (true, _) => Some(passed.shifted()),
        (_, true) => Some((passed.at(0), stage.listed(passed.at(1)))),
        _ => None,
    };
    if let Some((this, passed)) = forwarded {
        let call = Call {
            callee: receiver,
            known: None,
            this: Some(this),
            ..call
        };
        return invoke((stage, calls), set, call, passed);
    }
    if let Some(callback) = callbacks::of(natives) {
        return callback_call((stage, calls), set, call, (receiver, callback), &passed);
    }
    heritage::prototype_effect(stage, natives, &passed)
        .or_else(|| native_effect(stage, natives, receiver, &passed))
        .unwrap_or_else(|| released(stage, &call, &passed))
}

/// A native that calls a callback argument: the callback is called as a call site of the
/// native's receiver, with the arguments the native passes it, and the native answers from what it returned.
#[cold]
fn callback_call(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    call: Call,
    (receiver, callback): (Slot, callbacks::Callback),
    passed: &Passed,
) -> Slot {
    let (callee, this, arguments) = callbacks::arguments(stage, callback, receiver, passed);
    let at = call.at;
    let call = call.callback(callee, this);
    let returned = script_call((stage, calls), set, call, arguments);
    callbacks::answer(stage, callback, (receiver, at), returned)
}

/// The number a native answers: any Number.
fn numeric_slot() -> Slot {
    Slot {
        ty: Type::NUMBER,
        ..Slot::ANY
    }
}

/// What natives answer by the effect their rows state; `None` where no row states one.
#[cold]
fn native_effect(
    stage: &mut Abstract,
    natives: &[Native],
    receiver: Slot,
    passed: &Passed,
) -> Option<Slot> {
    let all = |rule: fn(Native) -> bool| natives.iter().all(|native| rule(*native));
    if all(Native::is_math_function) {
        return Some(math_answer(stage, passed));
    }
    if all(Native::adds_elements) {
        return Some(adds_elements(stage, receiver, passed));
    }
    if all(Native::joins_elements) {
        return Some(joins_elements(stage, receiver, passed));
    }
    if all(Native::answers_time_value) && stage.time_value(receiver) {
        return Some(numeric_slot());
    }
    // A native that takes an element out (`pop`, `shift`) shrinks its receiver.
    all(Native::takes_element).then(|| takes_element(stage, receiver))
}

/// A `Math` function of Numbers answers a Number; any other argument is released to code the solve does not see.
fn math_answer(stage: &mut Abstract, passed: &Passed) -> Slot {
    stage.release(
        passed
            .values()
            .filter(|slot| !slot.ty.is_subtype(Type::NUMBER)),
    );
    numeric_slot()
}

/// `push` and `unshift` add their arguments to the receiver's elements and answer the length.
fn adds_elements(stage: &mut Abstract, receiver: Slot, passed: &Passed) -> Slot {
    for argument in passed.listed.iter().copied() {
        stage.named_store(receiver, ELEMENTS, argument);
    }
    numeric_slot()
}

/// `join` answers a String of the receiver's elements and its separator.
fn joins_elements(stage: &mut Abstract, receiver: Slot, passed: &Passed) -> Slot {
    let elements = stage.element_of(receiver);
    stage.converted([elements, passed.at(0)]);
    Slot::of_type(Type::language(crate::ValueType::String))
}

/// `pop` and `shift` answer one of the receiver's elements, which they remove.
fn takes_element(stage: &mut Abstract, receiver: Slot) -> Slot {
    stage.holed(receiver);
    stage.element_of(receiver)
}
