//! The operations no call or return row names: every `Operation` variant but `Return`, which `Operation::admitted`
//! answers by its own arm. Written once, so the call rows and the complement cannot disagree.

/// Every `Operation` variant but `Return`.
macro_rules! non_return_rows {
    () => {
         Operation::AddSite { .. } | Operation::Allocate { .. } | Operation::ArgumentGet { .. } |
         Operation::ArgumentsLength { .. } | Operation::ArrayAppend { .. } | Operation::ArrayLength { .. } |
         Operation::BackEdge { .. } | Operation::Binary { .. } | Operation::BodyEntry { .. } |
         Operation::BranchTable { .. } | Operation::Call { .. } | Operation::CloneEnv { .. } |
         Operation::CompareJump { .. } | Operation::CountedLoop { .. } | Operation::DefineElement { .. } |
         Operation::Delete { .. } |
         Operation::DirectArray { .. } | Operation::ElementRead { .. } | Operation::ElementReadOperand { .. } |
         Operation::ElementWrite { .. } | Operation::EnumeratedGet { .. } | Operation::Equality { .. } |
         Operation::FieldAdd { .. } | Operation::FieldGetHost { .. } | Operation::FieldStoreMiss { .. } |
         Operation::ForInNext { .. } | Operation::GetField { .. } | Operation::GlobalLexicalLoad { .. } |
         Operation::GlobalLexicalStore { .. } | Operation::GlobalTypeof { .. } | Operation::GlobalWrite { .. } |
         Operation::GuardDeclared { .. } | Operation::GuardIdentity { .. } | Operation::GuardPrototype { .. } |
         Operation::GuardRealm { .. } | Operation::GuardShape { .. } | Operation::GuardStores { .. } |
         Operation::IncDecLocal { .. } | Operation::IndexGetHost { .. } | Operation::IndexSetHelper { .. } |
         Operation::IndexWrite { .. } | Operation::InitializeLocal { .. } | Operation::InstanceOf { .. } |
         Operation::IteratorCleanupPop { .. } | Operation::IteratorCleanupPush { .. } | Operation::Jump { .. } | Operation::CountedLoop { .. } |
         Operation::JumpIf { .. } | Operation::LoadCallee { .. } | Operation::LoadCapture { .. } |
         Operation::LoadConst { .. } | Operation::LoadEnvLocal { .. } | Operation::LoadLocalChecked { .. } |
         Operation::LoadLocalPlain { .. } | Operation::LoadName { .. } | Operation::LoadThis { .. } |
         Operation::LogicalNot { .. } | Operation::Move { .. } | Operation::NamingSite { .. } |
         Operation::Nop { .. } | Operation::Number { .. } | Operation::Prologue { .. } |
         Operation::PropertyKey { .. } | Operation::Protocol { .. } | Operation::RequireIteratorResult { .. } |
         Operation::RequireObjectCoercible { .. } | Operation::Safepoint { .. } | Operation::SetField { .. } |
         Operation::SetFunctionName { .. } | Operation::SpreadCall { .. } | Operation::StoreCapture { .. } |
         Operation::StoreEnvLocal { .. } | Operation::StoreField { .. } | Operation::StoreLocalChecked { .. } |
         Operation::StoreLocalPlain { .. } | Operation::StringCaseIndex { .. } | Operation::SuperCall { .. } |
         Operation::SuperConstArrayObject2 { .. } | Operation::Suspend { .. } | Operation::Throw { .. } |
         Operation::TypedLength { .. } | Operation::TypeofIndex { .. } | Operation::TypeofString { .. } |
         Operation::TypeofTest { .. } | Operation::Unary { .. } | Operation::Void { .. } |
         Operation::WasmAccess { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
         Operation::WasmJump { .. } | Operation::WasmState { .. } | Operation::WasmVector { .. }
    };
}

use super::*;

impl<W, P> Operation<W, P> {
    /// Whether a tier of `facts` lowers the call or return this row is (`Invocation::admits`: a
    /// return's register is one the tier holds, and it completes by status); `None` for any other
    /// row.
    pub fn admitted(&self, facts: CallFacts) -> Option<bool> {
        match self {
            Self::Call(CallOperation::Site(site)) => Some(site.admits(facts)),
            Self::Return { source } => Some(facts.activates && facts.holds(*source)),
            non_return_rows!() => None,
        }
    }
}
