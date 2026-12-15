//! The tier guards and the taken back edge of `step`: each proves a fact where it holds, and leaves
//! the row at its miss edge where it does not.
use crate::staged::op_kind::KindGroup;
use super::*;

/// `BackEdge` under `proof`: polls the interrupt flag, then counts the taken edge, run as its step. The
/// b-jit's jump stencils and the interpreter's loop edges (`dispatch_fast::loop_edge_step`) run it.
#[inline(always)]
pub fn step_back_edge_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    super::dispatch::step_of::<KIND, _, _>(stage, frame, Operation::BackEdge { proof })
}

/// A tier guard, or a taken back edge's poll and count (`step`): `Step::Value` where the proof holds,
/// `Step::Unresolved` where the row leaves.
#[inline(always)]
pub(super) fn guard_step_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    match guard_held_of::<KIND, S, F>(stage, frame, operation, miss) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// The identity and liveness guards, then the rest of `guard_step_of`'s guards.
#[inline(always)]
fn guard_held_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardIdentity { source, expected } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardIdentity_,
            super::guard::identity(stage, source, expected, miss)
        ),
        Operation::GuardLive => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardLive_,
            super::guard::live(stage, frame, miss)
        ),
        rest => guard_realm_held_of::<KIND, S, F>(stage, frame, rest, miss),
    }
}

/// The realm and declaration guards of `guard_step_of`.
#[inline(always)]
fn guard_realm_held_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardRealm { expected } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardRealm_,
            super::guard::realm(stage, frame, expected, miss)
        ),
        Operation::GuardDeclared { source, mask } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardDeclared_,
            super::guard::declared(stage, source, mask, miss)
        ),
        rest => guard_shape_held_of::<KIND, S, F>(stage, frame, rest, miss),
    }
}

/// The prototype and shape guards of `guard_step_of`.
#[inline(always)]
fn guard_shape_held_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardPrototype {
            source,
            shape,
            link,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardPrototype_,
            super::guard::prototype(stage, source, (shape, link), miss).map(drop)
        ),
        Operation::GuardShape {
            source,
            shape,
            form,
        } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardShape_,
            super::guard::shape(stage, source, (shape, form), miss).map(drop)
        ),
        rest => guard_stores_held_of::<KIND, S, F>(stage, frame, rest, miss),
    }
}

/// The store-set guard and the back edge of `guard_step_of`; any other operation is unresolved.
#[inline(always)]
fn guard_stores_held_of<KIND: KindGroup, S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
    miss: S::Miss,
) -> Option<()> {
    match operation {
        Operation::GuardStores { specialized } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::GuardStores_,
            super::guard::stores(stage, specialized, miss)
        ),
        Operation::BackEdge { proof } => admitted_arm!(
            KIND,
            super::op_kind::kind_types::BackEdge_,
            super::guard::back_edge(stage, frame, proof)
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
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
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
        Operation::BodyEntry { .. } => excluded_arm!(
            KIND,
            GUARD_KINDS,
            unreachable!("`guard_step` sends only guards and back edges")
        ),
    }
}
