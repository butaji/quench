//! The value each instruction defines, by its row: a numeric row's, an allocation's, an operator's, a frame read's.
use super::arithmetic::{inc_dec, number};
use super::calls::{argument_get, arguments_length};
use super::elements::element;
use super::fields::{field, held};
use super::globals::load_name;
use super::operators::{comparison, constant_number, numeric_pair};
use super::prefix::unary;
use super::*;
use quench_runtime::staged::numeric::{IntCaseOperation, ToNumericOperation};

/// The value `instruction` at `pc` defines in its result register.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: matches each value opcode by hand to pick its residual form, deciding the value meaning here.
// Delete by: a residual emit projection per row, through the emit driver in compiled/emit_machine, should replace this match.
pub(crate) fn value(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    // A read of a local slot, a frame's or its environment's (the catalog's slot-load columns).
    if instruction.op().traits().has(Traits::FRAME_LOCAL_LOAD)
        || instruction.op().traits().has(Traits::ENV_LOCAL_LOAD)
    {
        return local(cx, state, instruction);
    }
    match defined_value(cx, pc, instruction, state)? {
        Some(value) => Ok(value),
        None => host_value(cx, pc, state, rels, instruction),
    }
}

/// The value an instruction defines from its own row: a numeric row's, an allocation's, an operator's, or a frame
/// read's. `None` for a host read (`host_value`).
fn defined_value(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Option<Val>, String> {
    if let Some(value) = number_op_value(cx, state, instruction)? {
        return Ok(Some(value));
    }
    if let Some(value) = allocation_value(cx, pc, instruction, state)? {
        return Ok(Some(value));
    }
    if let Some(value) = computed_value(cx, pc, instruction, state)? {
        return Ok(Some(value));
    }
    frame_value(cx, state, instruction)
}

/// The value a numeric row defines: `ToNumeric` of a number, and a dense `switch`'s case slot (`IntCaseIndex`).
fn number_op_value(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Option<Val>, String> {
    match quench_runtime::staged::Operation::<u64, ()>::number_of(instruction) {
        // ToNumeric of a number (a postfix update's old value) is the number, its kind kept.
        Some(NumberOperation::ToNumeric(ToNumericOperation { source, .. })) => {
            to_numeric(register(state, source)?).map(Some)
        }
        // The case slot of a dense `switch` (`IntCaseIndex`): an int32 discriminant's slot among the labels, or the
        // no-match slot past them.
        Some(NumberOperation::IntCase(IntCaseOperation { source, count, .. })) => {
            case_slot(operand(cx, state, source)?, count).map(Some)
        }
        _ => Ok(None),
    }
}

/// ToNumeric of a value a numeric row reads: a number is itself, its kind kept; a value no round has solved stays unsolved.
fn to_numeric(kind: Val) -> Result<Val, String> {
    match kind {
        kind if kind.rank().is_some() => Ok(kind),
        Val::Unset => Ok(Val::Unset),
        other => Err(format!("ToNumeric of {other:?}")),
    }
}

/// The case slot of a dense `switch` over `count` labels (`IntCaseIndex`) of the discriminant `kind`: an int32 discriminant's
/// slot among the labels, or the no-match slot `count` past them.
fn case_slot(kind: Val, count: u16) -> Result<Val, String> {
    match kind {
        Val::Unset => Ok(Val::Unset),
        kind if kind.rank() == Some(RANK_INT32) => Ok(Val::Int(
            IntRange::bounds(0, i64::from(count)).unwrap_or(IntRange::FULL),
        )),
        other => Err(format!("a switch on {other:?}")),
    }
}

/// The value an allocation defines: an array literal's words, a concatenation's pieces, an object literal's class. `None`
/// for an instruction that allocates nothing.
fn allocation_value(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Option<Val>, String> {
    match Allocation::decode(instruction, &[]) {
        Some((_, Allocation::Array { .. } | Allocation::ConstArray { .. })) => {
            Ok(Some(Val::Array(cx.function, pc as u32)))
        }
        // A concatenation of a window of parts (`a + b + c` of strings): its pieces, each part's own (`pieces_of`).
        Some((_, Allocation::Concat { window })) => {
            let parts = (0..window.count)
                .map(|at| register(state, window.base + at))
                .collect::<Result<Vec<_>, _>>()?;
            if parts.contains(&Val::Unset) {
                return Ok(Some(Val::Unset));
            }
            concatenation(pc, parts).map(Some)
        }
        // An empty object literal is an object of its site's class (`Bodies::literals`).
        Some((_, Allocation::Empty)) => cx
            .bodies
            .literal_class(cx.function, pc)
            .map(Val::Object)
            .ok_or_else(|| "an object literal at no site".into())
            .map(Some),
        _ => Ok(None),
    }
}

/// The concatenation of `parts`, the operands of the `+` at `pc`: each part's pieces (`pieces_of`), at the side it is.
fn concatenation(pc: usize, parts: Vec<Val>) -> Result<Val, String> {
    let mut pieces = Vec::new();
    for (side, part) in parts.into_iter().enumerate() {
        let side = u8::try_from(side).map_err(|_| "a concatenation of too many parts")?;
        pieces.extend(pieces_of(pc, side, part)?);
    }
    Ok(Val::Concat(pieces.into()))
}

/// The value an operator row defines from its operands: a unary, `++`/`--`, or binary (numeric or `+`) operator.
fn computed_value(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Option<Val>, String> {
    match instruction.op() {
        _ if is_unary_opcode(instruction) => register(state, instruction.register_b())
            .and_then(|kind| unary(instruction.unary_operator(), kind))
            .map(Some),
        _ if is_inc_dec_opcode(instruction) => inc_dec(state, instruction).map(Some),
        _ if is_binary_opcode(instruction) => binary(cx, pc, instruction, state).map(Some),
        // The specialized numeric rows (`NumericAdd`, `NumericMultiply`) are `Binary` of their operator.
        _ if quench_runtime::staged::meaning::is_numeric_add(instruction)
            || quench_runtime::staged::meaning::is_numeric_multiply(instruction) =>
        {
            binary(cx, pc, instruction, state).map(Some)
        }
        _ => Ok(None),
    }
}

/// The value a frame or the constants define: a constant, a copied register, `this`, or the arguments the function is
/// called with. `None` for any other instruction.
fn frame_value(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Option<Val>, String> {
    match instruction.op() {
        _ if is_load_const_opcode(instruction) => {
            Ok(Some(constant(cx.program, instruction.constant_index())))
        }
        _ if is_move_opcode(instruction) => register(state, instruction.register_b()).map(Some),
        _ if is_load_this_opcode(instruction) => Ok(Some(cx.this.clone())),
        _ if is_arguments_length_opcode(instruction) => arguments_length(cx).map(Some),
        _ if is_argument_get_opcode(instruction) => argument_get(cx, state, instruction).map(Some),
        _ => Ok(None),
    }
}

/// The value of a local, which the frame holds past its registers.
fn local(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    // A shared record's slot holds what any store wrote, its closures' too: the join of every store to it.
    if instruction.op().traits().has(Traits::ENV_LOCAL_LOAD)
        && cx.facts.boxed.contains(cx.function as usize)
    {
        return Ok(cx
            .facts
            .env
            .get(cx.function as usize)
            .and_then(|locals| locals.get(slot))
            .cloned()
            .unwrap_or(Val::Unset));
    }
    state
        .get(cx.registers + slot)
        .cloned()
        .ok_or_else(|| "a local past the frame".into())
}

/// The value of a read of the host: a global name, a field of a host object, or an element of
/// `process.argv`.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: matches LoadName, GetField, LoadCapture and GetIndex by hand to route host reads in the residual.
// Delete by: each staged row should answer its own host read; a reads query on the staged row in staged/effects.rs replaces the match.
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
            field(cx, instruction, state).map(|value| held(cx, pc, instruction, value))
        }
        _ if is_get_index_opcode(instruction) => element(cx, pc, state, rels, instruction),
        _ if quench_runtime::staged::meaning::is_get_async_iterator(instruction) => {
            stdin_lines::async_iterator(&register(state, instruction.register_b())?)
        }
        op => Err(format!("the instruction {op:?}")),
    }
}

/// A binary operator's value: numeric arithmetic, or a string built by `+`.
fn binary(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Val, String> {
    let (left, right) = (
        operand(cx, state, instruction.operand_b())?,
        operand(cx, state, instruction.operand_c())?,
    );
    let operator = instruction.binary_operator();
    // A value no round has solved yet (a call before its callee's return is known).
    if left == Val::Unset || right == Val::Unset {
        return Ok(Val::Unset);
    }
    let (left, right) = numeric_pair(operator, &left, &right);
    // A comparison of words `comparison` reads (numbers, or addresses and `undefined`) is a Boolean.
    if comparison(operator, &left, &right).is_ok() {
        return Ok(Val::Boolean);
    }
    if left.rank().is_some() && right.rank().is_some() {
        let constants = [
            constant_number(cx, instruction.operand_b()),
            constant_number(cx, instruction.operand_c()),
        ];
        let truncated = cx.bodies.truncated(cx.function, pc);
        return number(instruction, (&left, &right), constants, truncated)
            .map(|(_, kind)| kind)
            .ok_or_else(|| format!("binary operator {operator}"));
    }
    if operator != B::Addition as u32 {
        return Err(format!(
            "binary operator {operator} of {left:?} and {right:?}"
        ));
    }
    let mut pieces = pieces_of(pc, 0, left)?;
    pieces.extend(pieces_of(pc, 1, right)?);
    Ok(Val::Concat(pieces.into()))
}

/// The parts `value`, the `+` at `pc`'s operand `side` (0 left, 1 right), adds to its string.
pub(super) fn pieces_of(pc: usize, side: u8, value: Val) -> Result<Vec<Piece>, String> {
    Ok(match value {
        Val::Text(text) => vec![Piece::Text(text)],
        Val::Concat(pieces) => pieces.to_vec(),
        Val::Undefined => vec![Piece::Text("undefined".into())],
        Val::Int(_)
        | Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Length(_)
        | Val::Below(..)
        | Val::Argument
        | Val::Optional(..)
        | Val::NumberOptional(_)
        | Val::Bytes => {
            vec![Piece::Value {
                pc: pc as u32,
                side,
                kind: value,
            }]
        }
        // An error's ToString (`Error.prototype.toString`): its text, built where the concatenation captures it
        // (`Emitter::error_text`). A string value: its bytes past its length word (`Emitter::capture`).
        Val::Str | Val::Failure => vec![Piece::Value {
            pc: pc as u32,
            side,
            kind: Val::Bytes,
        }],
        other => return Err(format!("a string of {other:?}")),
    })
}
