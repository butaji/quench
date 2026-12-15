//! The class, private-name and function-naming opcodes as staged call-out rows (`Operation::Protocol`): each is one
//! definition every tier runs, and its step is the interpreter's own helper, which the host makes
//! (`Vm::call_out` -> `Vm::class_step`).
use crate::bytecode::Atom;
use super::Protocol;
use crate::bytecode::Register;
#[cfg(not(stencil_build))]
use crate::bytecode::{ProtocolClassRoute, WideInstruction};

/// A class, private-name and function-naming step the host makes by the interpreter's own definition.
///
/// The operand registers the decoder names are read by `Vm::call_out`: `first` is the first operand's value and
/// `second` the second's. Any further register a step needs is named in the variant and read by the host.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClassStep {
    /// Define the own field `atom` of the object (`second`) with the value (`first`), through cache site `site`
    /// (`DefineField`).
    DefineField { atom: Atom, site: u16 },
    /// Define the computed-key field of the object (`second`) keyed by register `key`, with the value (`first`)
    /// (`DefineComputedField`).
    DefineComputedField { key: Register },
    /// Initialize the private field `atom` of the target (`second`) under the home in register `home`, with the
    /// value (`first`) (`DefinePrivateField`).
    DefinePrivateField { atom: Atom, home: Register },
    /// Brand the object (`first`) with the private method name `atom` of the home (`second`) (`MarkPrivateName`).
    MarkPrivateName { atom: Atom },
    /// Check the object (`first`) holds the private member `atom` (`CheckPrivate`).
    CheckPrivate { atom: Atom },
    /// `#atom in object` of the object (`second`), defining the boolean (`PrivateIn`).
    PrivateIn { atom: Atom },
    /// Name the function (`first`) `atom`, through cache site `site` (`SetFunctionName`).
    SetFunctionName { atom: Atom, site: u16 },
    /// Name the function (`first`) by the key (`second`) with the prefix `prefix` (`SetFunctionNameKey`).
    SetFunctionNameKey { prefix: u32 },
    /// Set the debug name of the function (`first`) to `atom` (`SetFunctionDebugName`).
    SetFunctionDebugName { atom: Atom },
    /// Check the heritage (`first`) of a class is a constructor or `null` (`ValidateClassHeritage`).
    ValidateClassHeritage,
    /// Check the frame's `super()` call bound `this` (`SuperCallCheck`).
    SuperCallCheck,
    /// Bind the frame's `this` to the value (`first`) (`InitializeThis`).
    InitializeThis,
    /// The function the frame runs (`LoadCallee`), defined into the destination.
    LoadCallee,
    /// The import-meta object of the program, defined into the destination (`LoadImportMeta`).
    LoadImportMeta,
}

#[cfg(not(stencil_build))]
/// A class step with the register it defines and its operand registers, as `decode` returns them.
type Row = (ClassStep, Option<Register>, [Option<Register>; 2]);

#[cfg(not(stencil_build))]
/// The step `instruction` denotes among these opcodes, with the register it defines and its (at
/// most two) operand registers, which `Vm::call_out` reads; `None` for any other opcode.
#[inline(always)]
pub(super) fn decode(
    instruction: WideInstruction,
) -> Option<(Protocol, Option<Register>, [Option<Register>; 2])> {
    let (step, destination, operands) = field_step(instruction)
        .or_else(|| private_name_step(instruction))
        .or_else(|| function_name_step(instruction))
        .or_else(|| class_frame_step(instruction))?;
    Some((Protocol::Class(step), destination, operands))
}

#[cfg(not(stencil_build))]
/// The field definitions: an own field, a computed-key field and a private field under its home.
#[inline]
fn field_step(instruction: WideInstruction) -> Option<Row> {
    let step = field_definition(instruction, instruction.op().protocol_class_route())?;
    let pair = [
        Some(instruction.register_a()),
        Some(instruction.register_b()),
    ];
    Some((step, None, pair))
}

#[cfg(not(stencil_build))]
/// The step a field-definition opcode denotes, `None` for any other opcode.
fn field_definition(instruction: WideInstruction, route: ProtocolClassRoute) -> Option<ClassStep> {
    Some(match route {
        ProtocolClassRoute::DefineField => ClassStep::DefineField {
            atom: instruction.atom_index(),
            site: instruction.cache_site_index(),
        },
        ProtocolClassRoute::DefineComputedField => ClassStep::DefineComputedField {
            key: instruction.register_c(),
        },
        ProtocolClassRoute::DefinePrivateField => ClassStep::DefinePrivateField {
            atom: instruction.atom_index(),
            home: instruction.register_c(),
        },
        ProtocolClassRoute::MarkPrivateName | ProtocolClassRoute::CheckPrivate |
            ProtocolClassRoute::PrivateIn | ProtocolClassRoute::SetFunctionName |
            ProtocolClassRoute::SetFunctionNameKey | ProtocolClassRoute::SetFunctionDebugName |
            ProtocolClassRoute::ValidateClassHeritage | ProtocolClassRoute::SuperCallCheck |
            ProtocolClassRoute::InitializeThis | ProtocolClassRoute::LoadCallee |
            ProtocolClassRoute::LoadImportMeta | ProtocolClassRoute::None => return None,
    })
}

#[cfg(not(stencil_build))]
/// The step a private-name opcode denotes, `None` for any other opcode.
fn private_name_definition(instruction: WideInstruction, route: ProtocolClassRoute) -> Option<ClassStep> {
    Some(match route {
        ProtocolClassRoute::MarkPrivateName => ClassStep::MarkPrivateName {
            atom: instruction.atom_index(),
        },
        ProtocolClassRoute::CheckPrivate => ClassStep::CheckPrivate {
            atom: instruction.atom_index(),
        },
        ProtocolClassRoute::PrivateIn => ClassStep::PrivateIn {
            atom: instruction.atom_index(),
        },
        ProtocolClassRoute::DefineField | ProtocolClassRoute::DefineComputedField |
            ProtocolClassRoute::DefinePrivateField | ProtocolClassRoute::SetFunctionName |
            ProtocolClassRoute::SetFunctionNameKey | ProtocolClassRoute::SetFunctionDebugName |
            ProtocolClassRoute::ValidateClassHeritage | ProtocolClassRoute::SuperCallCheck |
            ProtocolClassRoute::InitializeThis | ProtocolClassRoute::LoadCallee |
            ProtocolClassRoute::LoadImportMeta | ProtocolClassRoute::None => return None,
    })
}

#[cfg(not(stencil_build))]
/// The private-name steps: branding, the membership check and `#atom in object`.
#[inline]
fn private_name_step(instruction: WideInstruction) -> Option<Row> {
    let route = instruction.op().protocol_class_route();
    let step = private_name_definition(instruction, route)?;
    let (destination, operands) = match route {
        ProtocolClassRoute::MarkPrivateName => (
            None,
            [
                Some(instruction.register_b()),
                Some(instruction.register_c()),
            ],
        ),
        ProtocolClassRoute::CheckPrivate => (None, [Some(instruction.register_a()), None]),
        // `PrivateIn`, the only other route `private_name_definition` admits.
        _ => (
            Some(instruction.result_register()),
            [None, Some(instruction.register_b())],
        ),
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The step a function-naming opcode denotes, `None` for any other opcode.
fn function_name_definition(instruction: WideInstruction, route: ProtocolClassRoute) -> Option<ClassStep> {
    Some(match route {
        ProtocolClassRoute::SetFunctionName => ClassStep::SetFunctionName {
            atom: instruction.atom_index(),
            site: instruction.cache_site_index(),
        },
        ProtocolClassRoute::SetFunctionNameKey => ClassStep::SetFunctionNameKey {
            prefix: instruction.function_name_prefix(),
        },
        ProtocolClassRoute::SetFunctionDebugName => ClassStep::SetFunctionDebugName {
            atom: instruction.atom_index(),
        },
        ProtocolClassRoute::DefineField | ProtocolClassRoute::DefineComputedField |
            ProtocolClassRoute::DefinePrivateField | ProtocolClassRoute::MarkPrivateName |
            ProtocolClassRoute::CheckPrivate | ProtocolClassRoute::PrivateIn |
            ProtocolClassRoute::ValidateClassHeritage | ProtocolClassRoute::SuperCallCheck |
            ProtocolClassRoute::InitializeThis | ProtocolClassRoute::LoadCallee |
            ProtocolClassRoute::LoadImportMeta | ProtocolClassRoute::None => return None,
    })
}

#[cfg(not(stencil_build))]
/// The function-naming steps: a function's name (by atom or by key) and its debug name.
#[inline]
fn function_name_step(instruction: WideInstruction) -> Option<Row> {
    let route = instruction.op().protocol_class_route();
    let step = function_name_definition(instruction, route)?;
    let operands = match route {
        ProtocolClassRoute::SetFunctionNameKey => [
            Some(instruction.register_a()),
            Some(instruction.register_b()),
        ],
        _ => [Some(instruction.register_a()), None],
    };
    Some((step, None, operands))
}

#[cfg(not(stencil_build))]
/// The class and frame steps: heritage and `super()` checks, the frame's `this`, and the callee and
/// import-meta definitions.
#[inline]
fn class_frame_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_class_route() {
        ProtocolClassRoute::ValidateClassHeritage => (
            ClassStep::ValidateClassHeritage,
            None,
            [Some(instruction.register_a()), None],
        ),
        ProtocolClassRoute::SuperCallCheck => (ClassStep::SuperCallCheck, None, [None, None]),
        ProtocolClassRoute::InitializeThis => (
            ClassStep::InitializeThis,
            None,
            [Some(instruction.register_a()), None],
        ),
        ProtocolClassRoute::LoadCallee => (
            ClassStep::LoadCallee,
            Some(instruction.result_register()),
            [None, None],
        ),
        ProtocolClassRoute::LoadImportMeta => (
            ClassStep::LoadImportMeta,
            Some(instruction.result_register()),
            [None, None],
        ),
                ProtocolClassRoute::DefineField | ProtocolClassRoute::DefineComputedField |
            ProtocolClassRoute::DefinePrivateField | ProtocolClassRoute::MarkPrivateName |
            ProtocolClassRoute::CheckPrivate | ProtocolClassRoute::PrivateIn |
            ProtocolClassRoute::SetFunctionName | ProtocolClassRoute::SetFunctionNameKey |
            ProtocolClassRoute::SetFunctionDebugName | ProtocolClassRoute::None => return None,
    };
    Some((step, destination, operands))
}
