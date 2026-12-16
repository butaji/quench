//! The element rows of a stencil: a dense or typed element access, an array proof and the lengths,
//! over the stencil's places, run as the row's step.

use crate::staged::op_kind::kind_types::{ElementReadFields, ElementWriteFields};
use super::super::element_rows::{read_step, write_step};
use crate::staged::op_kind::KindGroup;
use super::super::heap::heap_step_of;
use super::super::{NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{Operand, Register};

/// The dense element read `base[key]` into `destination` (`ElementRead`), run as its step: its word, `None` where it leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_element_read_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Register,
    destination: Register,
) -> Option<S::Word> {
    let fields = ElementReadFields {
        base,
        key: Operand::register(key),
        destination,
    };
    match read_step(stage, frame, fields) {
        Step::Value(word) => Some(word),
        _ => None,
    }
}

/// The dense element write `base[key] = value` (`ElementWrite`, not strict), run as its step: `None` where it leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_element_write_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Register,
    key: Register,
) -> Option<()> {
    let fields = ElementWriteFields {
        value,
        base,
        key,
        strict: false,
    };
    match write_step(stage, frame, fields) {
        Step::Value(_) => Some(()),
        _ => None,
    }
}

/// Whether the register `source` holds a direct array (`DirectArray`), run as its step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_direct_array_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> bool {
    let operation = Operation::DirectArray { source };
    matches!(
        heap_step_of::<KIND, _, _>(stage, frame, operation),
        Step::Value(_)
    )
}

/// The length of the array `source` into `destination` (`ArrayLength`), run as its step: whether it holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_array_length_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> bool {
    let operation = Operation::ArrayLength {
        destination,
        source,
    };
    matches!(
        heap_step_of::<KIND, _, _>(stage, frame, operation),
        Step::Value(_)
    )
}

/// The length of the typed array `source` into `destination` (`TypedLength`), run as its step: whether it holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_typed_length_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> bool {
    let operation = Operation::TypedLength {
        destination,
        source,
    };
    matches!(
        heap_step_of::<KIND, _, _>(stage, frame, operation),
        Step::Value(_)
    )
}

/// Appends the word of `value` to the array `array` (`ArrayAppend`), run as its step: whether it holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_array_append_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    array: Register,
    value: Register,
) -> bool {
    let operation = Operation::ArrayAppend { array, value };
    matches!(
        heap_step_of::<KIND, _, _>(stage, frame, operation),
        Step::Value(_)
    )
}
