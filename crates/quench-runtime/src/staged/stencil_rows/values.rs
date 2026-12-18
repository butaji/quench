//! The value rows: equality, `void`, local initialization, object coercibility and value-form relations of a stencil,
//! run as each row's own step.

use crate::staged::op_kind::KindGroup;
use super::super::numeric::step_of as number_step_of;
use super::super::steps::{step_generic_of, step_local_of, step_value_of};
use super::super::{Domain, NumberOperation, NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{Operand, Register};
use crate::codes::{
    STAGED_RELVAL_EQ, STAGED_RELVAL_GE, STAGED_RELVAL_GT, STAGED_RELVAL_LE, STAGED_RELVAL_LT,
};
use crate::vm::operations::NumberRelation;

/// `InitializeTdz` of local slot `slot` (the deleted marker), run as its local step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_initialize_local_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    slot: u16,
) -> Step<S::Word, F::Control> {
    step_local_of::<KIND, _, _>(stage, frame, Operation::InitializeLocal { slot })
}

/// `RequireObjectCoercible` of `register`: continues where it is neither `null` nor `undefined`, run as its value step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_coercible_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
) -> Step<S::Word, F::Control> {
    step_value_of::<KIND, _, _>(stage, frame, Operation::RequireObjectCoercible { register })
}

/// `Void` into `destination` (`undefined`), run as its generic step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_void_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    step_generic_of::<KIND, _, _>(stage, frame, Operation::Void { destination })
}

/// `Equality` of registers `left` and `right` into `destination` for the flags `STRICT` and `NEGATED`, run as its row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_equality_of<
    KIND: KindGroup,
    const STRICT: bool,
    const NEGATED: bool,
    S: NumericStage + crate::staged::ArenaStage,
    F: NumericFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (left, right): (Register, Register),
) -> Step<S::Word, F::Control> {
    step_generic_of::<KIND, _, _>(stage, frame, Operation::Equality {
        destination,
        left: Operand::register(left),
        right: Operand::register(right),
        strict: STRICT,
        negated: NEGATED,
    })
}

/// The Number relation a value-form relation row of code `kind` computes, from the one table the operator rows define.
const fn relation_value_of(kind: u8) -> NumberRelation {
    match kind {
        STAGED_RELVAL_LT => NumberRelation::LessThan,
        STAGED_RELVAL_LE => NumberRelation::LessEqual,
        STAGED_RELVAL_GT => NumberRelation::GreaterThan,
        STAGED_RELVAL_GE => NumberRelation::GreaterEqual,
        STAGED_RELVAL_EQ => NumberRelation::Equal,
        _ => NumberRelation::NotEqual,
    }
}

/// A relation of code `kind` as a value (`NumberOperation::RelationValue`) in `domain`, its Boolean into `destination`,
/// run as its Number step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_relation_value_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    kind: u8,
    destination: Register,
    (left, right): (Register, Register),
    domain: Domain,
) -> Step<S::Word, F::Control> {
    number_step_of::<KIND, _, _>(
        stage,
        frame,
        NumberOperation::RelationValue(crate::staged::numeric::RelationValueOperation {
            destination,
            left: Operand::register(left),
            right: Operand::register(right),
            relation: relation_value_of(kind),
            domain,
            // The row's operands are proven Numbers, which compare alike under `==` and `===`.
            strict: true,
        }),
    )
}

/// Value equality step (`BINARY_OP_VALUE_EQUAL`, or `_NOT_EQUAL` when `NEGATED`) over stencil register places.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_value_equality_of<
    const NEGATED: bool,
    S: NumericStage + crate::staged::ArenaStage,
    F: NumericFrame<S>,
>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    left: Register,
    right: Register,
) -> Step<S::Word, F::Control> {
    super::super::generic::step_value_equality_of::<NEGATED, S, F>(
        stage,
        frame,
        destination,
        [crate::bytecode::Operand::register(left), crate::bytecode::Operand::register(right)],
    )
}
