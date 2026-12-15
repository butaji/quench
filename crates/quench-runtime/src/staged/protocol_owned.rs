//! The activation-variable (local, var binding, TDZ, argument) opcodes as staged call-out rows (`Operation::Protocol`): each is one
//! definition every tier runs, and its step is the interpreter's own helper over the running
//! activation (`Vm::owner_step`), which the host makes (`Vm::call_out` -> `Vm::owned_var_step`).
use super::Protocol;
use crate::bytecode::Register;
#[cfg(not(stencil_build))]
use crate::bytecode::{InstructionField, ProtocolOwnedRoute, WideInstruction};

/// An activation-variable (local, var binding, TDZ, argument) step the host makes by the interpreter's own definition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OwnedVarStep {
    /// The binding of local `slot`, defined into the result register (`LoadLocal`).
    LoadLocal { slot: usize },
    /// Store the first operand to the `var` binding of local `slot` (`StoreVarBinding`); defines nothing.
    StoreVarBinding { slot: usize },
    /// Store the first operand to local `slot` under the function-name, initialization and constant
    /// rules, defining it into the optional register (`StoreLocal`).
    StoreLocal {
        slot: usize,
        initialize: Option<bool>,
    },
    /// Reset local `slot` to its TDZ (`InitializeTdz`); defines nothing.
    InitializeTdz { slot: usize },
    /// The element of the `arguments` binding of local `slot` at the second operand's key (`ArgumentGet`).
    ArgumentGet { slot: usize },
}

#[cfg(not(stencil_build))]
/// An activation-variable step with the register it defines and its operand registers, as `decode`
/// returns them.
type Row = (OwnedVarStep, Option<Register>, [Option<Register>; 2]);

#[cfg(not(stencil_build))]
/// The step `instruction` denotes among these opcodes, with the register it defines and its (at
/// most two) operand registers, which `Vm::call_out` reads; `None` for any other opcode.
#[inline(always)]
pub(super) fn decode(
    instruction: WideInstruction,
) -> Option<(Protocol, Option<Register>, [Option<Register>; 2])> {
    let (step, destination, operands) =
        binding_step(instruction).or_else(|| tdz_and_argument_step(instruction))?;
    Some((Protocol::Owned(step), destination, operands))
}

#[cfg(not(stencil_build))]
/// The local bindings: loading a local, storing the `var` binding and storing a local.
#[inline]
fn binding_step(instruction: WideInstruction) -> Option<Row> {
    let slot = || instruction.local_slot();
    let result = || Some(instruction.result_register());
    let first = || Some(instruction.register_a());
    let (step, destination, operands) = match instruction.op().protocol_owned_route() {
        ProtocolOwnedRoute::LoadLocal => (
            OwnedVarStep::LoadLocal { slot: slot() },
            result(),
            [None, None],
        ),
        ProtocolOwnedRoute::StoreVarBinding => (
            OwnedVarStep::StoreVarBinding { slot: slot() },
            None,
            [first(), None],
        ),
        ProtocolOwnedRoute::StoreLocal => (
            OwnedVarStep::StoreLocal {
                slot: slot(),
                initialize: instruction.boolean_field(InstructionField::C),
            },
            instruction.optional_register_b(),
            [first(), None],
        ),
                ProtocolOwnedRoute::InitializeTdz | ProtocolOwnedRoute::ArgumentGet |
            ProtocolOwnedRoute::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The TDZ reset and the `arguments` element of a local.
#[inline]
fn tdz_and_argument_step(instruction: WideInstruction) -> Option<Row> {
    let slot = || instruction.local_slot();
    let (step, destination, operands) = match instruction.op().protocol_owned_route() {
        ProtocolOwnedRoute::InitializeTdz => (
            OwnedVarStep::InitializeTdz { slot: slot() },
            None,
            [None, None],
        ),
        ProtocolOwnedRoute::ArgumentGet => (
            OwnedVarStep::ArgumentGet { slot: slot() },
            Some(instruction.result_register()),
            [None, Some(instruction.register_b())],
        ),
                ProtocolOwnedRoute::LoadLocal | ProtocolOwnedRoute::StoreVarBinding |
            ProtocolOwnedRoute::StoreLocal | ProtocolOwnedRoute::None => return None,
    };
    Some((step, destination, operands))
}
