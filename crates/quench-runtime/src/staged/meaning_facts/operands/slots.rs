//! The operands of local slots, arguments, constants and plain moves: the registers and slots a row reads or writes.

use crate::bytecode::{Atom, Register, Traits, WideInstruction};
use crate::staged::meaning::{Meaning, means, operation_variants};
use crate::staged::Operation;

/// The destination, source and `TYPEOF_NAMES` index and negation of a decoded `typeof` test (`TypeofTest`).
#[allow(unreachable_patterns)]
pub fn typeof_test_parts<W, P>(
    operation: Option<&Operation<W, P>>,
) -> Option<(Register, Register, u64, bool)> {
    match operation {
        Some(Operation::TypeofTest {
            destination,
            source,
            index,
            negated,
        }) => Some((*destination, *source, *index, *negated)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The constant-pool index a `LoadConst` record loads, where `instruction` is one: decoding it
/// needs the tier's pool (`Operation::LoadConst`), so an analysis without one reads the index.
pub fn loaded_constant_index(instruction: WideInstruction) -> Option<usize> {
    means(instruction, Meaning::LoadConst).then(|| instruction.constant_index())
}

/// The register an `arguments[i]` read takes its index from (`ArgumentGet`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn argument_index<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::ArgumentGet { index, .. }) => Some(*index),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The destination and local slot of a checked local read (`LoadLocalChecked`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn loaded_local_slot<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    match operation {
        Some(Operation::LoadLocalChecked {
            destination, slot, ..
        }) => Some((*destination, *slot)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register and slot a plain local load reads (`LoadLocalPlain`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn loaded_plain_local<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    match operation {
        Some(Operation::LoadLocalPlain { destination, slot }) => Some((*destination, *slot)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The source register and slot of a plain local store defining no register (`StoreLocalPlain`), where
/// `operation` is one.
#[allow(unreachable_patterns)]
pub fn stored_plain_local<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, u16)> {
    match operation {
        Some(Operation::StoreLocalPlain {
            source,
            slot,
            result: None,
        }) => Some((*source, *slot)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a decoded `Move` copies, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn copied_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Move { source, .. }) => Some(*source),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a decoded `RequireObjectCoercible` checks, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn coerced_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::RequireObjectCoercible { register }) => Some(*register),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The function a `MakeClosure` record makes a closure of, where `instruction` is one.
pub fn made_closure_function(instruction: WideInstruction) -> Option<u32> {
    instruction
        .op()
        .traits()
        .has(Traits::MAKES_CLOSURE)
        .then(|| instruction.closure_function_index())
}

/// The atom and cache site of a by-name global read (`LoadName`, `LoadNameCall`), where `instruction` is one.
#[allow(unreachable_patterns)]
pub fn loaded_name_site(instruction: WideInstruction) -> Option<(Atom, u16)> {
    match Operation::<(), ()>::decode_load_name(instruction, ())? {
        Operation::LoadName { atom, site, .. } => Some((atom, site)),
        Operation::CountedLoop { .. } | operation_variants!() => None,
    }
}
