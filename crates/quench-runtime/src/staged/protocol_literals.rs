//! The literal, template, closure and object-construction opcodes as staged call-out rows (`Operation::Protocol`): each is one
//! definition every tier runs, and its step is the interpreter's own helper, which the host makes
//! (`Vm::call_out` -> `Vm::literal_step`).
use super::Protocol;
#[cfg(not(stencil_build))]
use crate::bytecode::{ProtocolLiteralRoute as Route, WideInstruction};
use crate::bytecode::{PropertyDefinitionMode, Register};

/// A literal, template, closure and object-construction step the host makes by the interpreter's own definition.
///
/// Operands are the first two registers the step names (`decode`); a step's further registers are
/// read from the current frame by their index here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LiteralStep {
    /// A fresh empty object (`MakeObject`).
    Object,
    /// A fresh array of `length` holes (`MakeArray`).
    Array { length: usize, one_based: bool },
    /// A fresh array of the `count` constants from `constant` (`MakeConstArray`).
    ConstArray { constant: usize, count: u16 },
    /// The two-field object at `site` of the operand registers (`MakeObject2`, not returning from its frame).
    ObjectPair { site: usize },
    /// The object at `site` of the register window `base..base + count` (`MakeObjectLiteral`, not returning from its frame).
    ObjectLiteral {
        site: usize,
        base: Register,
        count: u16,
    },
    /// The nested literal of constants of template `template` (`MakeLiteralTemplate`).
    LiteralTemplate { template: usize },
    /// The RegExp object of literal site `site` (`CreateRegExpLiteral`).
    RegExp { site: usize },
    /// The template object of `site`, cached on its first make; the first operand is the object (`CacheTemplateObject`).
    CacheTemplate { site: u32 },
    /// The template object of `site`, or `undefined` before it is cached (`LoadCachedTemplateObject`).
    LoadTemplate { site: u32 },
    /// Element `index` of the array (first operand) defined as the value (second operand) (`DefineArrayElement`).
    DefineArrayElement { index: u32 },
    /// Copy the source (second operand) into the target (first operand) except the keys of the `exclusions` register (`CopyDataProperties`).
    CopyDataProperties { exclusions: Register },
    /// Define the key (second operand) of the target (first operand) from the descriptor `mode` makes of the `value` register (`DefinePropertyRecord`).
    DefinePropertyRecord {
        mode: PropertyDefinitionMode,
        value: Register,
    },
    /// The closure of function `function` over the binding environment the running activation captures (`MakeClosure`).
    Closure { function: u32 },
}

#[cfg(not(stencil_build))]
/// A literal step with the register it defines and its operand registers, as `decode` returns them.
type Row = (LiteralStep, Option<Register>, [Option<Register>; 2]);

#[cfg(not(stencil_build))]
/// The step `instruction` denotes among these opcodes, with the register it defines and its (at
/// most two) operand registers, which `Vm::call_out` reads; `None` for any other opcode.
#[inline(always)]
pub(super) fn decode(
    instruction: WideInstruction,
) -> Option<(Protocol, Option<Register>, [Option<Register>; 2])> {
    let (step, destination, operands) = allocation_step(instruction)
        .or_else(|| object_literal_step(instruction))
        .or_else(|| template_step(instruction))
        .or_else(|| property_step(instruction))?;
    Some((Protocol::Literal(step), destination, operands))
}

#[cfg(not(stencil_build))]
/// The fresh empty object, the fresh arrays (of holes or of constants) and the closure.
#[inline]
fn allocation_step(instruction: WideInstruction) -> Option<Row> {
    let result = || Some(instruction.result_register());
    let (step, destination, operands) = match instruction.op().protocol_literal_route() {
        Route::MakeObject => (LiteralStep::Object, result(), [None, None]),
        Route::MakeArray => (
            LiteralStep::Array {
                length: instruction.array_length(),
                one_based: instruction
                    .boolean_field(crate::bytecode::InstructionField::C)
                    .unwrap_or(false),
            },
            result(),
            [None, None],
        ),
        Route::MakeConstArray => (
            LiteralStep::ConstArray {
                constant: instruction.constant_index(),
                count: instruction.element_count(),
            },
            result(),
            [None, None],
        ),
        Route::MakeClosure => (
            LiteralStep::Closure {
                function: instruction.closure_function_index(),
            },
            result(),
            [None, None],
        ),
            Route::MakeObject2 | Route::MakeObjectLiteral | Route::MakeLiteralTemplate | Route::CreateRegExpLiteral |
            Route::CacheTemplateObject | Route::LoadCachedTemplateObject | Route::DefineArrayElement |
            Route::CopyDataProperties | Route::DefinePropertyRecord | Route::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The object literals of a site: the two-field pair and the literal over a register window.
#[inline]
fn object_literal_step(instruction: WideInstruction) -> Option<Row> {
    let result = || Some(instruction.result_register());
    let (step, destination, operands) = match instruction.op().protocol_literal_route() {
        Route::MakeObject2 if !instruction.returns_from_frame() => (
            LiteralStep::ObjectPair {
                site: instruction.object_site_index(),
            },
            result(),
            [
                Some(instruction.register_b()),
                Some(instruction.register_c()),
            ],
        ),
        Route::MakeObjectLiteral if !instruction.returns_from_frame() => {
            let window = instruction.register_window();
            (
                LiteralStep::ObjectLiteral {
                    site: instruction.object_site_index(),
                    base: window.base,
                    count: window.count,
                },
                result(),
                [None, None],
            )
        }
            Route::MakeObject | Route::MakeArray | Route::MakeConstArray | Route::MakeClosure | Route::MakeObject2 |
            Route::MakeObjectLiteral | Route::MakeLiteralTemplate | Route::CreateRegExpLiteral |
            Route::CacheTemplateObject | Route::LoadCachedTemplateObject | Route::DefineArrayElement |
            Route::CopyDataProperties | Route::DefinePropertyRecord | Route::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The template and RegExp literals: each makes its value from its site.
#[inline]
fn template_step(instruction: WideInstruction) -> Option<Row> {
    let result = || Some(instruction.result_register());
    let (step, destination, operands) = match instruction.op().protocol_literal_route() {
        Route::MakeLiteralTemplate => (
            LiteralStep::LiteralTemplate {
                template: instruction.literal_template_index(),
            },
            result(),
            [None, None],
        ),
        Route::CreateRegExpLiteral => (
            LiteralStep::RegExp {
                site: instruction.regexp_literal_site_index(),
            },
            result(),
            [None, None],
        ),
        Route::CacheTemplateObject => (
            LiteralStep::CacheTemplate {
                site: instruction.template_site_index(),
            },
            Some(instruction.register_a()),
            [Some(instruction.register_a()), None],
        ),
        Route::LoadCachedTemplateObject => (
            LiteralStep::LoadTemplate {
                site: instruction.template_site_index(),
            },
            result(),
            [None, None],
        ),
            Route::MakeObject | Route::MakeArray | Route::MakeConstArray | Route::MakeClosure | Route::MakeObject2 |
            Route::MakeObjectLiteral | Route::DefineArrayElement | Route::CopyDataProperties |
            Route::DefinePropertyRecord | Route::None => return None,
    };
    Some((step, destination, operands))
}

#[cfg(not(stencil_build))]
/// The element, spread and property definitions of an array or object under construction.
#[inline]
fn property_step(instruction: WideInstruction) -> Option<Row> {
    let (step, destination, operands) = match instruction.op().protocol_literal_route() {
        Route::DefineArrayElement => (
            LiteralStep::DefineArrayElement {
                index: instruction.array_index(),
            },
            None,
            [
                Some(instruction.register_b()),
                Some(instruction.register_a()),
            ],
        ),
        Route::CopyDataProperties => (
            LiteralStep::CopyDataProperties {
                exclusions: instruction.register_c(),
            },
            None,
            [
                Some(instruction.register_a()),
                Some(instruction.register_b()),
            ],
        ),
        Route::DefinePropertyRecord => (
            LiteralStep::DefinePropertyRecord {
                mode: instruction.property_definition_mode()?,
                value: instruction.register_a(),
            },
            None,
            [
                Some(instruction.register_b()),
                Some(instruction.register_c()),
            ],
        ),
            Route::MakeObject | Route::MakeArray | Route::MakeConstArray | Route::MakeClosure | Route::MakeObject2 |
            Route::MakeObjectLiteral | Route::MakeLiteralTemplate | Route::CreateRegExpLiteral |
            Route::CacheTemplateObject | Route::LoadCachedTemplateObject | Route::None => return None,
    };
    Some((step, destination, operands))
}
