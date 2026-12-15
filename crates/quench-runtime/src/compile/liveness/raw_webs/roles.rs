//! The roles an instruction plays in the raw webs: its wide operands and results, its copies,
//! and its neutral definitions, by its traits and its WebAssembly operation.

use super::*;

/// The roles of a WebAssembly operation the raw forms (`raw_form`) and the wide operands make: the
/// registers it reads and writes wide, and those a float operator reads only as NaNs.
fn wasm_operation_roles(instruction: WideInstruction, operation: WasmOperation) -> Option<Roles> {
    let (a, b) = (
        Register::from_raw(instruction.a()),
        Register::from_raw(instruction.b()),
    );
    let operand_wide = wide(operation.operand_type());
    let result_wide = wide(operation.result_type());
    let mut uses: Vec<Register> = Vec::new();
    let definitions = if result_wide { vec![a] } else { vec![] };
    match operation {
        WasmOperation::Binary { form, .. } if !form.branches() => {
            if operand_wide {
                uses.push(Register::from_raw(form.left(instruction)));
                if let Operand::Register(right) = form.right(instruction) {
                    uses.push(Register::from_raw(right));
                }
            }
        }
        // A float operator that treats a NaN operand only as a NaN reads a raw word and a
        // `Value` alike (a boxed payload's bits are a NaN, `Value::float_bits64`): its
        // operands join no web and box none.
        operation if nan_agnostic(operation) => {
            return Some(nan_agnostic_roles(instruction, operation, definitions));
        }
        WasmOperation::Unary { .. }
        | WasmOperation::FloatUnary { .. }
        | WasmOperation::Convert { .. } => {
            uses = wide_operand_uses(operand_wide, &[b]);
        }
        WasmOperation::FloatBinary { .. } => {
            uses = wide_operand_uses(operand_wide, &[b, Register::from_raw(instruction.c())]);
        }
        _ => return None,
    }
    wide_roles(uses, definitions)
}

/// The registers `registers` an operation reads wide, when its operand is wide; none otherwise.
fn wide_operand_uses(operand_wide: bool, registers: &[Register]) -> Vec<Register> {
    if operand_wide {
        registers.to_vec()
    } else {
        Vec::new()
    }
}

/// The wide roles reading `uses` and defining `definitions`, or `None` when it touches no register.
fn wide_roles(uses: Vec<Register>, definitions: Vec<Register>) -> Option<Roles> {
    (!uses.is_empty() || !definitions.is_empty()).then_some(Roles::Wide {
        uses,
        definitions,
        neutral_uses: vec![],
    })
}

/// The roles of a NaN-agnostic float operator: its operands are read neutrally and define `definitions`.
fn nan_agnostic_roles(
    instruction: WideInstruction,
    operation: WasmOperation,
    definitions: Vec<Register>,
) -> Roles {
    let b = Register::from_raw(instruction.b());
    let read = match operation {
        WasmOperation::FloatBinary { .. } => vec![b, Register::from_raw(instruction.c())],
        _ => vec![b],
    };
    Roles::Wide {
        uses: vec![],
        definitions,
        neutral_uses: read,
    }
}

/// The roles of `instruction`, or `None` where it touches every register boxed. `constant_neutral`
/// says a constant-pool entry's `Value` is its own word (`Value::from_bits64`); `returns_wide`
/// that the function's result is an i64.
/// With `rewritten`, of code the lowering already switched: only raw forms are wide (an op
/// it left boxed is boxed), and every constant load and fill is neutral, since a web holding a
/// constant whose `Value` is not its word was boxed when the lowering decided.
pub(super) fn roles(
    instruction: WideInstruction,
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
    rewritten: bool,
) -> Option<Roles> {
    let op = instruction.op();
    if let Some(roles) = field_roles(instruction, rewritten) {
        return Some(roles);
    }
    if (if rewritten {
        is_raw(op)
    } else {
        raw_form(op).is_some() || is_raw(op)
    }) && let Some(operation) = WasmOperation::of(op, instruction.imm())
    {
        return wasm_operation_roles(instruction, operation);
    }
    trait_roles(instruction, constant_neutral, returns_wide, rewritten)
}

/// The roles an instruction makes by its traits alone: a copy, a select, a constant or a register fill
/// that is neutral, and a return of a wide value.
fn trait_roles(
    instruction: WideInstruction,
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
    rewritten: bool,
) -> Option<Roles> {
    copy_roles(instruction)
        .or_else(|| neutral_roles(instruction, constant_neutral, rewritten))
        .or_else(|| return_roles(instruction, returns_wide, rewritten))
}

/// The roles of a register copy or a select: the destination takes each source.
fn copy_roles(instruction: WideInstruction) -> Option<Roles> {
    let (a, b) = (
        Register::from_raw(instruction.a()),
        Register::from_raw(instruction.b()),
    );
    let traits = instruction.op().traits();
    if traits.has(Traits::REGISTER_COPY) {
        Some(Roles::Copy {
            destination: a,
            sources: vec![b],
        })
    } else if traits.has(Traits::WASM_SELECT) {
        Some(Roles::Copy {
            destination: a,
            sources: vec![b, Register::from_raw(instruction.c())],
        })
    } else {
        None
    }
}

/// The roles of a constant load or a register fill whose word is neutral.
fn neutral_roles(
    instruction: WideInstruction,
    constant_neutral: &dyn Fn(usize) -> bool,
    rewritten: bool,
) -> Option<Roles> {
    let traits = instruction.op().traits();
    if (traits.has(Traits::CONSTANT_LOAD) || traits.has(Traits::REGISTER_FILL))
        && (rewritten || constant_neutral(instruction.constant_index()))
    {
        Some(Roles::Neutral)
    } else {
        None
    }
}

/// The roles of a return of a wide value.
fn return_roles(
    instruction: WideInstruction,
    returns_wide: bool,
    rewritten: bool,
) -> Option<Roles> {
    let a = Register::from_raw(instruction.a());
    let traits = instruction.op().traits();
    if (traits.has(Traits::RETURN_VALUE) && returns_wide && !rewritten)
        || (traits.has(Traits::RETURN_FAMILY) && traits.has(Traits::RAW_FORM))
    {
        Some(Roles::Wide {
            uses: vec![a],
            definitions: vec![],
            neutral_uses: vec![],
        })
    } else {
        None
    }
}

/// The roles of a GC field access of an i64 or f64 field (`GcFieldValue::Wide`, `struct.get`,
/// `struct.set`, `array.get`, `array.set`): its data register, a read's result or a write's
/// stored value, is wide, since the field's static type says its bits are an i64's or an f64's
/// and the access moves them between the register and the storage untouched. The reference and
/// the array index stay boxed. `None` for any other instruction or field class.
fn field_roles(instruction: WideInstruction, rewritten: bool) -> Option<Roles> {
    use crate::staged::wasm_gc::{Aggregate, GcStep};
    use crate::wasm::gc::{GcField, GcFieldAccess, GcFieldValue};
    let op = instruction.op();
    if !(if rewritten {
        is_raw(op)
    } else {
        raw_form(op).is_some() || is_raw(op)
    }) {
        return None;
    }
    let (aggregate, access) = GcStep::of(op)?.field()?;
    if GcField::from_tag(instruction.imm())?.value() != GcFieldValue::Wide {
        return None;
    }
    let write = access == GcFieldAccess::Write;
    let data = match (aggregate, write) {
        (Aggregate::Struct, true) => Register::from_raw(instruction.b()),
        (Aggregate::Array, true) => Register::from_raw(instruction.c()),
        (_, false) => Register::from_raw(instruction.a()),
    };
    Some(if write {
        Roles::Wide {
            uses: vec![data],
            definitions: vec![],
            neutral_uses: vec![],
        }
    } else {
        Roles::Wide {
            uses: vec![],
            definitions: vec![data],
            neutral_uses: vec![],
        }
    })
}
