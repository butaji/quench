//! The flow rows: moves, jumps, comparison jumps, safepoints and back edges, `!` of a stencil, run as each row's own step.

use super::super::steps::{step_arith_of, step_flow_of, step_generic_of, step_of};
use super::super::{Comparison, NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{Operand, Register};

/// `Move` of register `source` into `destination`, run as its flow step.
#[inline(always)]
pub(crate) fn step_move_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    step_flow_of::<KIND, _, _>(
        stage,
        frame,
        Operation::Move {
            destination,
            source,
        },
    )
}

/// `Jump` to the row's target, run as its flow step.
#[inline(always)]
pub(crate) fn step_jump_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
) -> Step<S::Word, F::Control> {
    step_flow_of::<KIND, _, _>(stage, frame, Operation::Jump)
}

/// `JumpIf` on the truthiness of `register` (taken where `taken`), run as its flow step.
#[inline(always)]
pub(crate) fn step_jump_if_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    taken: bool,
) -> Step<S::Word, F::Control> {
    step_flow_of::<KIND, _, _>(stage, frame, Operation::JumpIf { register, taken })
}

/// `CompareJump` of `comparison` over registers `left` and `right`, negated: it branches where the comparison fails,
/// run as its generic step.
#[inline(always)]
pub(crate) fn step_compare_jump_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    comparison: Comparison,
    left: Register,
    right: Register,
) -> Step<S::Word, F::Control> {
    step_generic_of::<KIND, _, _>(
        stage,
        frame,
        Operation::CompareJump {
            comparison,
            left: Operand::register(left),
            right: Operand::register(right),
            negate: true,
        },
    )
}

/// `LogicalNot` of register `source`'s truthiness into `destination`, run as its arithmetic step.
#[inline(always)]
pub(crate) fn step_logical_not_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    step_arith_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LogicalNot {
            destination,
            source,
        },
    )
}

/// `Safepoint` under `proof`: continues unless an interrupt is requested, run as its step.
#[inline(always)]
pub(crate) fn step_safepoint_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    step_of::<KIND, _, _>(stage, frame, Operation::Safepoint { proof })
}

/// `BackEdge` under `proof`: polls the interrupt flag, then counts the taken edge, run as its step.
#[inline(always)]
pub(crate) fn step_back_edge_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    step_of::<KIND, _, _>(stage, frame, Operation::BackEdge { proof })
}
