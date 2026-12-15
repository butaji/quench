//! The host steps of the staged rows as data: a general binary operator, a named and a keyed store, and
//! a numeric update.

use crate::bytecode::Atom;
use super::super::Register;
use crate::bytecode::Operand;

/// The VM's binary operator `operator` (`Vm::binary`, an equality by `equality_binary_operator`) of `left` and
/// `right`, each a register or a program constant (`Operand::constant`): a string or BigInt relation or operator,
/// `instanceof`, `in`, an equality whose words leave it. A frame answers its value (`NumericFrame::general_binary`)
/// or its truth (`NumericFrame::general_decision`), either of which may run guest code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GeneralBinary {
    pub operator: u32,
    pub left: Operand,
    pub right: Operand,
}

/// The VM's numeric update of a value (`Frame::general_update`): ToNumeric, or a `++`/`--` step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NumericUpdate {
    ToNumeric,
    Step { decrement: bool },
}

/// `object.atom = value` through cache `site` by the VM's named store (`Vm::set_field_cached`), which refuses by
/// throwing where `strict`. `object` is the register the store names, or `None` for the frame's `this` (a store to
/// `this`, which the VM reads with `checked_this_binding`). A frame makes it in place (`NumericFrame::field_store`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NamedStore {
    pub object: Option<Register>,
    pub value: Register,
    pub atom: Atom,
    pub site: u16,
    pub strict: bool,
}

/// `object[index] = value` by the VM's keyed store (`Vm::set_index_mode`), strict where `strict` or the running
/// function is. A frame makes it in place (`NumericFrame::element_store`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeyedStore {
    pub object: Register,
    pub index: Register,
    pub value: Register,
    pub strict: bool,
}
