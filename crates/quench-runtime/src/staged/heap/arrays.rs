//! The array and typed-array operations of a staged frame's heap: the direct array check, the
//! lengths and the append, each answered by the frame.

use crate::staged::op_kind::KindGroup;
use super::*;

/// The array and typed-array operations over a frame's heap: each answer is the frame's
/// (`Frame::direct_array`, `array_length`, `typed_length`, `array_append`), and the default leaves
/// the row to the VM.
#[inline(always)]
pub(super) fn array_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        direct @ Operation::DirectArray { .. } => {
            direct_array_step_of::<KIND, _, _>(stage, frame, direct)
        }
        length @ Operation::ArrayLength { .. } => {
            array_length_step_of::<KIND, _, _>(stage, frame, length)
        }
        length @ Operation::TypedLength { .. } => {
            typed_length_step_of::<KIND, _, _>(stage, frame, length)
        }
        append @ Operation::ArrayAppend { .. } => {
            array_append_step_of::<KIND, _, _>(stage, frame, append)
        }
        _ => unreachable!(),
    }
}

/// The direct array check: the frame's answer is the constant zero word.
#[inline(always)]
fn direct_array_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::DirectArray { source } = operation else {
        unreachable!()
    };
    if const { op_kind::admits::<KIND, op_kind::kind_types::DirectArray_>() } {
        match frame.direct_array(stage, source) {
            Some(()) => Step::Value(stage.constant(0)),
            None => Step::Unresolved,
        }
    } else {
        unreachable!()
    }
}

/// An array length: the frame's length word is written to the destination.
#[inline(always)]
fn array_length_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::ArrayLength {
        destination,
        source,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits::<KIND, op_kind::kind_types::ArrayLength_>() } {
        match frame.array_length(stage, source) {
            Some((value, fact)) => {
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            }
            None => Step::Unresolved,
        }
    } else {
        unreachable!()
    }
}

/// A typed array's length: the frame's length word is written to the destination.
#[inline(always)]
fn typed_length_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::TypedLength {
        destination,
        source,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits::<KIND, op_kind::kind_types::TypedLength_>() } {
        match frame.typed_length(stage, source) {
            Some((value, fact)) => {
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            }
            None => Step::Unresolved,
        }
    } else {
        unreachable!()
    }
}

/// An array append: the appended word is the value the append defines.
#[inline(always)]
fn array_append_step_of<KIND: KindGroup, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::ArrayAppend { array, value } = operation else {
        unreachable!()
    };
    if const { op_kind::admits::<KIND, op_kind::kind_types::ArrayAppend_>() } {
        let word = frame.tagged(stage, value);
        defined_step(word, frame.array_append(stage, array, word))
    } else {
        unreachable!()
    }
}
