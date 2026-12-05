//! The key rows: property keys, `typeof` tests and names, for-in and iterator results of a stencil, run as each row's own step.

use super::super::steps::{step_generic_of, step_names_of, step_of, step_value_of};
use super::super::{NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::Register;

/// `RequireIteratorResult` of `register`: continues where it holds an object or array record, run as its value step.
#[inline(always)]
pub(crate) fn step_iterator_result_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
) -> Step<S::Word, F::Control> {
    step_value_of::<KIND, _, _>(stage, frame, Operation::RequireIteratorResult { register })
}

/// `PropertyKey` of the string in `source` into `destination`, run as its generic step.
#[inline(always)]
pub(crate) fn step_property_key_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    step_generic_of::<KIND, _, _>(
        stage,
        frame,
        Operation::PropertyKey {
            destination,
            source,
        },
    )
}

/// `TypeofIndex` of `source` into `destination`, run as its step.
#[inline(always)]
pub(crate) fn step_typeof_index_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::TypeofIndex {
            destination,
            source,
        },
    )
}

/// `TypeofString` of `source` into `destination`, run as its step.
#[inline(always)]
pub(crate) fn step_typeof_string_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::TypeofString {
            destination,
            source,
        },
    )
}

/// `TypeofTest` of `source` against the name at `index` (negated where `negated`) into `destination`, run as its step.
#[inline(always)]
pub(crate) fn step_typeof_test_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    index: u64,
    negated: bool,
) -> Step<S::Word, F::Control> {
    step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::TypeofTest {
            destination,
            source,
            index,
            negated,
        },
    )
}

/// `ForInNext` of the for-in state in `state` into `destination`, run as its names step.
#[inline(always)]
pub(crate) fn step_for_in_next_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    state: Register,
) -> Step<S::Word, F::Control> {
    step_names_of::<KIND, _, _>(stage, frame, Operation::ForInNext { destination, state })
}
