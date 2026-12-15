//! The rows and effects the abstract solve's scans name by their complement, each written once: the operations
//! that end a dead-zone scan (`blocking_rows!`, every row but the moves `overwritten_open` passes over), and the
//! effects no callee, count or argument rule names (`plain_effects!`).

/// Every `Operation` variant but `Move` and `LoadConst`, which a dead-zone scan passes over.
macro_rules! blocking_rows {
    () => {
         Operation::AddSite { .. } | Operation::Allocate { .. } | Operation::ArgumentGet { .. } |
         Operation::ArgumentsLength { .. } | Operation::ArrayAppend { .. } | Operation::ArrayLength { .. } |
         Operation::BackEdge { .. } | Operation::Binary { .. } | Operation::BodyEntry { .. } |
         Operation::BranchTable { .. } | Operation::Call { .. } | Operation::CloneEnv { .. } |
         Operation::CompareJump { .. } | Operation::DefineElement { .. } | Operation::Delete { .. } |
         Operation::DirectArray { .. } | Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
         Operation::ElementWrite { .. } | Operation::EnumeratedGet { .. } | Operation::Equality { .. } |
         Operation::FieldAdd { .. } | Operation::FieldGetHost { .. } | Operation::FieldStoreMiss { .. } |
         Operation::ForInNext { .. } | Operation::GetField { .. } | Operation::GlobalLexicalLoad { .. } |
         Operation::GlobalLexicalStore { .. } | Operation::GlobalTypeof { .. } | Operation::GlobalWrite { .. } |
         Operation::GuardDeclared { .. } | Operation::GuardIdentity { .. } | Operation::GuardPrototype { .. } |
         Operation::GuardRealm { .. } | Operation::GuardShape { .. } | Operation::GuardStores { .. } |
         Operation::IncDecLocal { .. } | Operation::IndexGetHost { .. } | Operation::IndexSetHelper { .. } |
         Operation::IndexWrite { .. } | Operation::InitializeLocal { .. } | Operation::InstanceOf { .. } |
         Operation::IteratorCleanupPop { .. } | Operation::IteratorCleanupPush { .. } | Operation::Jump { .. } |
         Operation::JumpIf { .. } | Operation::LoadCallee { .. } | Operation::LoadCapture { .. } |
         Operation::LoadEnvLocal { .. } | Operation::LoadLocalChecked { .. } |
         Operation::LoadLocalPlain { .. } | Operation::LoadName { .. } | Operation::LoadThis { .. } |
         Operation::LogicalNot { .. } | Operation::NamingSite { .. } | Operation::Nop { .. } |
         Operation::Number { .. } | Operation::Prologue { .. } | Operation::PropertyKey { .. } |
         Operation::Protocol { .. } | Operation::RequireIteratorResult { .. } |
         Operation::RequireObjectCoercible { .. } | Operation::Return { .. } | Operation::Safepoint { .. } |
         Operation::SetField { .. } | Operation::SetFunctionName { .. } | Operation::SpreadCall { .. } |
         Operation::StoreCapture { .. } | Operation::StoreEnvLocal { .. } | Operation::StoreField { .. } |
         Operation::StoreLocalChecked { .. } | Operation::StoreLocalPlain { .. } |
         Operation::StringCaseIndex { .. } | Operation::SuperCall { .. } |
         Operation::SuperConstArrayObject2 { .. } | Operation::Suspend { .. } | Operation::Throw { .. } |
         Operation::TypedLength { .. } | Operation::TypeofIndex { .. } | Operation::TypeofString { .. } |
         Operation::TypeofTest { .. } | Operation::Unary { .. } | Operation::Void { .. } |
         Operation::WasmAccess { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
         Operation::WasmJump { .. } | Operation::WasmState { .. } | Operation::WasmVector { .. }
    };
}

/// The `Effect` variants that no callee, count or argument rule names by their own arm.
macro_rules! plain_effects {
    () => {
         Effect::Abrupt { .. } | Effect::Branch { .. } | Effect::Call { .. } | Effect::Clock { .. } |
         Effect::Concatenate { .. } | Effect::EmptyRecord { .. } | Effect::Environment { .. } |
         Effect::Field { .. } | Effect::Input { .. } | Effect::Line { .. } | Effect::Math { .. } |
         Effect::Open { .. } | Effect::TextNumber { .. } | Effect::TimeRecord { .. } |
         Effect::TimeValue { .. } | Effect::FreshView { .. } | Effect::LocalBytes { .. } |
         Effect::LocalElement { .. } | Effect::SuperCall { .. } | Effect::Super { .. } |
         Effect::SuperError { .. } | Effect::Allocated { .. } | Effect::Element { .. }
    };
}

pub(super) use blocking_rows;
pub(super) use plain_effects;
