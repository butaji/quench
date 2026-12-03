//! What an instruction means to the compiled tiers, classified from the shared decode.
//!
//! A classification asks the operation the record performs (`performed`: the staged decode of the
//! record without its result flags, so a record that also returns or writes `this` is classified by
//! its operation). Each decoded operation belongs to one opcode family, so a decoded operation
//! outside the family is an exact no, and a record with no staged operation is no member of any
//! family. Nothing here asks the opcode's identity.

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Register, WideInstruction};

pub(crate) use quench_runtime::staged::CallForm;
/// The family queries every compiled tier asks of a record, answered by the staged decode (`staged/meaning.rs`).
pub(crate) use quench_runtime::staged::meaning::{
    is_binary, is_binary_arithmetic, is_get_field, is_jump_binary_false, is_load_this,
    is_numeric_binary, is_numeric_unary, is_return, is_unary, loads_name, stitchable, stores_name,
};

/// The call form `instruction` makes (`CallForm::of`, the staged module's form of every
/// call-family record, eval calls and array constructions included).
pub(crate) fn call_form(instruction: WideInstruction) -> Option<CallForm> {
    CallForm::of(instruction)
}

/// A plain call through a callee register and a window (`Call`).
pub(crate) fn is_call(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| form == CallForm::Plain)
}

/// A call of a function the record names (`CallKnown`).
pub(crate) fn is_call_known(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| form == CallForm::Known)
}

/// An ordinary call: a plain call or a call of a spread array (`Call`, `CallArray`).
#[inline(always)]
pub(crate) fn is_ordinary_call(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| matches!(form, CallForm::Plain | CallForm::Array))
}

/// A construction, plain or `super(...)`.
#[inline(always)]
pub(crate) fn is_construct(instruction: WideInstruction) -> bool {
    call_form(instruction).is_some_and(|form| matches!(form, CallForm::Construct | CallForm::Super))
}

/// Whether a region rejection's opcode is a plain call (`Operation::encode_call`), the stop the inliner takes over
/// once the call site is hot (`RegionAnalysisFailure::is_call_boundary`).
#[inline(always)]
pub(crate) fn is_call_rejection(opcode: u16) -> bool {
    quench_runtime::staged::Operation::<u64, ()>::is_call_index(opcode)
}

/// The record that reads a named field into `a` through the base in `b`, the lookup in `c` and the
/// atom in `imm` (`GetField`). A rewrite builds its reads with this, not by naming the opcode.
#[inline(always)]
pub(crate) fn field_read_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_get_field(a, b, c, imm)
}

/// The record that does nothing (`Nop`): a marker a rewrite leaves or a slot a residual clears.
#[inline(always)]
pub(crate) fn nop_record() -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_nop()
}

/// The plain call record: callee in `b`, result in `a`, receiver and arguments from `c` as the
/// immediate `imm` lays them out (`Call`).
#[inline(always)]
pub(crate) fn call_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_call(a, b, c, imm)
}

/// The construct record over the same operands as the original construction (`Construct`).
#[inline(always)]
pub(crate) fn construct_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    quench_runtime::staged::Operation::<u64, ()>::encode_construct(a, b, c, imm)
}

/// The site-lookup field read record (`GetField`) with result flags folded into `a`.
#[inline(always)]
pub(crate) fn get_field_record(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
    field_read_record(a, b, c, imm)
}

/// Whether the record is a `super(...)` construction (the catalog's own trait for it).
#[inline(always)]
pub(crate) fn is_super_construct(instruction: WideInstruction) -> bool {
    instruction.is_super_construct()
}

#[cfg(test)]
mod tests {
    use oxc_ast::ast::BinaryOperator;
    use quench_runtime::bytecode::{Op, Operand, RETURN_REGISTER, WideInstruction};

    #[test]
    fn a_plain_numeric_binary_is_stitchable_as_its_completing_form_is() {
        // `a * b` into a temporary decodes to its Number operation; a stitched inline admits it as it admits
        // the same record returning (c_call_leaf's callee: `(a * b) | 0`).
        let (b, c) = (Operand::register(0).0, Operand::register(1).0);
        let plain =
            WideInstruction::new(Op::Binary, 2, b, c, BinaryOperator::Multiplication as u32);
        let returning = WideInstruction::new(
            Op::Binary,
            RETURN_REGISTER | 2,
            b,
            c,
            BinaryOperator::BitwiseOR as u32,
        );
        assert!(super::is_binary_arithmetic(plain) && super::stitchable(plain));
        assert!(super::is_binary_arithmetic(returning) && super::stitchable(returning));
    }
}
