//! The staged heap operations: literal allocation, the host helpers and the dense element
//! write, each over the frame's proof.

use super::*;

#[path = "heap/arrays.rs"]
mod arrays;
#[path = "heap/sites.rs"]
mod sites;

use arrays::array_step_of;
use sites::site_step_of;

/// The heap operations: literal allocation, the host helpers and element access. A frame with
/// no heap for the operation leaves it `Unresolved` for its host path.
#[inline(always)]
pub(super) fn heap_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        allocate @ Operation::Allocate { .. } => {
            allocation_step_of::<KIND, _, _>(stage, frame, allocate)
        }
        define @ Operation::DefineElement { .. } => {
            if const { op_kind::admits(KIND, &[op_kind::DEFINE_ELEMENT]) } {
                element_define_step_of::<KIND, _, _>(stage, frame, define)
            } else {
                unreachable!()
            }
        }
        helper @ (Operation::IndexSetHelper { .. } | Operation::FieldStoreMiss { .. }) => {
            helper_step_of::<KIND, _, _>(stage, frame, helper)
        }
        site @ (Operation::AddSite { .. }
        | Operation::NamingSite { .. }
        | Operation::InstanceOf { .. }) => site_step_of::<KIND, _, _>(stage, frame, site),
        array @ (Operation::DirectArray { .. }
        | Operation::ArrayLength { .. }
        | Operation::TypedLength { .. }
        | Operation::ArrayAppend { .. }) => array_step_of::<KIND, _, _>(stage, frame, array),
        index => index_routed_step_of::<KIND, _, _>(stage, frame, index),
    }
}

/// `heap_step_of` for any operation.
#[inline(always)]
pub(super) fn heap_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    heap_step_of::<{ op_kind::ANY }, S, F>(stage, frame, operation)
}

/// The step of an operation whose frame answer defined `word`; a declined answer leaves the row.
#[inline(always)]
fn defined_step<W, C>(word: W, done: Option<()>) -> Step<W, C> {
    match done {
        Some(()) => Step::Value(word),
        None => Step::Unresolved,
    }
}

/// The dense element write's route: the operations no other family takes.
#[inline(always)]
fn index_routed_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    if const {
        op_kind::outside(
            KIND,
            &[
                op_kind::ALLOCATE,
                op_kind::DEFINE_ELEMENT,
                op_kind::INDEX_SET_HELPER,
                op_kind::FIELD_STORE_MISS,
                op_kind::ADD_SITE,
                op_kind::NAMING_SITE,
                op_kind::INSTANCE_OF,
                op_kind::DIRECT_ARRAY,
                op_kind::ARRAY_LENGTH,
                op_kind::TYPED_LENGTH,
                op_kind::ARRAY_APPEND,
            ],
        )
    } {
        index_step_of::<KIND, _, _>(stage, frame, operation)
    } else {
        unreachable!()
    }
}

/// An allocation row over a frame's heap.
#[inline(always)]
fn allocation_step_of<const KIND: u16, S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let value = match operation {
        Operation::Allocate {
            destination,
            allocation,
            proof,
        } => {
            if const { op_kind::admits(KIND, &[op_kind::ALLOCATE]) } {
                stage.allocate(AllocKind::Record);
                frame.allocate_value(stage, destination, allocation, proof)
            } else {
                unreachable!()
            }
        }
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
        Operation::ArrayAppend { .. } | Operation::SuperConstArrayObject2 { .. } |
        Operation::DefineElement { .. } | Operation::Safepoint { .. } |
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
        Operation::BodyEntry { .. } => {
            if const { op_kind::outside(KIND, &[op_kind::ALLOCATE]) } {
                None
            } else {
                unreachable!()
            }
        }
    };
    match value {
        Some(value) => Step::Value(value),
        None => Step::Unresolved,
    }
}

/// `allocation_step_of` for any operation.
#[inline(always)]
pub(super) fn allocation_step<S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    allocation_step_of::<{ op_kind::ANY }, S, F>(stage, frame, operation)
}

/// An array literal's element definition over a frame's definer (`AllocationFrame::define_element`).
#[inline(always)]
fn element_define_step_of<const KIND: u16, S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::DefineElement {
        array,
        index,
        value,
    } = operation
    else {
        return Step::Unresolved;
    };
    let array = frame.tagged(stage, array);
    let value = frame.tagged(stage, value);
    defined_step(value, frame.define_element(stage, array, index, value))
}

/// `element_define_step_of` for any operation.
#[inline(always)]
pub(super) fn element_define_step<S: Stage, F: AllocationFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    element_define_step_of::<{ op_kind::ANY }, S, F>(stage, frame, operation)
}

/// A host helper callout (the element store's helper) over the frame's proof.
#[inline(always)]
fn helper_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        store @ Operation::IndexSetHelper { .. } => {
            index_set_helper_step_of::<KIND, _, _>(stage, frame, store)
        }
        store @ Operation::FieldStoreMiss { .. } => {
            field_store_miss_step_of::<KIND, _, _>(stage, frame, store)
        }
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
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } | Operation::LoadName { .. } |
        Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
        Operation::Equality { .. } | Operation::Binary { .. } | Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } | Operation::CloneEnv { .. } |
        Operation::GlobalTypeof { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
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
        Operation::BodyEntry { .. } => unreachable!(),
    }
}

/// The element store's index-set helper: the stored value is the word it defines.
#[inline(always)]
fn index_set_helper_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::IndexSetHelper {
        base,
        key,
        value,
        proof,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::INDEX_SET_HELPER]) } {
        stage.call(CallKind::Helper);
        defined_step(
            value,
            frame.index_set_helper(stage, base, key, value, proof),
        )
    } else {
        unreachable!()
    }
}

/// A field store that missed its shape: the stored value is the word it defines.
#[inline(always)]
fn field_store_miss_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let Operation::FieldStoreMiss {
        object,
        atom,
        site,
        value,
        proof,
    } = operation
    else {
        unreachable!()
    };
    if const { op_kind::admits(KIND, &[op_kind::FIELD_STORE_MISS]) } {
        stage.call(CallKind::Helper);
        defined_step(
            value,
            frame.field_store_miss(stage, object, atom, site, value, proof),
        )
    } else {
        unreachable!()
    }
}

/// A dense element write over a frame's view proof.
#[inline(always)]
fn index_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::IndexWrite {
            index,
            value,
            proof,
        } => {
            if const { op_kind::admits(KIND, &[op_kind::INDEX_WRITE]) } {
                defined_step(value, frame.index_write(stage, index, value, proof))
            } else {
                unreachable!()
            }
        }
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::AddSite { .. } | Operation::NamingSite { .. } | Operation::InstanceOf { .. } |
        Operation::DirectArray { .. } | Operation::ArrayLength { .. } |
        Operation::TypedLength { .. } | Operation::ArrayAppend { .. } |
        Operation::Allocate { .. } | Operation::SuperConstArrayObject2 { .. } |
        Operation::DefineElement { .. } | Operation::Safepoint { .. } |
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
        Operation::BodyEntry { .. } => {
            if const { op_kind::outside(KIND, &[op_kind::INDEX_WRITE]) } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}
