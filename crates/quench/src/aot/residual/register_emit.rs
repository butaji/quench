//! The registers of a residual function (`emit`) as the closed frame's homes (`engine::closed::Homes`):
//! each register lives in the variable of its kind (`lower::Key`), in the representation the kind names.
//! Moves, constants, jumps and returns are the staged rows run over these homes (`closed::step`); the
//! residual keeps only where each register lives and realizes the control a row ends in.
use super::emit::Held;
use super::kinds::{RANK_INT32, RANK_NUMBER, RANK_OPTIONAL};
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::{self as code, frontend::FunctionBuilder, ir};
use quench_runtime::bytecode::WideInstruction;

#[path = "register_emit/control.rs"]
mod control;
#[path = "register_emit/homes.rs"]
mod homes;
#[path = "register_emit/slots.rs"]
mod slots;

pub(super) use slots::{
    counter_offset, grown_length_of, grown_values_of, read_slot, reload_headers, write_slot,
};

/// `undefined`'s word among objects (`Val::Nullish`, an array's hole); a loose read (`loosely`) takes it as `null`'s.
pub(super) use code::UNDEFINED_WORD;

/// Whether `instruction` reads its operands loosely, where `undefined` and `null` are one: a truthiness test, or a
/// loose equality.
fn loosely(instruction: WideInstruction) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    use quench_runtime::bytecode::Traits;
    instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
        || binary_operator_of(instruction).is_some_and(|operator| {
            operator == B::Equality as u32 || operator == B::Inequality as u32
        })
}

/// The binary operator `instruction` applies to its two operands (`operand_b`, `operand_c`), if it has one.
pub(super) fn binary_operator_of(instruction: WideInstruction) -> Option<u32> {
    use quench_runtime::bytecode::{FieldLayout, ImmediateRole, InstructionField};
    let op = instruction.op();
    if op.field_layout(InstructionField::A) == FieldLayout::BinaryOperator {
        Some(instruction.binary_operator_field())
    } else if op.immediate_role() == ImmediateRole::BinaryOperator {
        Some(instruction.binary_operator())
    } else {
        None
    }
}

/// `held`'s word and the representation it is in.
pub(super) fn rep_of(held: Held) -> (Option<ir::Value>, Rep) {
    match held {
        Held::Number(value, RANK_INT32) => (Some(value), Rep::Int32),
        Held::Number(value, RANK_OPTIONAL) => (Some(value), Rep::Optional),
        Held::Number(value, _) => (Some(value), Rep::Float64),
        Held::Pointer(value) => (Some(value), Rep::Word),
        Held::Boolean(value) => (Some(value), Rep::Byte),
        Held::Known | Held::Bytes(..) => (None, Rep::Static),
    }
}

/// The value `value` of representation `rep` as the residual holds it.
pub(super) fn held_of(value: ir::Value, rep: Rep) -> Held {
    match rep {
        Rep::Int32 => Held::Number(value, RANK_INT32),
        Rep::Float64 => Held::Number(value, RANK_NUMBER),
        Rep::Optional => Held::Number(value, RANK_OPTIONAL),
        Rep::Word => Held::Pointer(value),
        Rep::Byte => Held::Boolean(value),
        Rep::Static => Held::Known,
    }
}

/// `value` of rank `from` as rank `to`: wider, or narrower where a fact proved the narrower kind holds it (a relation
/// held of an int32 or `undefined`, which an absent value fails). An int32 widens to an int32-or-absent word by
/// sign extension, that word to a Number by its int32 or NaN (`closed_code::optional_number`); an absent word's low
/// half, and a NaN's saturated int32, is 0.
pub(super) fn widen(b: &mut FunctionBuilder<'_>, value: ir::Value, from: u8, to: u8) -> ir::Value {
    match (from, to) {
        (from, to) if from == to => value,
        (RANK_INT32, RANK_OPTIONAL) => code::sign_extended(b, value),
        (RANK_OPTIONAL, RANK_INT32) => code::truncated(b, value),
        (RANK_OPTIONAL, _) => code::optional_as_number(b, value),
        (_, RANK_OPTIONAL) => code::optional_of_number(b, value),
        (RANK_INT32, _) => code::widen(b, value),
        _ => code::narrow(b, value),
    }
}

/// The pcs `instruction` at `pc` passes control to, each once.
fn successors(pc: usize, instruction: WideInstruction) -> smallvec::SmallVec<[usize; 2]> {
    let mut targets = smallvec::SmallVec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        if !targets.contains(&next) {
            targets.push(next);
        }
    });
    targets
}

/// How many reached instructions of `code` enter each of its pcs (`Emitter::entries`), counted once per function rather
/// than by a walk of the code per question (`Emitter::enters_elsewhere`).
pub(super) fn entries(code: &[WideInstruction], states: &super::states::States) -> Vec<u32> {
    let mut entries = vec![0; code.len()];
    for (pc, instruction) in code
        .iter()
        .enumerate()
        .filter(|(pc, _)| states.reached(*pc))
    {
        for next in successors(pc, *instruction) {
            if let Some(count) = entries.get_mut(next) {
                *count += 1;
            }
        }
    }
    entries
}
