//! The lowering of a staged row to the host step it leaves where its words leave it. One classification
//! (`Operation::lowering`) names every row that leaves a step, and each host-step query is a projection of it,
//! so a row's family is decided once.

use super::*;
use crate::vm::operations::equality_binary_operator;

/// What the host completes in place of a row whose words leave part of it (`Vm::call_out_row`): the
/// register it defines, and whether its owner is the running activation (`LocalStep::names_activation`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostStep {
    pub destination: Option<Register>,
    pub names_activation: bool,
}

/// The host-step family of a row, with the payload each query reads. Every variant of `Operation` is
/// classified by `Operation::lowering`; the rows it leaves inert are named once, in `inert_rows!`.
enum HostRow {
    /// A row no host step names.
    Inert,
    /// A global name's step and the register it defines (`GlobalName`).
    Global(GlobalName, Option<Register>),
    /// A step over the running activation's locals, with the register it takes and the register it defines.
    Local(LocalStep, Option<Register>, Option<Register>),
    /// A call whose arguments the VM gathers, with the register it defines.
    Gathered(GatheredCall, Option<Register>),
    /// A protocol step: whether it names the activation, and the register it defines.
    Protocol(bool, Option<Register>),
    /// A binary operator the host answers, with the register it defines (none for a comparison jump).
    Binary(GeneralBinary, Option<Register>),
    /// A row that defines one register from its keys (a property key, a for-in step, an enumerated read, a `delete`).
    Keyed(Register),
}

/// Every `Operation` variant that no host step names: the rows `Operation::lowering` classifies as `Inert`.
macro_rules! inert_rows {
    () => {
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
        Operation::InitializeLocal { .. } | Operation::Jump { .. } | Operation::CountedLoop { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
        Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
        Operation::AddSite { .. } | Operation::NamingSite { .. } | Operation::InstanceOf { .. } |
        Operation::DirectArray { .. } | Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } | Operation::SuperConstArrayObject2 { .. } |
        Operation::DefineElement { .. } | Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } | Operation::GuardPrototype { .. } |
        Operation::GuardShape { .. } | Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::LoadName { .. } | Operation::Void { .. } | Operation::Unary { .. } |
        Operation::SetFunctionName { .. } | Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
        Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::IndexGetHost { .. } |
        Operation::Call { .. } | Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
        Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } | Operation::ElementWrite { .. } |
        Operation::LoadCapture { .. } | Operation::StoreCapture { .. } | Operation::WasmFloat { .. } |
        Operation::WasmInt { .. } | Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. }
    };
}

impl<W, P> Operation<W, P> {
    /// The global-name step a row leaves to the host where its words leave it (`HostStepFrame::global_name`),
    /// with the register it defines: a write, a `typeof`, a script-top-level lexical binding's load or store.
    /// A name read's row decides by the frame's binding proof first, and takes no in-place host step.
    pub fn host_global_name(&self) -> Option<(GlobalName, Option<Register>)> {
        match self.host_row() {
            HostRow::Global(name, destination) => Some((name, destination)),
            _ => None,
        }
    }

    /// The step over the running activation's locals a row leaves to the host where its words leave it
    /// (`HostStepFrame::local_step`), with the register it takes and the register it defines.
    pub fn host_local_step(&self) -> Option<(LocalStep, Option<Register>, Option<Register>)> {
        match self.host_row() {
            HostRow::Local(step, take, define) => Some((step, take, define)),
            _ => None,
        }
    }

    /// The host's step of a row it completes in place, with the register it defines.
    pub fn host_step(&self) -> Option<HostStep> {
        let (destination, names_activation) = match self.host_row() {
            HostRow::Inert => return None,
            HostRow::Local(step, _, destination) => (destination, step.names_activation()),
            HostRow::Gathered(_, destination) => (destination, false),
            HostRow::Global(_, destination) => (destination, true),
            HostRow::Protocol(names_activation, destination) => (destination, names_activation),
            HostRow::Binary(_, destination) => (destination, false),
            HostRow::Keyed(destination) => (Some(destination), false),
        };
        Some(HostStep { destination, names_activation })
    }

    /// The VM's binary operator a row leaves to the host where its words leave it (`NumericFrame::general_binary`,
    /// `general_decision`), with the register it defines: an equality, a general `Binary`, and a comparison jump's
    /// decision of two registers, which defines none.
    pub fn general_binary(&self) -> Option<(GeneralBinary, Option<Register>)> {
        match self.host_row() {
            HostRow::Binary(binary, destination) => Some((binary, destination)),
            _ => None,
        }
    }

    /// The call a row leaves to the host whose arguments the VM gathers (`HostStepFrame::gathered_call`),
    /// and the register it defines: a spread call, a `super(...)` construction.
    pub fn gathered_call(&self) -> Option<(GatheredCall, Option<Register>)> {
        match self.host_row() {
            HostRow::Gathered(call, destination) => Some((call, destination)),
            _ => None,
        }
    }

    /// The host-step family of the row: the single classification every host-step query projects.
    fn host_row(&self) -> HostRow {
        match *self {
            Self::GlobalWrite { atom, site, initialize, .. } => HostRow::Global(GlobalName::Write { atom, site, initialize }, None),
            Self::GlobalLexicalStore { declaration, site, initialize, .. } => {
                HostRow::Global(GlobalName::LexicalStore { declaration, site, initialize }, None)
            }
            Self::GlobalTypeof { destination, atom, site } => HostRow::Global(GlobalName::Typeof { atom, site }, Some(destination)),
            Self::GlobalLexicalLoad { destination, declaration, site } => {
                HostRow::Global(GlobalName::LexicalLoad { declaration, site }, Some(destination))
            }
            Self::LoadEnvLocal { destination, slot } => HostRow::Local(LocalStep::Load { slot }, None, Some(destination)),
            Self::StoreEnvLocal { source, slot, result, initialize } => {
                HostRow::Local(LocalStep::Store { slot, initialize }, Some(source), result)
            }
            Self::ArgumentsLength { destination, slot } => HostRow::Local(LocalStep::ArgumentsLength { slot }, None, Some(destination)),
            Self::ArgumentGet { destination, index, slot } => HostRow::Local(LocalStep::Argument { slot }, Some(index), Some(destination)),
            Self::CloneEnv { plan } => HostRow::Local(LocalStep::Clone { plan }, None, None),
            Self::SpreadCall { destination, callee, receiver, arguments, passing } => {
                HostRow::Gathered(GatheredCall { callee, receiver: Some(receiver), arguments, passing }, Some(destination))
            }
            Self::SuperCall { destination, callee, arguments, passing } => {
                HostRow::Gathered(GatheredCall { callee, receiver: None, arguments, passing }, Some(destination))
            }
            Self::Protocol { step, destination, .. } => HostRow::Protocol(step.names_activation(), destination),
            Self::Equality { destination, left, right, strict, negated } => {
                let operator = equality_binary_operator(strict, negated);
                HostRow::Binary(GeneralBinary { operator, left, right }, Some(destination))
            }
            Self::Binary { destination, left, right, operator } => HostRow::Binary(GeneralBinary { operator, left, right }, Some(destination)),
            Self::CompareJump { comparison, left, right, .. } if left.register_index().is_some() && right.register_index().is_some() => {
                comparison.operator().map_or(HostRow::Inert, |operator| HostRow::Binary(GeneralBinary { operator, left, right }, None))
            }
            Self::CountedLoop { .. } | Self::CompareJump { .. } => HostRow::Inert,
            Self::PropertyKey { destination, .. }
            | Self::ForInNext { destination, .. }
            | Self::EnumeratedGet { destination, .. }
            | Self::Delete { destination, .. } => HostRow::Keyed(destination),
            inert_rows!() => HostRow::Inert,
        }
    }
}
