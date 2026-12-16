//! The flow rows: moves, jumps, comparison jumps, safepoints and back edges, `!` of a stencil, run as each row's own step.

use crate::staged::op_kind::KindGroup;
pub(crate) use super::super::steps::step_back_edge_of;
use super::super::steps::{step_arith_of, step_flow_of, step_generic_of, register_step_of};
use super::super::{Comparison, NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{Operand, Register};

/// `Move` of register `source` into `destination`, run as its flow step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_move_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_jump_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
) -> Step<S::Word, F::Control> {
    step_flow_of::<KIND, _, _>(stage, frame, Operation::Jump)
}

/// `JumpIf` on the truthiness of `register` (taken where `taken`), run as its flow step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_jump_if_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    register: Register,
    taken: bool,
    truth: crate::staged::TruthRule,
) -> Step<S::Word, F::Control> {
    step_flow_of::<KIND, _, _>(
        stage,
        frame,
        Operation::JumpIf {
            register,
            taken,
            truth,
        },
    )
}

/// `CompareJump` of `comparison` over registers `left` and `right`, negated: it branches where the comparison fails,
/// run as its generic step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_compare_jump_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_logical_not_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    truth: crate::staged::TruthRule,
) -> Step<S::Word, F::Control> {
    step_arith_of::<KIND, _, _>(
        stage,
        frame,
        Operation::LogicalNot {
            destination,
            source,
            truth,
        },
    )
}

/// `Safepoint` under `proof`: continues unless an interrupt is requested, run as its step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_safepoint_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    register_step_of::<KIND, _, _>(stage, frame, Operation::Safepoint { proof })
}
