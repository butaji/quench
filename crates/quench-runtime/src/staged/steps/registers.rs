//! The register operations of `step`: moves, constants, the local slots and the safepoint, plus
//! `!` and `Nop`, each reaching the arm that owns it.
use crate::staged::op_kind::{KindGroup, kind_group};
use super::locals::{LocalKinds_, local_step_of};
use super::*;

kind_group!(
    /// The kinds of the register operations `register_step_of` and `step_of` route here.
    RegisterKinds_ = super::op_kind::kind_types::Move_, super::op_kind::kind_types::LoadConst_, super::op_kind::kind_types::LoadLocalPlain_, super::op_kind::kind_types::StoreLocalPlain_, super::op_kind::kind_types::LoadLocalChecked_, super::op_kind::kind_types::StoreLocalChecked_, super::op_kind::kind_types::InitializeLocal_, super::op_kind::kind_types::LogicalNot_, super::op_kind::kind_types::Safepoint_, super::op_kind::kind_types::Nop_
);

/// The operations that only move values between registers, locals and the stage.
#[inline(always)]
pub(super) fn register_step_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
                let (value, fact) = frame.constant(stage, constant);
                frame.write(stage, destination, value, fact);
                Step::Value(value)
            })
        }
        rest => register_local_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The local-slot arm of `register_step_of`, and its catch-all.
#[inline(always)]
fn register_local_step_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[inline(always)]
fn register_effect_step_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
#[inline(always)]
fn register_safepoint_step_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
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
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::GuardIdentity { .. } | Operation::GuardRealm { .. } |
        Operation::GuardDeclared { .. } | Operation::GuardPrototype { .. } |
        Operation::GuardShape { .. } | Operation::GuardStores { .. } |
        Operation::BackEdge { .. } | Operation::IndexSetHelper { .. } |
        Operation::LoadName { .. } | Operation::Void { .. } | Operation::Unary { .. } |
        Operation::PropertyKey { .. } | Operation::Equality { .. } | Operation::Binary { .. } |
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
        Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
        Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
        Operation::Protocol { .. } | Operation::ForInNext { .. } |
        Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
        Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
        Operation::StringCaseIndex { .. } | Operation::Suspend { .. } | Operation::Nop { .. } |
        Operation::GetField { .. } | Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
        Operation::CompareJump { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => excluded_arm!(KIND, RegisterKinds_, Step::Unresolved),
    }
}
