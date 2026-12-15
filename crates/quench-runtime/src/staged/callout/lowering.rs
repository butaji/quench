//! The lowering of a staged row to the host step it leaves where its words leave it, split along
//! the families the steps group by.

use super::*;
use crate::vm::operations::equality_binary_operator;

/// What the host completes in place of a row whose words leave part of it (`Vm::call_out_row`): the
/// register it defines, and whether its owner is the running activation (`LocalStep::names_activation`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostStep {
    pub destination: Option<Register>,
    pub names_activation: bool,
}

impl<W, P> Operation<W, P> {
    /// The host's step of a row it completes in place: a row that calls out, or one whose words
    /// leave the rest to a typed frame capability the host answers (`HostStepFrame::property_key`,
    /// `for_in_next`, `protocol`, `global_name`).
    /// The global-name step a row leaves to the host where its words leave it (`HostStepFrame::global_name`),
    /// with the register it defines: a write, a `typeof`, a script-top-level lexical binding's load or store.
    /// A name read's row decides by the frame's binding proof first, and takes no in-place host step.
    pub fn host_global_name(&self) -> Option<(GlobalName, Option<Register>)> {
        Some(match *self {
            Self::GlobalWrite {
                atom,
                site,
                initialize,
                ..
            } => (
                GlobalName::Write {
                    atom,
                    site,
                    initialize,
                },
                None,
            ),
            Self::GlobalLexicalStore {
                declaration,
                site,
                initialize,
                ..
            } => (
                GlobalName::LexicalStore {
                    declaration,
                    site,
                    initialize,
                },
                None,
            ),
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::PropertyKey { .. } |
            Self::Equality { .. } |
            Self::Binary { .. } |
            Self::LoadEnvLocal { .. } |
            Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } |
            Self::ArgumentGet { .. } |
            Self::CloneEnv { .. } |
            Self::GlobalTypeof { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalLexicalLoad { .. } |
            Self::Protocol { .. } |
            Self::ForInNext { .. } |
            Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::Delete { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::SpreadCall { .. } |
            Self::SuperCall { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => return self.host_global_read(),
        })
    }

    /// `host_global_name` of the reads: a `typeof`, and a script-top-level lexical binding's load.
    fn host_global_read(&self) -> Option<(GlobalName, Option<Register>)> {
        Some(match *self {
            Self::GlobalTypeof {
                destination,
                atom,
                site,
            } => (GlobalName::Typeof { atom, site }, Some(destination)),
            Self::GlobalLexicalLoad {
                destination,
                declaration,
                site,
            } => (
                GlobalName::LexicalLoad { declaration, site },
                Some(destination),
            ),
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::PropertyKey { .. } |
            Self::Equality { .. } |
            Self::Binary { .. } |
            Self::LoadEnvLocal { .. } |
            Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } |
            Self::ArgumentGet { .. } |
            Self::CloneEnv { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalWrite { .. } |
            Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } |
            Self::ForInNext { .. } |
            Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::Delete { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::SpreadCall { .. } |
            Self::SuperCall { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => return None,
        })
    }

    /// The step over the running activation's locals a row leaves to the host where its words leave it
    /// (`HostStepFrame::local_step`), with the register it takes and the register it defines.
    pub fn host_local_step(&self) -> Option<(LocalStep, Option<Register>, Option<Register>)> {
        Some(match *self {
            Self::LoadEnvLocal { destination, slot } => {
                (LocalStep::Load { slot }, None, Some(destination))
            }
            Self::StoreEnvLocal {
                source,
                slot,
                result,
                initialize,
            } => (LocalStep::Store { slot, initialize }, Some(source), result),
            Self::ArgumentsLength { destination, slot } => {
                (LocalStep::ArgumentsLength { slot }, None, Some(destination))
            }
            Self::ArgumentGet {
                destination,
                index,
                slot,
            } => (LocalStep::Argument { slot }, Some(index), Some(destination)),
            Self::CloneEnv { plan } => (LocalStep::Clone { plan }, None, None),
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::PropertyKey { .. } |
            Self::Equality { .. } |
            Self::Binary { .. } |
            Self::GlobalTypeof { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalWrite { .. } |
            Self::GlobalLexicalLoad { .. } |
            Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } |
            Self::ForInNext { .. } |
            Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::Delete { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::SpreadCall { .. } |
            Self::SuperCall { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => return None,
        })
    }

    pub fn host_step(&self) -> Option<HostStep> {
        if let Some((step, _, destination)) = self.host_local_step() {
            return Some(HostStep {
                destination,
                names_activation: step.names_activation(),
            });
        }
        if let Some((_, destination)) = self.gathered_call() {
            return Some(HostStep {
                destination,
                names_activation: false,
            });
        }
        if let Some((_, destination)) = self.host_global_name() {
            return Some(HostStep {
                destination,
                names_activation: true,
            });
        }
        if let Self::Protocol {
            step, destination, ..
        } = *self
        {
            return Some(HostStep {
                destination,
                names_activation: step.names_activation(),
            });
        }
        self.keyed_host_step()
    }

    /// `host_step` of the rows that define one register and touch no activation: a property key, a for-in step,
    /// an enumerated read, a `delete`, and the general binary operators.
    fn keyed_host_step(&self) -> Option<HostStep> {
        let destination = match *self {
            Self::PropertyKey { destination, .. }
            | Self::ForInNext { destination, .. }
            | Self::EnumeratedGet { destination, .. }
            | Self::Delete { destination, .. } => Some(destination),
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::Equality { .. } |
            Self::Binary { .. } |
            Self::LoadEnvLocal { .. } |
            Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } |
            Self::ArgumentGet { .. } |
            Self::CloneEnv { .. } |
            Self::GlobalTypeof { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalWrite { .. } |
            Self::GlobalLexicalLoad { .. } |
            Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::SpreadCall { .. } |
            Self::SuperCall { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => self.general_binary()?.1,
        };
        Some(HostStep {
            destination,
            names_activation: false,
        })
    }

    /// The VM's binary operator a row leaves to the host where its words leave it (`NumericFrame::general_binary`,
    /// `general_decision`), with the register it defines: an equality, a general `Binary`, and a comparison jump's
    /// decision of two registers, which defines none.
    pub fn general_binary(&self) -> Option<(GeneralBinary, Option<Register>)> {
        Some(match *self {
            Self::Equality {
                destination,
                left,
                right,
                strict,
                negated,
            } => {
                let operator = equality_binary_operator(strict, negated);
                (GeneralBinary { operator, left, right }, Some(destination))
            }
            Self::Binary {
                destination,
                left,
                right,
                operator,
            } => (GeneralBinary { operator, left, right }, Some(destination)),
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::PropertyKey { .. } |
            Self::LoadEnvLocal { .. } |
            Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } |
            Self::ArgumentGet { .. } |
            Self::CloneEnv { .. } |
            Self::GlobalTypeof { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalWrite { .. } |
            Self::GlobalLexicalLoad { .. } |
            Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } |
            Self::ForInNext { .. } |
            Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::Delete { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::SpreadCall { .. } |
            Self::SuperCall { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => return self.jump_decision(),
        })
    }

    /// `general_binary` of a comparison jump: its decision of two registers, which defines no register.
    fn jump_decision(&self) -> Option<(GeneralBinary, Option<Register>)> {
        match *self {
            Self::CompareJump {
                comparison,
                left,
                right,
                ..
            } if left.register_index().is_some() && right.register_index().is_some() => {
                Some((GeneralBinary { operator: comparison.operator()?, left, right }, None))
            }
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::PropertyKey { .. } |
            Self::Equality { .. } |
            Self::Binary { .. } |
            Self::LoadEnvLocal { .. } |
            Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } |
            Self::ArgumentGet { .. } |
            Self::CloneEnv { .. } |
            Self::GlobalTypeof { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalWrite { .. } |
            Self::GlobalLexicalLoad { .. } |
            Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } |
            Self::ForInNext { .. } |
            Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::Delete { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::SpreadCall { .. } |
            Self::SuperCall { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => None,
        }
    }

    /// The call a row leaves to the host whose arguments the VM gathers (`HostStepFrame::gathered_call`),
    /// and the register it defines: a spread call, a `super(...)` construction.
    pub fn gathered_call(&self) -> Option<(GatheredCall, Option<Register>)> {
        Some(match *self {
            Self::SpreadCall {
                destination,
                callee,
                receiver,
                arguments,
                passing,
            } => (
                GatheredCall {
                    callee,
                    receiver: Some(receiver),
                    arguments,
                    passing,
                },
                Some(destination),
            ),
            Self::SuperCall {
                destination,
                callee,
                arguments,
                passing,
            } => (
                GatheredCall {
                    callee,
                    receiver: None,
                    arguments,
                    passing,
                },
                Some(destination),
            ),
            Self::Move { .. } |
            Self::LoadConst { .. } |
            Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } |
            Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } |
            Self::InitializeLocal { .. } |
            Self::Jump { .. } |
            Self::JumpIf { .. } |
            Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::Number { .. } |
            Self::RequireObjectCoercible { .. } |
            Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } |
            Self::TypeofIndex { .. } |
            Self::TypeofTest { .. } |
            Self::TypeofString { .. } |
            Self::IndexWrite { .. } |
            Self::AddSite { .. } |
            Self::NamingSite { .. } |
            Self::InstanceOf { .. } |
            Self::DirectArray { .. } |
            Self::ArrayLength { .. } |
            Self::TypedLength { .. } |
            Self::ArrayAppend { .. } |
            Self::Allocate { .. } |
            Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } |
            Self::Safepoint { .. } |
            Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } |
            Self::GuardDeclared { .. } |
            Self::GuardPrototype { .. } |
            Self::GuardShape { .. } |
            Self::GuardStores { .. } |
            Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } |
            Self::LoadName { .. } |
            Self::Void { .. } |
            Self::Unary { .. } |
            Self::PropertyKey { .. } |
            Self::Equality { .. } |
            Self::Binary { .. } |
            Self::LoadEnvLocal { .. } |
            Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } |
            Self::ArgumentGet { .. } |
            Self::CloneEnv { .. } |
            Self::GlobalTypeof { .. } |
            Self::SetFunctionName { .. } |
            Self::GlobalWrite { .. } |
            Self::GlobalLexicalLoad { .. } |
            Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } |
            Self::ForInNext { .. } |
            Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } |
            Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } |
            Self::StringCaseIndex { .. } |
            Self::Suspend { .. } |
            Self::Nop { .. } |
            Self::GetField { .. } |
            Self::SetField { .. } |
            Self::StoreField { .. } |
            Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } |
            Self::Delete { .. } |
            Self::IndexGetHost { .. } |
            Self::Call { .. } |
            Self::Return { .. } |
            Self::Throw { .. } |
            Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } |
            Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } |
            Self::LoadCapture { .. } |
            Self::StoreCapture { .. } |
            Self::CompareJump { .. } |
            Self::WasmFloat { .. } |
            Self::WasmInt { .. } |
            Self::WasmJump { .. } |
            Self::BranchTable { .. } |
            Self::WasmState { .. } |
            Self::WasmAccess { .. } |
            Self::WasmVector { .. } |
            Self::Prologue { .. } |
            Self::BodyEntry { .. } => return None,
        })
    }
}
