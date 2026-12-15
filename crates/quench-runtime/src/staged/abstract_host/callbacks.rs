//! The array natives that call a callback argument. The solve calls the callback as a call site, with
//! the arguments the native passes it (the element, the index and the receiver), instead of releasing
//! it as code the solve does not see. The native's own effects are the callback's, read from its
//! summary, the receiver's elements, and a fresh array for `map` and `filter`.

use super::super::Allocation;
use super::super::abstract_calls::Passed;
use super::super::abstract_frame::Slot;
use super::super::abstract_objects::{ELEMENTS, undefined};
use super::super::abstract_stage::Abstract;
use crate::ValueType;
use crate::heap::Native;
use crate::typed_ir::{IntRange, Type};

/// The values a native passes its callback on each call.
#[derive(Clone, Copy)]
enum Passes {
    /// `(element, index, receiver)`, with the second argument as the callback's `this`.
    Visit,
    /// `(accumulator, element, index, receiver)`: the accumulator is any word, since the callback's
    /// own answers feed it.
    Fold,
    /// `(element, element)`, as a sort comparator is called.
    Pair,
}

/// What the native answers, given what its callback answered.
#[derive(Clone, Copy)]
enum Answers {
    Undefined,
    Boolean,
    Element,
    Index,
    Receiver,
    Any,
    /// A fresh array of the callback's answers.
    Mapped,
    /// A fresh array of the receiver's elements the callback is called on.
    Filtered,
}

/// A native that calls a callback argument: the position of that argument, what each call passes
/// the callback and what the native answers.
#[derive(Clone, Copy)]
pub(in crate::staged) struct Callback {
    pub(in crate::staged) argument: usize,
    passes: Passes,
    answers: Answers,
}

/// The natives that call a callback argument, with its position, what it is passed and what the
/// native answers. A native not listed here is code the solve does not see.
const CALLBACKS: &[(Native, usize, Passes, Answers)] = &[
    (Native::ArrayForEach, 0, Passes::Visit, Answers::Undefined),
    (Native::ArrayMap, 0, Passes::Visit, Answers::Mapped),
    (Native::ArrayFilter, 0, Passes::Visit, Answers::Filtered),
    (Native::ArraySome, 0, Passes::Visit, Answers::Boolean),
    (Native::ArrayEvery, 0, Passes::Visit, Answers::Boolean),
    (Native::ArrayFind, 0, Passes::Visit, Answers::Element),
    (Native::ArrayFindLast, 0, Passes::Visit, Answers::Element),
    (Native::ArrayFindIndex, 0, Passes::Visit, Answers::Index),
    (Native::ArrayFindLastIndex, 0, Passes::Visit, Answers::Index),
    (Native::ArrayReduce, 0, Passes::Fold, Answers::Any),
    (Native::ArrayReduceRight, 0, Passes::Fold, Answers::Any),
    (Native::ArraySort, 0, Passes::Pair, Answers::Receiver),
];

/// Each native's callback row, indexed by the native, derived once from `CALLBACKS`.
const CALLBACK_OF: [Option<Callback>; Native::COUNT as usize] = callback_table();

const fn callback_table() -> [Option<Callback>; Native::COUNT as usize] {
    let mut table = [None; Native::COUNT as usize];
    let mut row = 0;
    while row < CALLBACKS.len() {
        let (native, argument, passes, answers) = CALLBACKS[row];
        table[native as usize] = Some(Callback {
            argument,
            passes,
            answers,
        });
        row += 1;
    }
    table
}

/// The callback row of the one native `natives` names, where that native calls a callback.
pub(in crate::staged) fn of(natives: &[Native]) -> Option<Callback> {
    let [native] = natives else { return None };
    CALLBACK_OF[*native as usize]
}

/// The callee, the `this` and the arguments of one call of `callback` by the native on `receiver`.
/// Solve-time only: the arguments are a `Passed`, which owns its list.
#[cold]
pub(in crate::staged) fn arguments(
    stage: &mut Abstract,
    callback: Callback,
    receiver: Slot,
    passed: &Passed,
) -> (Slot, Slot, Passed) {
    let element = stage.element_of(receiver);
    let index = IntRange::bounds(0, i64::from(i32::MAX)).map_or(Slot::ANY, Slot::of_ints);
    let (values, this) = match callback.passes {
        Passes::Visit => (vec![element, index, receiver], passed.at(1)),
        Passes::Fold => (vec![Slot::ANY, element, index, receiver], undefined()),
        Passes::Pair => (vec![element, element], undefined()),
    };
    let arguments = Passed {
        listed: values,
        rest: undefined(),
    };
    (passed.at(callback.argument), this, arguments)
}

/// What the native answers on `receiver`, made at call `at`, where its callback answered `returned`.
pub(in crate::staged) fn answer(
    stage: &mut Abstract,
    callback: Callback,
    (receiver, at): (Slot, (u32, u32)),
    returned: Slot,
) -> Slot {
    match callback.answers {
        Answers::Undefined => undefined(),
        Answers::Boolean => Slot::of_type(Type::language(ValueType::Boolean)),
        Answers::Element => stage.element_of(receiver),
        Answers::Index => Slot {
            ty: Type::NUMBER,
            ..Slot::ANY
        },
        Answers::Receiver => receiver,
        Answers::Any => Slot::ANY,
        Answers::Mapped => fresh_array(stage, at, returned),
        Answers::Filtered => {
            let element = stage.element_of(receiver);
            fresh_array(stage, at, element)
        }
    }
}

/// A fresh array made at `at` whose one element is `value`.
fn fresh_array(stage: &mut Abstract, at: (u32, u32), value: Slot) -> Slot {
    let allocation = Allocation::Array {
        length: 0,
        numbers: false,
        one_based: false,
    };
    let slot = Slot {
        value: stage.allocate(at, allocation),
        ty: Type::language(ValueType::Object),
    };
    stage.named_store(slot, ELEMENTS, value);
    slot
}
