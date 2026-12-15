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
/// classified by `Operation::host_row`.
enum HostRow {
    /// A row no host step names.
    Inert,
    /// A global name's step and the register it defines (`GlobalName`).
    Global(GlobalName, Option<Register>),
    /// A step over the running activation's locals, with the register it defines.
    Local(LocalStep, Option<Register>),
    /// A call whose arguments the VM gathers, with the register it defines.
    Gathered(GatheredCall, Option<Register>),
    /// A protocol step: whether it names the activation, and the register it defines.
    Protocol(bool, Option<Register>),
    /// A binary operator the host answers, with the register it defines (none for a comparison jump).
    Binary(GeneralBinary, Option<Register>),
    /// A row that defines one register from its keys (a property key, a for-in step, an enumerated read, a `delete`).
    Keyed(Register),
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

    /// The host's step of a row it completes in place, with the register it defines.
    pub fn host_step(&self) -> Option<HostStep> {
        let (destination, names_activation) = match self.host_row() {
            HostRow::Inert => return None,
            HostRow::Local(step, destination) => (destination, step.names_activation()),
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
        self.global_row()
            .or_else(|| self.local_row())
            .or_else(|| self.call_row())
            .or_else(|| self.protocol_row())
            .or_else(|| self.binary_row())
            .or_else(|| self.keyed_row())
            .unwrap_or(HostRow::Inert)
    }

    /// The global-name rows: a write, and a script-top-level lexical binding's store.
    fn global_row(&self) -> Option<HostRow> {
        self.global_write_row().or_else(|| self.global_read_row())
    }

    /// The global-name rows that define no register: a write and a lexical binding's store.
    fn global_write_row(&self) -> Option<HostRow> {
        Some(match *self {
            Self::GlobalWrite { atom, site, initialize, .. } => HostRow::Global(GlobalName::Write { atom, site, initialize }, None),
            Self::GlobalLexicalStore { declaration, site, initialize, .. } => {
                HostRow::Global(GlobalName::LexicalStore { declaration, site, initialize }, None)
            }
            _ => return None,
        })
    }

    /// The global-name rows that define a register: a `typeof` and a lexical binding's load.
    fn global_read_row(&self) -> Option<HostRow> {
        Some(match *self {
            Self::GlobalTypeof { destination, atom, site } => HostRow::Global(GlobalName::Typeof { atom, site }, Some(destination)),
            Self::GlobalLexicalLoad { destination, declaration, site } => {
                HostRow::Global(GlobalName::LexicalLoad { declaration, site }, Some(destination))
            }
            _ => return None,
        })
    }

    /// The rows over the running activation's locals and its arguments object.
    fn local_row(&self) -> Option<HostRow> {
        Some(match *self {
            Self::LoadEnvLocal { destination, slot } => HostRow::Local(LocalStep::Load { slot }, Some(destination)),
            Self::StoreEnvLocal { slot, result, initialize, .. } => {
                HostRow::Local(LocalStep::Store { slot, initialize }, result)
            }
            Self::ArgumentsLength { destination, slot } => HostRow::Local(LocalStep::ArgumentsLength { slot }, Some(destination)),
            Self::ArgumentGet { destination, slot, .. } => HostRow::Local(LocalStep::Argument { slot }, Some(destination)),
            Self::CloneEnv { plan } => HostRow::Local(LocalStep::Clone { plan }, None),
            _ => return None,
        })
    }

    /// The calls whose arguments the VM gathers: a spread call and a `super(...)` construction.
    fn call_row(&self) -> Option<HostRow> {
        Some(match *self {
            Self::SpreadCall { destination, callee, receiver, arguments, passing } => {
                HostRow::Gathered(GatheredCall { callee, receiver: Some(receiver), arguments, passing }, Some(destination))
            }
            Self::SuperCall { destination, callee, arguments, passing } => {
                HostRow::Gathered(GatheredCall { callee, receiver: None, arguments, passing }, Some(destination))
            }
            _ => return None,
        })
    }

    /// The protocol step, which names the activation when its step does.
    fn protocol_row(&self) -> Option<HostRow> {
        match *self {
            Self::Protocol { step, destination, .. } => Some(HostRow::Protocol(step.names_activation(), destination)),
            _ => None,
        }
    }

    /// The binary operators the host answers: an equality, a general binary row, and a comparison
    /// jump over two registers, which defines none.
    fn binary_row(&self) -> Option<HostRow> {
        self.operator_row().or_else(|| self.compare_jump_row())
    }

    /// The equality and the general binary row, each defining its destination.
    fn operator_row(&self) -> Option<HostRow> {
        Some(match *self {
            Self::Equality { destination, left, right, strict, negated } => {
                let operator = equality_binary_operator(strict, negated);
                HostRow::Binary(GeneralBinary { operator, left, right }, Some(destination))
            }
            Self::Binary { destination, left, right, operator } => HostRow::Binary(GeneralBinary { operator, left, right }, Some(destination)),
            _ => return None,
        })
    }

    /// A comparison jump over two registers, which defines none; its operator names a host step only
    /// where the comparison has one.
    fn compare_jump_row(&self) -> Option<HostRow> {
        match *self {
            Self::CompareJump { comparison, left, right, .. } if left.register_index().is_some() && right.register_index().is_some() => {
                Some(comparison.operator().map_or(HostRow::Inert, |operator| HostRow::Binary(GeneralBinary { operator, left, right }, None)))
            }
            _ => None,
        }
    }

    /// The rows that define one register from its keys: a property key, a for-in step, an enumerated read, a `delete`.
    fn keyed_row(&self) -> Option<HostRow> {
        match *self {
            Self::PropertyKey { destination, .. }
            | Self::ForInNext { destination, .. }
            | Self::EnumeratedGet { destination, .. }
            | Self::Delete { destination, .. } => Some(HostRow::Keyed(destination)),
            _ => None,
        }
    }
}
