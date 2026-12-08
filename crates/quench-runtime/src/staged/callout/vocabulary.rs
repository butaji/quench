//! The VM operations of the staged rows as data: the `CallOut` enum and the tag byte each of its
//! variants passes as a helper-call row's immediate.

use super::super::Register;
use crate::bytecode::{FieldLookup, Operand};

/// The tag byte of each `CallOut`, which a helper-call row passes as its immediate.
pub(crate) const TAG_EQUALITY: u8 = 0;
pub(crate) const TAG_BINARY: u8 = 1;
pub(crate) const TAG_DECIDE: u8 = 14;
// merge: HEAD's Accessor keeps its variant (used by vm/call_out.rs) under a fresh tag, since theirs took 16 and 17.
pub(crate) const TAG_STORE_FIELD: u8 = 22;
pub(crate) const TAG_STORE_ELEMENT: u8 = 23;
pub(crate) const TAG_LOAD_FIELD: u8 = 24;
pub(crate) const TAG_LOAD_ELEMENT: u8 = 25;
pub(crate) const TAG_DECIDE_OPERAND: u8 = 26;

/// The VM's numeric update of a value (`Frame::general_update`): ToNumeric, or a `++`/`--` step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NumericUpdate {
    ToNumeric,
    Step { decrement: bool },
}

/// A VM operation and the registers and immediates it reads: plain data, whose tag byte
/// (`repr(u8)`) and fields a helper-call row passes as immediates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum CallOut {
    /// `left == right`, or `===` where `strict`, negated for `!=` and `!==`, by the VM's full
    /// equality: strings and BigInts compare by contents, a conversion may run guest code.
    Equality {
        left: Operand,
        right: Operand,
        strict: bool,
        negated: bool,
    } = TAG_EQUALITY,
    /// `left operator right` by the VM's `Vm::binary`: a string or BigInt relation or operator,
    /// `instanceof`, `in`. An operand may be a program constant (`Operand::constant`).
    Binary {
        left: Operand,
        right: Operand,
        operator: u32,
    } = TAG_BINARY,
    /// `left operator right` decided by the VM (`Vm::binary_truthy`): a comparison jump's slow
    /// case. It defines no register; its answer is a canonical boolean, which a lane's helper
    /// reports as its status (`LANE_CALL_HOLDS`).
    Decide {
        left: Register,
        right: Register,
        operator: u32,
    } = TAG_DECIDE,
    /// `left operator right` decided by the VM as `Decide` is, where either operand may be a program constant
    /// (`Operand::constant`): the truth of the general `Binary` result (`ToBoolean`, `Vm::binary`). Used by a
    /// comparison jump whose operand is a constant the words do not decide.
    DecideOperand {
        left: Operand,
        right: Operand,
        operator: u32,
    } = TAG_DECIDE_OPERAND,
    /// `object.atom = value` through cache `site` by the VM's named store (`Vm::set_field_cached`), which
    /// refuses by throwing where `strict`. `object` is the register the store names, or `None` for the frame's
    /// `this` (a store to `this`, which the VM reads with `checked_this_binding`). Defines no register.
    StoreField {
        object: Option<Register>,
        value: Register,
        atom: u32,
        site: u16,
        strict: bool,
    } = TAG_STORE_FIELD,
    /// `object[index] = value` by the VM's keyed store (`Vm::set_index_mode`), strict where `strict` or the
    /// running function is. The value is the operand list's one register (`Arguments::Window`). Defines no register.
    StoreElement {
        object: Register,
        index: Register,
        value: Register,
        strict: bool,
    } = TAG_STORE_ELEMENT,
    /// The named read `lookup` (`Vm::load_field_step`): a site's nested chain, or an atom read of its base
    /// through the cache, a getter running in place where the frame takes it. Defines the read's value.
    LoadField { lookup: FieldLookup } = TAG_LOAD_FIELD,
    /// `base[key]` by the VM's indexed read (`Vm::load_element_step`), a symbol key's getter in place as
    /// `LoadField`'s. Defines the read's value.
    LoadElement { base: Operand, key: Operand } = TAG_LOAD_ELEMENT,
}
