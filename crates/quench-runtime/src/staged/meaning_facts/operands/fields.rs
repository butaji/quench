//! The operands of named field and element rows: the lookups, objects and keys a row reads, stores or defines.

use crate::bytecode::{Atom, FieldLookup, Operand, Register, WideInstruction};
use crate::staged::meaning::operation_variants;
use crate::staged::protocol_classes::ClassStep;
use crate::staged::{Operation, Protocol};

/// The lookup a decoded `GetField` reads, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn read_field_lookup<W, P>(operation: Option<&Operation<W, P>>) -> Option<FieldLookup> {
    match operation {
        Some(Operation::GetField { lookup, .. }) => Some(*lookup),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The lookup and destination register a decoded `GetField` reads a named field with, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn read_field_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(FieldLookup, Register)> {
    match operation {
        Some(Operation::GetField {
            lookup,
            destination,
            ..
        }) => Some((*lookup, *destination)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The base and key operands of an element read (`ElementRead`, `ElementReadOperand`).
#[allow(unreachable_patterns)]
pub fn element_read_operands<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Operand, Operand)> {
    match operation {
        Some(Operation::ElementRead { base, key, .. }) => Some((Operand::register(*base), *key)),
        Some(Operation::ElementReadOperand { base, key, .. }) => Some((*base, *key)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The destination, base and key registers of a decoded for-in element read (`EnumeratedGet`), where it is one.
#[allow(unreachable_patterns)]
pub fn enumerated_read_registers<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, Register)> {
    match operation {
        Some(Operation::EnumeratedGet {
            destination,
            base,
            key,
            ..
        }) => Some((*destination, *base, *key)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The object register, value register and atom of a decoded field definition (`DefineField`), where it is one.
#[allow(unreachable_patterns)]
pub fn defined_field<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, Atom)> {
    match operation {
        Some(Operation::Protocol {
            step: Protocol::Class(ClassStep::DefineField { atom, .. }),
            operands: [Some(value), Some(object)],
            ..
        }) => Some((*object, *value, *atom)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The stored value and base registers of a named field store (`SetField`), where `instruction` is one.
pub fn field_store_registers(instruction: WideInstruction) -> Option<(Register, Register)> {
    instruction
        .op()
        .is_set_field()
        .then(|| (instruction.register_a(), instruction.register_b()))
}
