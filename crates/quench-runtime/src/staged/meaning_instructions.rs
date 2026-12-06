//! Instruction-level meaning queries: what a record means (`meaning::means`) or decodes to, asked of
//! the record itself before the tier holds a decoded row.

use super::meaning::{Meaning, means};
use super::{Operation, Suspension};
use crate::bytecode::{Register, WideInstruction};

/// Whether `instruction` denotes a comparison jump (`CompareJump`, `JumpBinaryFalse`).
pub fn is_compare_jump(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::CompareJump)
}

/// The global name access `instruction` makes: `Some(true)` for a store of a global name (`GlobalWrite` that does not
/// initialize), `Some(false)` for a read of one for `typeof` (`GlobalTypeof`), `None` for any other record. A strict
/// code's reference stores where it defines no register.
#[cfg(not(stencil_build))]
pub fn global_name_store(instruction: WideInstruction) -> Option<bool> {
    if super::protocol_values::strict_reference_step(instruction) {
        return Some(instruction.written_registers().next().is_none());
    }
    match super::names::decode::<(), ()>(instruction)? {
        Operation::GlobalWrite {
            initialize: false, ..
        } => Some(true),
        Operation::GlobalTypeof { .. } => Some(false),
        _ => None,
    }
}

/// Whether `instruction` is a by-name read (`LoadName`, or a call's `LoadNameCall`) of a global name.
#[cfg(not(stencil_build))]
pub fn is_load_name(instruction: WideInstruction) -> bool {
    Operation::<(), ()>::decode_load_name(instruction, ()).is_some()
}

/// Whether `instruction` is a by-name read (`LoadName`) that takes no receiver.
#[cfg(not(stencil_build))]
pub fn is_receiverless_load_name(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<(), ()>::decode_load_name(instruction, ()),
        Some(Operation::LoadName { receiver: None, .. })
    )
}

/// Whether `instruction` is a name read that throws where the name is unbound (`Meaning::ThrowingNameLoad`).
pub fn is_throwing_name_load(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::ThrowingNameLoad)
}

/// The constant range `start..start + count` a string-case selector reads (`StringCaseIndex`: `imm` the start, `b`
/// the count), where `instruction` is one.
pub fn string_case_constants(instruction: WideInstruction) -> Option<std::ops::Range<usize>> {
    if !means(instruction, Meaning::StringCaseIndex) {
        return None;
    }
    let start = instruction.imm() as usize;
    start
        .checked_add(usize::from(instruction.b()))
        .map(|end| start..end)
}

/// Whether `instruction` is a Number constant load (`LoadConst`), by its meaning.
pub fn is_load_const_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::LoadConst)
}

/// Whether `instruction` is a register copy (`Move`), by its meaning.
pub fn is_move_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Move)
}

/// Whether `instruction` is a Number increment or decrement (`IncDec`), by its meaning.
pub fn is_inc_dec_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::IncDec)
}

/// Whether `instruction` is a binary operator (`Binary`), by its meaning.
pub fn is_binary_instruction(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Binary)
}

/// The raw `Unary` meaning of `instruction`.
pub fn denotes_unary(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::Unary)
}

/// The raw `NumericArithmetic` meaning of `instruction`.
pub fn denotes_numeric_arithmetic(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::NumericArithmetic)
}

/// The raw `SetFunctionName` meaning of `instruction`.
pub fn denotes_set_function_name(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::SetFunctionName)
}

/// The raw `BranchTable` meaning of `instruction`: a dense int switch, planned as a compare tree.
pub fn denotes_branch_table(instruction: WideInstruction) -> bool {
    means(instruction, Meaning::BranchTable)
}

/// The iterator register and the destination register of a decoded `yield*` (`YieldStar`) row, where
/// `instruction` is one: the register the delegate is held in, and the one the resumed value goes to.
pub fn delegated_iterator_registers(instruction: WideInstruction) -> Option<(Register, Register)> {
    match Operation::<u64, ()>::of(instruction)? {
        Operation::Suspend {
            kind: Suspension::YieldStar { iterator, .. },
            destination,
            ..
        } => Some((iterator, destination)),
        _ => None,
    }
}

/// Whether `instruction` reads or writes a frame local that capture layout may move into the
/// environment: a checked local load or store (`LoadLocal`, `StoreLocal`).
pub fn is_relocatable_local_access(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<u64, ()>::of(instruction),
        Some(Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. })
    )
}
