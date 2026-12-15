//! The operands of local slots, arguments, constants and plain moves: the registers and slots a row reads or writes.

use crate::bytecode::{Register, Traits, WideInstruction};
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
        None | Some(operation_variants!()) => None,
    }
}

/// The constant-pool index a `LoadConst` record loads, where `instruction` is one: decoding it
/// needs the tier's pool (`Operation::LoadConst`), so an analysis without one reads the index.
pub fn loaded_constant_index(instruction: WideInstruction) -> Option<usize> {
    means(instruction, Meaning::LoadConst).then(|| instruction.constant_index())
}

/// The register a decoded `Move` copies, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn copied_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Move { source, .. }) => Some(*source),
        None | Some(operation_variants!()) => None,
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
pub fn loaded_name_site(instruction: WideInstruction) -> Option<(crate::bytecode::Atom, u16)> {
    match Operation::<(), ()>::decode_load_name(instruction, ())? {
        Operation::LoadName { atom, site, .. } => Some((atom, site)),
        operation_variants!() => None,
    }
}
