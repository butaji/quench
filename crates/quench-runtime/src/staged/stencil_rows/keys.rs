//! The key rows: property keys, `typeof` tests and names, for-in and iterator results of a stencil, run as each row's own step.

use crate::staged::op_kind::KindGroup;
use super::super::steps::{step_generic_of, step_names_of, value_step_of, step_value_of};
use super::super::{NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::Register;

/// `RequireIteratorResult` of `register`: continues where it holds an object or array record, run as its value step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_iterator_result_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
) -> Step<S::Word, F::Control> {
    step_value_of::<KIND, _, _>(stage, frame, Operation::RequireIteratorResult { register })
}

/// `PropertyKey` of the string in `source` into `destination`, run as its generic step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_property_key_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_typeof_index_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    value_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::TypeofIndex {
            destination,
            source,
        },
    )
}

/// `TypeofString` of `source` into `destination`, run as its step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_typeof_string_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    value_step_of::<KIND, _, _>(
        stage,
        frame,
        Operation::TypeofString {
            destination,
            source,
        },
    )
}

/// `TypeofTest` of `source` against the name at `index` (negated where `NEGATED`) into `destination`, run as its row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_typeof_test_of<
    KIND: KindGroup,
    const NEGATED: bool,
    S: NumericStage + crate::staged::ArenaStage,
    F: NumericFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    index: u64,
) -> Step<S::Word, F::Control> {
    if const { crate::staged::op_kind::admits::<KIND, crate::staged::op_kind::kind_types::TypeofTest_>() } {
        super::super::control::typeof_test_instance::<S, F, NEGATED>(stage, frame, destination, source, index)
    } else {
        Step::Unresolved
    }
}

/// `ForInNext` of the for-in state in `state` into `destination`, run as its names step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_for_in_next_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    state: Register,
) -> Step<S::Word, F::Control> {
    step_names_of::<KIND, _, _>(stage, frame, Operation::ForInNext { destination, state })
}

/// `instanceof` of a held constructor, run as the walk its row runs on the operands' words: where the
/// constructor word `constructor` is the held identity `held`, the value word `value`'s prototype chain over
/// `records` is walked for the link `link` and its boolean written to `destination`; `None` leaves the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_held_instanceof_of<S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    words: HeldInstanceOf<S::Word>,
    destination: Register,
    miss: S::Miss,
) -> Option<()> {
    let held = stage.eq(words.constructor, words.held);
    stage.guard(held, miss)?;
    let holds = super::super::object::instanceof_by_words(
        stage,
        words.value,
        words.link,
        miss,
    )?;
    let (boolean, fact) = frame.boolean(stage, holds);
    frame.write(stage, destination, boolean, fact);
    Some(())
}

/// The words a held-constructor `instanceof` reads (`step_held_instanceof_of`): the object record table, the
/// value and constructor operands, the constructor identity the site holds and the prototype link it walks for.
#[derive(Clone, Copy)]
pub(crate) struct HeldInstanceOf<W> {
    pub(crate) value: W,
    pub(crate) constructor: W,
    pub(crate) held: W,
    pub(crate) link: W,
}
