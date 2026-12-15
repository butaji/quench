//! The operands of named field and element rows: the lookups, objects and keys a row reads, stores or defines.

use crate::bytecode::{FieldLookup, Register};
use crate::staged::meaning::operation_variants;
use crate::staged::Operation;

/// The lookup a decoded `GetField` reads, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn read_field_lookup<W, P>(operation: Option<&Operation<W, P>>) -> Option<FieldLookup> {
    match operation {
        Some(Operation::GetField { lookup, .. }) => Some(*lookup),
        None | Some(operation_variants!()) => None,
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
        None | Some(operation_variants!()) => None,
    }
}
