//! Renaming a callee instruction over the caller's registers, for the unfolding.

use super::*;
use crate::bytecode::OperandRef;

/// `instruction` with each register `register` renames, a `this` field base made the `this`
/// register, and a jump target `target` renames; `None` for a field it cannot rename, or a
/// register with flags.
pub fn renamed(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    this: Register,
    target: &dyn Fn(u32) -> Option<u32>,
) -> Option<WideInstruction> {
    let op = instruction.op();
    let a = renamed_field(op, InstructionField::A, instruction.a(), register, this)?;
    let b = match op.field_layout(InstructionField::B) {
        // A window of registers its C field counts (a concatenation's pieces): renamed as one block, as a call's.
        FieldLayout::RegisterWindowBase => {
            renamed_window(Register::from_raw(instruction.b()), instruction.c(), register)?.raw()
        }
        _ => renamed_field(op, InstructionField::B, instruction.b(), register, this)?,
    };
    let c = match op.field_layout(InstructionField::C) {
        // A construction's arguments: its window (renamed as one block, as a call's) or its spread list.
        FieldLayout::ConstructArguments => match instruction.construct_arguments() {
            super::super::ConstructArguments::Registers(window) => {
                renamed_window(window.base, window.count, register)?.raw()
            }
            super::super::ConstructArguments::Array(list) => register(list).raw(),
        },
        _ => renamed_field(op, InstructionField::C, instruction.c(), register, this)?,
    };
    let imm = renamed_immediate(instruction, register, target)?;
    Some(WideInstruction::new(op, a, b, c, imm))
}

/// The raw value of one field of `op` with its registers renamed; `None` when the field cannot be renamed.
fn renamed_field(
    op: Op,
    field: InstructionField,
    raw: u16,
    register: &dyn Fn(Register) -> Register,
    this: Register,
) -> Option<u16> {
    Some(match op.field_layout(field) {
        FieldLayout::Unused
        | FieldLayout::BooleanFlag
        | FieldLayout::BinaryOperator
        | FieldLayout::CacheSiteIndex
        | FieldLayout::FieldLookupCacheSiteIndex
        | FieldLayout::RegisterCount => raw,
        // A counted loop's window: renamed as one block, as a call's.
        FieldLayout::LoopWindowBase => {
            renamed_window(Register::from_raw(raw), crate::bytecode::LOOP_WINDOW_LEN, register)?.raw()
        }
        FieldLayout::ResultRegister
        | FieldLayout::Register
        | FieldLayout::WriteRegister
        | FieldLayout::ReadWriteRegister => {
            (raw <= Operand::PAYLOAD_MASK).then_some(())?;
            register(Register::from_raw(raw)).raw()
        }
        FieldLayout::Operand | FieldLayout::NumericIndexOperand => renamed_operand(raw, register)?,
        FieldLayout::FieldBase => renamed_field_base(raw, register, this)?,
        _ => return None,
    })
}

/// The operand word `raw` with its register renamed; `None` for a field or local operand.
fn renamed_operand(raw: u16, register: &dyn Fn(Register) -> Register) -> Option<u16> {
    let operand = Operand(raw);
    match operand.decode()? {
        OperandRef::Register(source) => Some(Operand::register(register(source)).0),
        OperandRef::Constant(_) => Some(raw),
        OperandRef::Field(_) | OperandRef::Local(_) => None,
    }
}

/// The field base word `raw`, its register renamed, with `this` standing for the frame's receiver.
fn renamed_field_base(
    raw: u16,
    register: &dyn Fn(Register) -> Register,
    this: Register,
) -> Option<u16> {
    let base = FieldBase(raw);
    if base == FieldBase::THIS {
        Some(FieldBase::register(this).0)
    } else {
        Some(FieldBase::register(register(base.register_index()?)).0)
    }
}

/// The immediate of `instruction` with its jump target or call window renamed.
fn renamed_immediate(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    target: &dyn Fn(u32) -> Option<u32>,
) -> Option<u32> {
    let op = instruction.op();
    Some(match op.immediate_role() {
        ImmediateRole::JumpTarget => target(instruction.imm())?,
        _ if crate::staged::calls(op) => {
            let imm = instruction.imm();
            let count = ImmediateLayout::argument_count(imm);
            ImmediateLayout::call_immediate(
                renamed_window(ImmediateLayout::call_window_base(imm), count, register)?,
                count,
                ImmediateLayout::direct_eval(imm),
                ImmediateLayout::parameter_eval(imm),
            )
        }
        _ => instruction.imm(),
    })
}

/// The base of an argument window of `count` registers from `base` once renamed: a window renames as one block, each
/// of its registers to the one after the base's rename; `None` where the rename splits it. An empty window reads no
/// register, so it names none: its base is the first.
fn renamed_window(
    base: Register,
    count: u16,
    register: &dyn Fn(Register) -> Register,
) -> Option<Register> {
    if count == 0 {
        return Some(Register::from_raw(0));
    }
    let renamed_base = register(base);
    (0..count)
        .all(|offset| register(base.offset(offset)) == renamed_base.offset(offset))
        .then_some(renamed_base)
}
