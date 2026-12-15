//! The operands of jumps, suspensions and returns: the registers a control row tests, yields or returns.

use crate::bytecode::{Register, WideInstruction};
use crate::staged::meaning::{Meaning, means, operation_variants, performed};
use crate::staged::{Operation, Suspension};

/// The record a `Jump` continues at, where `instruction` is one.
pub fn jump_destination(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::Jump)
}

/// The record a comparison jump (`CompareJump`) takes its jump to, where `instruction` is one.
pub fn compare_jump_target(instruction: WideInstruction) -> Option<usize> {
    jump_target_of(instruction, Meaning::CompareJump)
}

fn jump_target_of(instruction: WideInstruction, meaning: Meaning) -> Option<usize> {
    means(instruction, meaning).then(|| instruction.jump_target() as usize)
}

/// The record a `ForInNext` continues at once no key is left, where `instruction` is one.
pub fn for_in_exit_target(instruction: WideInstruction) -> Option<usize> {
    matches!(performed(instruction), Some(Operation::ForInNext { .. }))
        .then(|| instruction.jump_target() as usize)
}

/// The register a truth jump (`JumpTrue`, `JumpFalse`) tests, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn jump_tested_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::JumpIf { register, .. }) => Some(*register),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register an `await` reads its value from, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn awaited_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Suspend {
            kind: Suspension::Await,
            value,
            ..
        }) => Some(*value),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The value and destination registers of a decoded plain `yield` (`Suspension::Yield`), where `operation` is one.
#[allow(unreachable_patterns)]
pub fn yield_parts<W, P>(operation: Option<&Operation<W, P>>) -> Option<(Register, Register)> {
    match operation {
        Some(Operation::Suspend {
            kind: Suspension::Yield { .. },
            value,
            destination,
        }) => Some((*value, *destination)),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}

/// The register a decoded `Return` returns, where `operation` is one.
#[allow(unreachable_patterns)]
pub fn returned_register<W, P>(operation: Option<&Operation<W, P>>) -> Option<Register> {
    match operation {
        Some(Operation::Return { source }) => Some(*source),
        None | Some(Operation::CountedLoop { .. } | operation_variants!()) => None,
    }
}
