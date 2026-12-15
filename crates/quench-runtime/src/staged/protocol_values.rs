//! The by-name, environment, string and iteration-cleanup opcodes as staged call-out rows (`Operation::Protocol`): each is one
//! definition every tier runs, and its step is the interpreter's own helper, which the host makes
//! (`Vm::call_out` -> `Vm::value_step`).
use super::Protocol;
use crate::bytecode::{Atom, Register, RegisterWindow};
#[cfg(not(stencil_build))]
use crate::bytecode::{InstructionField, ProtocolValueRoute, WideInstruction};

/// A by-name, environment, string and iteration-cleanup step the host makes by the interpreter's own definition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ValueStep {
    /// The resolved reference of the name `atom` (`ResolveName`); `strict` is its flag.
    ResolveName { atom: Atom, strict: bool },
    /// Delete the name `atom` (`DeleteName`), defining the deletion's result.
    DeleteName { atom: Atom },
    /// Push the iterator in register `iterator` and its done flag in register `done` onto the running frame's cleanup stack
    /// (`IteratorCleanupPush`); defines nothing.
    IteratorCleanupPush { iterator: Register, done: Register },
    /// Pop the running frame's innermost iterator cleanup record (`IteratorCleanupPop`); defines nothing.
    IteratorCleanupPop,
    /// The value of the name `atom` of the resolved reference in the second operand (`LoadResolvedName`).
    LoadResolvedName { atom: Atom, strict: bool },
    /// Store the first operand to the name `atom` of the resolved reference in the second operand (`StoreResolvedName`).
    StoreResolvedName { atom: Atom, strict: bool },
    /// Copy the running frame's environment under environment clone plan `plan` (`CloneEnv`); defines nothing.
    CloneEnv { plan: usize },
    /// The async iterator of the second operand (`GetAsyncIterator`).
    GetAsyncIterator,
    /// The second operand, an iterator's next result, required to be an object (`RequireIteratorResult`); defines nothing.
    RequireIteratorResult,
    /// The string of the running frame's register `window` (`StringConcat`), read from the frame itself.
    StringConcat { window: RegisterWindow },
    /// The case among `count` string constants from `start` the second operand selects (`StringCaseIndex`).
    StringCaseIndex { start: usize, count: u16 },
    /// Call the `next` in register `base` with the state and control in `base + 1` and `base + 2`, then write
    /// its results from `base + 4` onward, `count` of them, nil past the last (`IteratorCall`); defines nothing.
    IteratorCall { base: Register, count: u16 },
    /// Call `__close(value, err)` on the window's values in reverse, `err` the first operand, skipping nil and
    /// false (`CloseScope`); defines nothing.
    CloseScope { window: RegisterWindow },
}

impl ValueStep {
}

#[cfg(not(stencil_build))]
/// A by-name, environment or iteration step with the register it defines and its operand registers,
/// as `decode` returns them.
type Row = (ValueStep, Option<Register>, [Option<Register>; 2]);

#[cfg(not(stencil_build))]
/// The step `instruction` denotes among these opcodes, with the register it defines and its (at
/// most two) operand registers, which `Vm::call_out` reads; `None` for any other opcode.
#[inline(always)]
pub(super) fn decode(
    instruction: WideInstruction,
) -> Option<(Protocol, Option<Register>, [Option<Register>; 2])> {
    let (step, destination, operands) = unresolved_name_step(instruction)
        .or_else(|| resolved_reference_step(instruction))
        .or_else(|| environment_and_iteration_step(instruction))
        .or_else(|| string_step(instruction))?;
    Some((Protocol::Value(step), destination, operands))
}

#[cfg(not(stencil_build))]
/// Whether `instruction` is a step of a strict code's by-name reference to a global (`ResolveName` and
/// `StoreResolvedName` with their strict flags, `x = e` of an undeclared `x` in strict code): a call-out
/// whose own step a loop region makes in place (`Vm::call_out`), as it does a sloppy store's.
pub fn strict_reference_step(instruction: WideInstruction) -> bool {
    matches!(
        decode(instruction),
        Some((
            Protocol::Value(
                ValueStep::ResolveName { strict: true, .. }
                    | ValueStep::StoreResolvedName { strict: true, .. }
            ),
            ..
        ))
    )
}

#[cfg(not(stencil_build))]
/// The iterator cleanup stack and the environment clone; the iterator protocol's async and result
/// steps are read by `iteration_protocol_step`.
#[cfg(not(stencil_build))]
#[inline]
fn environment_and_iteration_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_value_route() {
        ProtocolValueRoute::IteratorCleanupPush => (
            ValueStep::IteratorCleanupPush {
                iterator: instruction.register_a(),
                done: instruction.register_b(),
            },
            None,
            [None, None],
        ),
        ProtocolValueRoute::IteratorCleanupPop => (ValueStep::IteratorCleanupPop, None, [None, None]),
        ProtocolValueRoute::CloneEnv => (
            ValueStep::CloneEnv {
                plan: instruction.environment_clone_index(),
            },
            None,
            [None, None],
        ),
        _ => return iteration_protocol_step(instruction),
    };
    Some((step, destination, operands))
}

/// The iterator protocol's async iterator and result check.
#[cfg(not(stencil_build))]
#[inline]
fn iteration_protocol_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_value_route() {
        ProtocolValueRoute::GetAsyncIterator => (
            ValueStep::GetAsyncIterator,
            Some(instruction.result_register()),
            [None, Some(instruction.register_b())],
        ),
        ProtocolValueRoute::RequireIteratorResult => (
            ValueStep::RequireIteratorResult,
            None,
            [None, Some(instruction.register_b())],
        ),
        ProtocolValueRoute::IteratorCleanupPush
        | ProtocolValueRoute::IteratorCleanupPop
        | ProtocolValueRoute::CloneEnv
        | ProtocolValueRoute::StringConcat | ProtocolValueRoute::StringCaseIndex |
        ProtocolValueRoute::ResolveName | ProtocolValueRoute::DeleteName |
        ProtocolValueRoute::LoadResolvedName | ProtocolValueRoute::StoreResolvedName |
        ProtocolValueRoute::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The string steps: a concatenation of a register window and a case selected among string constants.
#[inline]
fn string_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_value_route() {
        ProtocolValueRoute::StringConcat => (
            ValueStep::StringConcat {
                window: instruction.register_window(),
            },
            Some(instruction.result_register()),
            [None, None],
        ),
        ProtocolValueRoute::StringCaseIndex => (
            ValueStep::StringCaseIndex {
                start: instruction.constant_index(),
                count: instruction.element_count(),
            },
            Some(instruction.result_register()),
            [None, Some(instruction.register_c())],
        ),
                ProtocolValueRoute::IteratorCleanupPush | ProtocolValueRoute::IteratorCleanupPop |
            ProtocolValueRoute::CloneEnv | ProtocolValueRoute::GetAsyncIterator |
            ProtocolValueRoute::RequireIteratorResult | ProtocolValueRoute::ResolveName |
            ProtocolValueRoute::DeleteName | ProtocolValueRoute::LoadResolvedName |
            ProtocolValueRoute::StoreResolvedName | ProtocolValueRoute::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The by-name steps on a name of the running scope: resolving and deleting it.
#[inline]
fn unresolved_name_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_value_route() {
        ProtocolValueRoute::ResolveName => (
            ValueStep::ResolveName {
                atom: instruction.atom_index(),
                strict: instruction.boolean_field(InstructionField::B)?,
            },
            Some(instruction.result_register()),
            [None, None],
        ),
        ProtocolValueRoute::DeleteName => (
            ValueStep::DeleteName {
                atom: instruction.atom_index(),
            },
            Some(instruction.result_register()),
            [None, None],
        ),
                ProtocolValueRoute::IteratorCleanupPush | ProtocolValueRoute::IteratorCleanupPop |
            ProtocolValueRoute::CloneEnv | ProtocolValueRoute::GetAsyncIterator |
            ProtocolValueRoute::RequireIteratorResult | ProtocolValueRoute::StringConcat |
            ProtocolValueRoute::StringCaseIndex | ProtocolValueRoute::LoadResolvedName |
            ProtocolValueRoute::StoreResolvedName | ProtocolValueRoute::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The steps on a resolved reference's name: loading and storing it.
#[inline]
fn resolved_reference_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_value_route() {
        ProtocolValueRoute::LoadResolvedName => (
            ValueStep::LoadResolvedName {
                atom: instruction.atom_index(),
                strict: instruction.boolean_field(InstructionField::C)?,
            },
            Some(instruction.result_register()),
            [None, Some(instruction.register_b())],
        ),
        ProtocolValueRoute::StoreResolvedName => (
            ValueStep::StoreResolvedName {
                atom: instruction.atom_index(),
                strict: instruction.op().traits().has(crate::bytecode::Traits::STRICT_STORE),
            },
            None,
            [
                Some(instruction.register_a()),
                Some(instruction.register_b()),
            ],
        ),
                ProtocolValueRoute::IteratorCleanupPush | ProtocolValueRoute::IteratorCleanupPop |
            ProtocolValueRoute::CloneEnv | ProtocolValueRoute::GetAsyncIterator |
            ProtocolValueRoute::RequireIteratorResult | ProtocolValueRoute::StringConcat |
            ProtocolValueRoute::StringCaseIndex | ProtocolValueRoute::ResolveName |
            ProtocolValueRoute::DeleteName | ProtocolValueRoute::None => return None,
    };
    Some((step, destination, operands))
}
