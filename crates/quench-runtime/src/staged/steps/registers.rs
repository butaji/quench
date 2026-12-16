//! The register operations of `step`: moves, constants, the local slots and the safepoint, plus
//! `!` and `Nop`, each reaching the arm that owns it.
use crate::staged::op_kind::{KindGroup, kind_group};
use super::locals::{LocalKinds_, local_step_of};
use super::*;

// The kinds of the register operations `register_step_of` and `step_of` route here.
kind_group!(RegisterKinds_ = super::op_kind::kind_types::Move_, super::op_kind::kind_types::LoadConst_, super::op_kind::kind_types::LoadLocalPlain_, super::op_kind::kind_types::StoreLocalPlain_, super::op_kind::kind_types::LoadLocalChecked_, super::op_kind::kind_types::StoreLocalChecked_, super::op_kind::kind_types::InitializeLocal_, super::op_kind::kind_types::LogicalNot_, super::op_kind::kind_types::Safepoint_, super::op_kind::kind_types::Nop_);

/// The operations that only move values between registers, locals and the stage.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn register_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Move {
            destination,
            source,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Move_,
            Step::Value(frame.move_register(stage, destination, source))
        ),
        Operation::LoadConst {
            destination,
            constant,
        } => {
            admitted_arm!(KIND, super::op_kind::kind_types::LoadConst_, {
                load_constant(stage, frame, destination, constant)
            })
        }
        rest => register_local_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// Materialize either a pool literal or a binding stable for the run.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn load_constant<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: crate::bytecode::Register,
    constant: crate::staged::Constant,
) -> Step<S::Word, F::Control> {
    let (value, fact) = match constant.argument_index() {
        None => frame.constant(stage, constant),
        Some(index) => {
            let name = crate::staged::GlobalName::Argument(index);
            let Some(answer) = frame.global_name(stage, name, None) else {
                return Step::Unresolved;
            };
            answer
        }
    };
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// The local-slot arm of `register_step_of`, and its catch-all.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn register_local_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        local @ (Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::LoadLocalChecked { .. }
        | Operation::StoreLocalChecked { .. }
        | Operation::InitializeLocal { .. }) => admitted_arm!(
            KIND,
            LocalKinds_,
            local_step_of::<KIND, _, _>(stage, frame, local)
        ),
        rest => register_effect_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The `!`, `Nop` and safepoint arms of `register_step_of`, and its catch-all.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn register_effect_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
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
        Operation::Nop => {
            admitted_arm!(KIND, super::op_kind::kind_types::Nop_, Step::Value(stage.constant(0)))
        }
        rest => register_safepoint_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The safepoint arm of `register_step_of`, and its catch-all.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn register_safepoint_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::Safepoint { proof } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::Safepoint_,
            match frame.safepoint(stage, proof) {
                Some(()) => Step::Value(stage.constant(0)),
                None => Step::Unresolved,
            }
        ),
        _ => excluded_arm!(KIND, RegisterKinds_, Step::Unresolved),
    }
}
