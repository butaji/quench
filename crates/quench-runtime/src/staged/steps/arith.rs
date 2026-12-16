//! The operations a `Binary` or `Unary` row reaches (`step_arith`): the Number operators, the generic
//! operations, `!` and the `typeof` forms.
use crate::staged::op_kind::{KindGroup, kind_group};
use super::*;

// The kinds of the value steps a `Binary` or `Unary` row reaches (`generic::operator_step_of`).
kind_group!(OperatorKinds_ = super::op_kind::kind_types::Void_, super::op_kind::kind_types::Unary_, super::op_kind::kind_types::Equality_, super::op_kind::kind_types::Binary_, super::op_kind::kind_types::CompareJump_);

// The kinds `step_arith` runs itself: any other kind is unresolved on its row.
kind_group!(ArithOutsideKinds_ = super::op_kind::kind_types::Number_, super::op_kind::kind_types::Void_, super::op_kind::kind_types::Unary_, super::op_kind::kind_types::Equality_, super::op_kind::kind_types::Binary_, super::op_kind::kind_types::CompareJump_, super::op_kind::kind_types::LogicalNot_, super::op_kind::kind_types::TypeofIndex_, super::op_kind::kind_types::TypeofTest_, super::op_kind::kind_types::TypeofString_);

/// `step` of a `Binary` or `Unary` row (`RowStep::Arith`): only the operations those decode to.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_arith_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Number(operation) => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Number_,
            numeric::step::<KIND, _, _>(stage, frame, operation)
        ),
        generic @ (Operation::Void { .. }
        | Operation::Unary { .. }
        | Operation::Equality { .. }
        | Operation::Binary { .. }
        | Operation::CompareJump { .. }) => admitted_arm!(
            KIND,
            OperatorKinds_,
            super::generic::operator_step_of::<KIND, _, _>(stage, frame, generic)
        ),
        rest => step_arith_not_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `!` and `typeof` index arms of `step_arith_of`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_arith_not_of<KIND: KindGroup, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LogicalNot {
            destination,
            source,
            truth,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::LogicalNot_,
            logical_not(stage, frame, destination, source, truth)
        ),
        Operation::TypeofIndex {
            destination,
            source,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::TypeofIndex_,
            super::control::typeof_index(stage, frame, destination, source)
        ),
        rest => step_arith_typeof_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `typeof` test and string arms of `step_arith_of`, and its catch-all.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_arith_typeof_of<KIND: KindGroup, S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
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
        Operation::TypeofString {
            destination,
            source,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::TypeofString_,
            super::control::typeof_string(stage, frame, destination, source)
        ),
        _ => excluded_arm!(KIND, ArithOutsideKinds_, Step::Unresolved),
    }
}
