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
        } => admitted_arm!(
            KIND,
            &[super::op_kind::MOVE],
            Step::Value(frame.move_register(stage, destination, source))
        ),
        Operation::LoadConst {
            destination,
            constant,
        } => {
            admitted_arm!(KIND, &[super::op_kind::LOAD_CONST], {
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
        | Operation::InitializeLocal { .. }) => admitted_arm!(
            KIND,
            LOCAL_KINDS,
            local_step_of::<KIND, _, _>(stage, frame, local)
        ),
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
        } => admitted_arm!(
            KIND,
            &[super::op_kind::LOGICAL_NOT],
            logical_not(stage, frame, destination, source, truth)
        ),
        Operation::Nop => {
            admitted_arm!(KIND, &[super::op_kind::NOP], Step::Value(stage.constant(0)))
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
        Operation::Safepoint { proof } => admitted_arm!(
            KIND,
            &[super::op_kind::SAFEPOINT],
            match frame.safepoint(stage, proof) {
                Some(()) => Step::Value(stage.constant(0)),
                None => Step::Unresolved,
            }
        ),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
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
        Operation::BodyEntry { .. } => excluded_arm!(KIND, REGISTER_KINDS, Step::Unresolved),
    }
}
