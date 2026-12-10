//! The register operations of `step`: moves, constants, the local slots and the safepoint, plus
//! `!` and `Nop`, each reaching the arm that owns it.
use super::locals::{LOCAL_KINDS, local_step_of};
use super::*;

/// The kinds of the register operations `register_step_of` and `step_of` route here.
pub(super) const REGISTER_KINDS: &[u16] = &[
    super::op_kind::MOVE,
    super::op_kind::LOAD_CONST,
    super::op_kind::LOAD_LOCAL_PLAIN,
    super::op_kind::STORE_LOCAL_PLAIN,
    super::op_kind::LOAD_LOCAL_CHECKED,
    super::op_kind::STORE_LOCAL_CHECKED,
    super::op_kind::INITIALIZE_LOCAL,
    super::op_kind::LOGICAL_NOT,
    super::op_kind::SAFEPOINT,
    super::op_kind::NOP,
];

/// The operations that only move values between registers, locals and the stage.
#[inline(always)]
pub(super) fn register_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Move {
            destination,
            source,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::MOVE]) } {
                Step::Value(frame.move_register(stage, destination, source))
            } else {
                unreachable!()
            }
        }
        Operation::LoadConst {
            destination,
            constant,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_CONST]) } {
                let (value, fact) = frame.constant(stage, constant);
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            } else {
                unreachable!()
            }
        }
        rest => register_local_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The local-slot arm of `register_step_of`, and its catch-all.
#[inline(always)]
fn register_local_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        local @ (Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::LoadLocalChecked { .. }
        | Operation::StoreLocalChecked { .. }
        | Operation::InitializeLocal { .. }) => {
            if const { super::op_kind::admits(KIND, LOCAL_KINDS) } {
                local_step_of::<KIND, _, _>(stage, frame, local)
            } else {
                unreachable!()
            }
        }
        rest => register_effect_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `!`, `Nop` and safepoint arms of `register_step_of`, and its catch-all.
#[inline(always)]
fn register_effect_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LogicalNot {
            destination,
            source,
            truth,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOGICAL_NOT]) } {
                logical_not(stage, frame, destination, source, truth)
            } else {
                unreachable!()
            }
        }
        Operation::Nop => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::NOP]) } {
                Step::Value(stage.constant(0))
            } else {
                unreachable!()
            }
        }
        rest => register_safepoint_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The safepoint arm of `register_step_of`, and its catch-all.
#[inline(always)]
fn register_safepoint_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Safepoint { proof } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::SAFEPOINT]) } {
                match frame.safepoint(stage, proof) {
                    Some(()) => Step::Value(stage.constant(0)),
                    None => Step::Unresolved,
                }
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { super::op_kind::outside(KIND, REGISTER_KINDS) } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// `register_step_of` for any operation.
#[inline(always)]
fn register_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    register_step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}
