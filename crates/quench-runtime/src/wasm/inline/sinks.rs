//! Receivers of a body's operator stream, and why a stream halts early.

use super::*;

/// What receives a body's operators, in order.
pub(super) type Sink<'s, 'a> = dyn FnMut(Operator<'a>) -> Result<(), Diagnostic> + 's;

/// Why a stream ended early: its receiver needs no more operators, or reading failed.
pub(super) enum Halt {
    Enough,
    Failed(Diagnostic),
}

impl From<Diagnostic> for Halt {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Failed(diagnostic)
    }
}

/// A receiver inside the plan, which may stop its stream.
pub(super) type Receiver<'s, 'a> = dyn FnMut(Operator<'a>) -> Result<(), Halt> + 's;
