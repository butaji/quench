//! The value-level operations of `step`: `this`, the callee, coercion, case indices, the `typeof`
//! forms, and the heap's name operations, each routed to its own owner.
use crate::staged::op_kind::{KindGroup, kind_group};
use super::*;

// The kinds of the value names: the environment, global and protocol operations `names::step_of` owns
// among the values.
kind_group!(ValueNamesKinds_ = super::op_kind::kind_types::LoadEnvLocal_, super::op_kind::kind_types::StoreEnvLocal_, super::op_kind::kind_types::ArgumentsLength_, super::op_kind::kind_types::ArgumentGet_, super::op_kind::kind_types::GlobalTypeof_, super::op_kind::kind_types::GlobalWrite_, super::op_kind::kind_types::GlobalLexicalLoad_, super::op_kind::kind_types::GlobalLexicalStore_, super::op_kind::kind_types::Protocol_, super::op_kind::kind_types::ForInNext_, super::op_kind::kind_types::EnumeratedGet_);

// The kinds the heap owns: every value-level kind and the value names, where `KIND` is none of them.
kind_group!(HeapOutsideKinds_ = super::op_kind::kind_types::RequireObjectCoercible_, super::op_kind::kind_types::LoadThis_, super::op_kind::kind_types::LoadCallee_, super::op_kind::kind_types::StringCaseIndex_, super::op_kind::kind_types::RequireIteratorResult_, super::op_kind::kind_types::TypeofIndex_, super::op_kind::kind_types::TypeofTest_, super::op_kind::kind_types::TypeofString_, super::op_kind::kind_types::LoadEnvLocal_, super::op_kind::kind_types::StoreEnvLocal_, super::op_kind::kind_types::ArgumentsLength_, super::op_kind::kind_types::ArgumentGet_, super::op_kind::kind_types::GlobalTypeof_, super::op_kind::kind_types::GlobalWrite_, super::op_kind::kind_types::GlobalLexicalLoad_, super::op_kind::kind_types::GlobalLexicalStore_, super::op_kind::kind_types::Protocol_, super::op_kind::kind_types::ForInNext_, super::op_kind::kind_types::EnumeratedGet_);

/// The value-level operations, then the heap's (`step`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn value_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::RequireObjectCoercible { register } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::RequireObjectCoercible_,
            require_object_coercible(stage, frame, register)
        ),
        Operation::LoadThis { destination } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::LoadThis_,
            load_this(stage, frame, destination, frame.miss())
        ),
        Operation::LoadCallee { destination } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::LoadCallee_,
            load_callee(stage, frame, destination)
        ),
        rest => value_case_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The case-index and iterator-result arms of `value_step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_case_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::StringCaseIndex {
            destination,
            source,
            start,
            count,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::StringCaseIndex_,
            string_case_index(stage, frame, destination, source, start, count)
        ),
        Operation::RequireIteratorResult { register } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::RequireIteratorResult_,
            super::iteration::require_iterator_result(stage, frame, register, frame.miss())
        ),
        rest => value_typeof_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `typeof` index and test arms of `value_step_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_typeof_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::TypeofIndex {
            destination,
            source,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::TypeofIndex_,
            super::control::typeof_index(stage, frame, destination, source)
        ),
        Operation::TypeofTest {
            destination,
            source,
            index,
            negated,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::TypeofTest_,
            super::control::typeof_test(stage, frame, destination, source, index, negated)
        ),
        rest => value_string_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `typeof` string arm of `value_step_of`, then the name and heap arms.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_string_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::TypeofString {
            destination,
            source,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::TypeofString_,
            super::control::typeof_string(stage, frame, destination, source)
        ),
        rest => value_heap_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The name arm of `value_step_of`, then the heap's catch-all.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_heap_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        names @ (Operation::LoadEnvLocal { .. }
        | Operation::StoreEnvLocal { .. }
        | Operation::ArgumentsLength { .. }
        | Operation::ArgumentGet { .. }
        | Operation::GlobalTypeof { .. }
        | Operation::GlobalWrite { .. }
        | Operation::GlobalLexicalLoad { .. }
        | Operation::GlobalLexicalStore { .. }
        | Operation::Protocol { .. }
        | Operation::ForInNext { .. }
        | Operation::EnumeratedGet { .. }) => admitted_arm!(
            KIND,
            ValueNamesKinds_,
            super::names::step_of::<KIND, _, _>(stage, frame, names)
        ),
        heap => excluded_arm!(
            KIND,
            HeapOutsideKinds_,
            super::heap::heap_step_of::<KIND, _, _>(stage, frame, heap)
        ),
    }
}

/// `StringCaseIndex`: the frame's case-table index of `source` among the constants `start..start + count`,
/// defined into `destination`; a frame with no case table leaves it to the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn string_case_index<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    start: u32,
    count: u16,
) -> Step<S::Word, F::Control> {
    match frame.case_index(stage, source, start, count) {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

/// LoadCallee of `destination`: the frame's function word and fact; where the frame does not hold
/// it, leave at the miss edge, where the VM reads it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn load_callee<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    let Some((value, fact)) = frame.callee_value(stage) else {
        return Step::Unresolved;
    };
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// RequireObjectCoercible of `register`: its tagged word where it is neither `null` nor
/// `undefined`; those leave at the frame's miss edge.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn require_object_coercible<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let value = frame.tagged(stage, register);
    let null = stage.eq_imm(value, crate::Value::NULL.to_bits());
    let undefined = stage.eq_imm(value, crate::Value::UNDEFINED.to_bits());
    let nullish = stage.either(null, undefined);
    match stage.guard_false(nullish, miss) {
        Some(()) => Step::Value(value),
        None => {
            frame.object_coercion_failed(stage, value);
            Step::Unresolved
        }
    }
}
