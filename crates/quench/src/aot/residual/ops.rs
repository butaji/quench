//! The value each residual instruction defines (`kinds::transfer`), and the numeric operators'
//! kinds, which the lowering emits by the same rules (`lower`).
use super::builtins;
use super::enumerate;
use super::held::Held;
use super::heap;
use super::integral;
use super::kinds;
use super::kinds::{
    constant, operand, register, Argc, Bound, Context, Intrinsic, Piece, Val, INT32, RANK_INT32,
};
use super::lower;
use super::overwritten;
use super::paths;
use super::reals;
use super::stdin_lines;
use super::trails::{self, LeTable};
use super::union;
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_layers::engine::closed::Absence;
use quench_runtime::bytecode::{
    ImmediateRole, Operand, OperandKind, Register, Traits, WideInstruction,
};
use quench_runtime::staged::meaning_residual::{
    is_argument_get_opcode, is_arguments_length_opcode, is_binary_opcode, is_get_field_opcode,
    is_get_index_opcode, is_inc_dec_opcode, is_load_const_opcode, is_load_this_opcode,
    is_move_opcode, is_unary_opcode,
};
use quench_runtime::staged::{
    numeric, Allocation, Domain, NegativeZero, NumberOperation, Operation, Overflow,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::math_function_rows;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise};
use std::borrow::Cow;
use std::sync::LazyLock;

#[path = "ops/arith.rs"]
mod arith;
#[path = "ops/binary.rs"]
mod binary;
#[path = "ops/call.rs"]
mod call;
#[path = "ops/compare.rs"]
mod compare;
#[path = "ops/elements.rs"]
mod elements;
#[path = "ops/fields.rs"]
mod fields;
#[path = "ops/frame.rs"]
mod frame;
#[path = "ops/intrinsics.rs"]
mod intrinsics;
#[path = "ops/narrow.rs"]
mod narrow;
#[path = "ops/operands.rs"]
mod operands;
#[path = "ops/text.rs"]
mod text;
#[path = "ops/unary.rs"]
mod unary;

pub(super) use arith::*;
pub(super) use binary::*;
pub(super) use call::*;
pub(super) use compare::*;
pub(super) use elements::*;
pub(super) use fields::*;
pub(super) use frame::*;
pub(super) use intrinsics::*;
pub(super) use narrow::*;
pub(super) use operands::*;
pub(super) use text::*;
pub(super) use unary::*;

/// The value `instruction` at `pc` defines in its result register.
pub(super) fn value(
    cx: &Context<'_>,
    (pc, performed): (usize, Option<&Operation<u64, ()>>),
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    match defined_early(cx, (pc, performed), instruction, state)? {
        Some(kind) => Ok(kind),
        None => defined_by_op(cx, pc, instruction, state, rels),
    }
}

/// The value an instruction defines without its opcode's row: a local slot's read, a ToNumeric, a dense `switch`'s
/// case slot, or an allocation. `None` for the rest, which `defined_by_op` reads.
fn defined_early(
    cx: &Context<'_>,
    (pc, performed): (usize, Option<&Operation<u64, ()>>),
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Option<Val>, String> {
    if is_local_load(instruction) {
        return local(cx, state, instruction).map(Some);
    }
    // ToNumeric of a number (a postfix update's old value) is the number, its kind kept.
    if let Some(source) = quench_runtime::staged::meaning_facts::to_numeric_source(performed) {
        return numeric_kind(register(state, source)?).map(Some);
    }
    // The case slot of a dense `switch` (`IntCaseIndex`): an int32 discriminant's slot among the labels, or the
    // no-match slot past them.
    if let Some(NumberOperation::IntCase(numeric::IntCaseOperation { source, count, .. })) =
        Operation::<u64, ()>::number_of(instruction)
    {
        return Ok(Some(match operand(cx, state, source)? {
            Val::Unset => Val::Unset,
            kind if kind.rank() == Some(RANK_INT32) => {
                Val::Int(IntRange::bounds(0, i64::from(count)).unwrap_or(IntRange::FULL))
            }
            other => return Err(format!("a switch on {other:?}")),
        }));
    }
    allocation(cx, pc, state, instruction)
}

/// Whether `instruction` reads a local slot, a frame's or its environment's (the catalog's slot-load columns).
fn is_local_load(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::FRAME_LOCAL_LOAD)
        || instruction.op().traits().has(Traits::ENV_LOCAL_LOAD)
}

/// The kind of ToNumeric of `kind`: a Number's own, a Number-or-`undefined` with no `null` as its binary64 (the same
/// word, `undefined` as NaN).
fn numeric_kind(kind: Val) -> Result<Val, String> {
    match kind {
        kind if kind.rank().is_some() => Ok(kind),
        Val::NumberOptional(false) => Ok(Val::Number),
        Val::Unset => Ok(Val::Unset),
        other => Err(format!("ToNumeric of {other:?}")),
    }
}

/// The value an allocation defines: an array literal is its site's words; an empty object literal an object of its
/// site's class (`Bodies::literals`); a concatenation of a window of parts (`a + b + c` of strings) its pieces, each
/// part's own (`pieces_of`).
fn allocation(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Option<Val>, String> {
    match Allocation::decode(instruction, &[]) {
        Some((_, Allocation::Array { .. } | Allocation::ConstArray { .. })) => {
            Ok(Some(Val::Array(cx.function, pc as u32)))
        }
        Some((_, Allocation::Concat { window })) => {
            let parts = (0..window.count)
                .map(|at| register(state, window.base + at))
                .collect::<Result<Vec<_>, _>>()?;
            if parts.contains(&Val::Unset) {
                return Ok(Some(Val::Unset));
            }
            let mut pieces = Vec::new();
            for (side, part) in parts.into_iter().enumerate() {
                let side = u8::try_from(side).map_err(|_| "a concatenation of too many parts")?;
                pieces.extend(pieces_of(pc, side, part)?);
            }
            Ok(Some(Val::Concat(pieces.into())))
        }
        Some((_, Allocation::Empty)) => cx
            .bodies
            .literal_class(cx.function, pc)
            .map(|class| Some(Val::Object(class)))
            .ok_or_else(|| "an object literal at no site".into()),
        _ => Ok(None),
    }
}

/// The value an instruction defines by its opcode's row: a constant, a move, a unary, a `++` or `--`, a binary, `this`,
/// `arguments.length`, an argument read, or a host read (`host_value`).
fn defined_by_op(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    Ok(match instruction.op() {
        _ if is_load_const_opcode(instruction) => {
            constant(cx.program, instruction.constant_index())
        }
        _ if is_move_opcode(instruction) => register(state, instruction.register_b())?,
        _ if is_unary_opcode(instruction) => unary(
            instruction.unary_operator(),
            register(state, instruction.register_b())?,
        )?,
        _ if is_inc_dec_opcode(instruction) => inc_dec(state, instruction)?,
        _ if is_binary_row(instruction) => binary(cx, pc, instruction, state)?,
        _ if is_load_this_opcode(instruction) => cx.this.clone(),
        _ if is_arguments_length_opcode(instruction) => arguments_length(cx)?,
        _ if is_argument_get_opcode(instruction) => argument_get(cx, state, instruction)?,
        _ => host_value(cx, pc, state, rels, instruction)?,
    })
}

/// Whether `instruction` is a binary operator's row: the generic one, or the specialized numeric rows (`NumericAdd`,
/// `NumericMultiply`), which are `Binary` of their operator.
fn is_binary_row(instruction: WideInstruction) -> bool {
    is_binary_opcode(instruction)
        || quench_runtime::staged::meaning::is_numeric_add(instruction)
        || quench_runtime::staged::meaning::is_numeric_multiply(instruction)
}


/// The value of a read of the host: a global name, a field of a host object, or an element of
/// `process.argv`.
fn host_value(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    match instruction.op() {
        _ if instruction.op().loads_name() => load_name(cx, instruction),
        _ if is_get_field_opcode(instruction) => {
            field(cx, pc, instruction, state).map(|value| held(cx, pc, instruction, value))
        }
        _ if is_get_index_opcode(instruction) => element(cx, pc, state, rels, instruction),
        _ if quench_runtime::staged::meaning_residual::is_for_in_start_opcode(instruction) => {
            super::enumerate::request(cx, pc, state, instruction)
        }
        _ if quench_runtime::staged::meaning::is_get_async_iterator(instruction) => {
            super::stdin_lines::async_iterator(&register(state, instruction.register_b())?)
        }
        op => Err(format!("the instruction {op:?}")),
    }
}
