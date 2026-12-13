//! Rows: one staged step of the interpreter, named by its opcode and the const parameters its instance is chosen
//! by. The row's body is the staged step itself (written once, generic over the stage); this crate names it and
//! reads its cost and effects from the one table.

use crate::{Cost, Effects};

/// One staged row with its const parameters: the leaf of every combinator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RowRef {
    /// The opcode whose staged step the row runs.
    pub op: u16,
    /// The instance's form (operand kinds, accumulator, comparison): the const parameters it is chosen by.
    pub form: u16,
}

impl RowRef {
    pub const fn new(op: u16, form: u16) -> Self {
        Self { op, form }
    }
}

/// The one table of what each row costs and may do: derived from the staged rows (concept 6), never restated.
pub trait RowTable {
    fn cost(&self, row: RowRef) -> Cost;
    fn effects(&self, row: RowRef) -> Effects;
    /// What checking a fact costs where it is not proven (the guard of a quickened form).
    fn guard_cost(&self, fact: u32) -> Cost;
    /// What a call costs apart from its callee's body (the frame, the arguments).
    fn call_cost(&self) -> Cost {
        Cost::ZERO
    }
}
