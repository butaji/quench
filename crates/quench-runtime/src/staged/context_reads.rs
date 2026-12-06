//! What a row reads of its activation's context (`ContextRead`): the receiver, the captures, a
//! named field's site, or nothing. A tier that runs a body without an activation (a compiled
//! lane's leaf) admits a row by what it reads, from its decode, not from a list of opcodes.

use super::{NumberOperation, Operation};

/// What a decoded row reads of its activation's context.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContextRead {
    /// Registers and constants only: a move, a jump, a return, an increment or a nop.
    Nothing,
    /// The receiver (`this`).
    Receiver,
    /// The closure's captures.
    Captures,
    /// A named field's store site, whose miss may run a setter.
    FieldStore,
    /// A named field's read site, whose miss may run a getter.
    FieldRead,
}

impl<W, P> Operation<W, P> {
    /// What the row reads of its activation's context; `None` for a row that reads more (frame
    /// state, a name, a call) or whose context the decode does not settle.
    pub fn context_reads(&self) -> Option<ContextRead> {
        Some(match self {
            Self::Move { .. }
            | Self::Jump
            | Self::JumpIf { .. }
            | Self::Return { .. }
            | Self::Nop
            | Self::Number(NumberOperation::IncDec { .. })
            | Self::IncDecLocal { .. } => ContextRead::Nothing,
            Self::LoadThis { .. } => ContextRead::Receiver,
            Self::LoadCapture { .. } | Self::StoreCapture { .. } => ContextRead::Captures,
            Self::SetField { .. } => ContextRead::FieldStore,
            Self::GetField { .. } => ContextRead::FieldRead,
            _ => return None,
        })
    }
}
