//! The operations the operator rows route to no callout of their own: every `Operation` variant but `Void`,
//! `Equality`, `CompareJump`, `Unary` and `Binary`, which `operator_step_of` names. Written once.

/// Every `Operation` variant the operator rows leave to `unlisted`.
macro_rules! other_operator_rows {
    () => {
         Operation::AddSite { .. } | Operation::Allocate { .. } | Operation::ArgumentGet { .. } |
         Operation::ArgumentsLength { .. } | Operation::ArrayAppend { .. } | Operation::ArrayLength { .. } |
         Operation::BackEdge { .. } | Operation::BodyEntry { .. } | Operation::BranchTable { .. } |
         Operation::Call { .. } | Operation::CloneEnv { .. } | Operation::DefineElement { .. } |
         Operation::Delete { .. } | Operation::DirectArray { .. } | Operation::ElementRead { .. } |
         Operation::ElementReadOperand { .. } | Operation::ElementWrite { .. } |
         Operation::EnumeratedGet { .. } | Operation::FieldAdd { .. } | Operation::FieldGetHost { .. } |
         Operation::FieldStoreMiss { .. } | Operation::ForInNext { .. } | Operation::GetField { .. } |
         Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
         Operation::GlobalTypeof { .. } | Operation::GlobalWrite { .. } | Operation::GuardDeclared { .. } |
         Operation::GuardIdentity { .. } | Operation::GuardPrototype { .. } | Operation::GuardRealm { .. } |
         Operation::GuardShape { .. } | Operation::GuardStores { .. } | Operation::IncDecLocal { .. } |
         Operation::IndexGetHost { .. } | Operation::IndexSetHelper { .. } | Operation::IndexWrite { .. } |
         Operation::InitializeLocal { .. } | Operation::InstanceOf { .. } |
         Operation::IteratorCleanupPop { .. } | Operation::IteratorCleanupPush { .. } | Operation::Jump { .. } |
         Operation::JumpIf { .. } | Operation::LoadCallee { .. } | Operation::LoadCapture { .. } |
         Operation::LoadConst { .. } | Operation::LoadEnvLocal { .. } | Operation::LoadLocalChecked { .. } |
         Operation::LoadLocalPlain { .. } | Operation::LoadName { .. } | Operation::LoadThis { .. } |
         Operation::LogicalNot { .. } | Operation::Move { .. } | Operation::NamingSite { .. } |
         Operation::Nop { .. } | Operation::Number { .. } | Operation::Prologue { .. } |
         Operation::PropertyKey { .. } | Operation::Protocol { .. } | Operation::RequireIteratorResult { .. } |
         Operation::RequireObjectCoercible { .. } | Operation::Return { .. } | Operation::Safepoint { .. } |
         Operation::SetField { .. } | Operation::SetFunctionName { .. } | Operation::SpreadCall { .. } |
         Operation::StoreCapture { .. } | Operation::StoreEnvLocal { .. } | Operation::StoreField { .. } |
         Operation::StoreLocalChecked { .. } | Operation::StoreLocalPlain { .. } |
         Operation::StringCaseIndex { .. } | Operation::SuperCall { .. } |
         Operation::SuperConstArrayObject2 { .. } | Operation::Suspend { .. } | Operation::Throw { .. } |
         Operation::TypedLength { .. } | Operation::TypeofIndex { .. } | Operation::TypeofString { .. } |
         Operation::TypeofTest { .. } | Operation::WasmAccess { .. } | Operation::WasmFloat { .. } |
         Operation::WasmInt { .. } | Operation::WasmJump { .. } | Operation::WasmState { .. } |
         Operation::WasmVector { .. }
    };
}

pub(super) use other_operator_rows;
