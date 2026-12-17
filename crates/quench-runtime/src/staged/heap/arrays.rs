//! The array and typed-array operations of a staged frame's heap: the direct array check, the
//! lengths and the append, each answered by the frame.

use crate::staged::op_kind::KindGroup;
use super::*;
use op_kind::{split_admitted, admitted};

/// The array and typed-array operations over a frame's heap: each answer is the frame's
/// (`Frame::direct_array`, `array_length`, `typed_length`, `array_append`), and the default leaves
/// the row to the VM.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn array_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let operation = match split_admitted::<KIND, DirectArray_, _, _>(operation) {
        Ok(fields) => return direct_array_step(stage, frame, fields),
        Err(operation) => operation,
    };
    let operation = match split_admitted::<KIND, ArrayLength_, _, _>(operation) {
        Ok(fields) => return array_length_step(stage, frame, fields),
        Err(operation) => operation,
    };
    let operation = match split_admitted::<KIND, TypedLength_, _, _>(operation) {
        Ok(fields) => return typed_length_step(stage, frame, fields),
        Err(operation) => operation,
    };
    match admitted::<KIND, ArrayAppend_, _, _>(operation) {
        Some(fields) => array_append_step(stage, frame, fields),
        None => Step::Unresolved,
    }
}

/// The direct array check: the frame's answer is the constant zero word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn direct_array_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: DirectArrayFields,
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    match frame.direct_array(stage, fields.source) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// An array length: the frame's length word is written to the destination.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn array_length_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: ArrayLengthFields,
) -> Step<S::Word, F::Control> {
    let ArrayLengthFields {
        destination,
        source,
    } = fields;
    stage.heap_read();
    match frame.array_length(stage, source) {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

/// A typed array's length: the frame's length word is written to the destination.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn typed_length_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: TypedLengthFields,
) -> Step<S::Word, F::Control> {
    let TypedLengthFields {
        destination,
        source,
    } = fields;
    stage.heap_read();
    match frame.typed_length(stage, source) {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

/// An array append: the appended word is the value the append defines.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn array_append_step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    fields: ArrayAppendFields,
) -> Step<S::Word, F::Control> {
    let ArrayAppendFields { array, value } = fields;
    let word = frame.tagged(stage, value);
    // The append writes the backing; the VM's fallback grows it, which allocates storage.
    stage.heap_read();
    stage.heap_write();
    stage.allocate(AllocKind::Storage);
    defined_step(word, frame.array_append(stage, array, word))
}
