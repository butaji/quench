//! Binary operators: a numeric operator's value, a string `+`, and the string parts a concatenation adds.
use super::*;

/// A binary operator's value: numeric arithmetic, or a string built by `+`.
pub(super) fn binary(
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
    if compared_rank(operator, &left, &right).is_some() {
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
    concatenation(pc, operator, left, right)
}

/// The string `+` at `pc` builds of `left` and `right`, where ToPrimitive leaves a string on a side; else it adds
/// (`undefined + 1` is NaN), which the build does not hold.
fn concatenation(pc: usize, operator: u32, left: Val, right: Val) -> Result<Val, String> {
    let stringy = |kind: &Val| {
        matches!(
            kind,
            Val::Text(_) | Val::Concat(_) | Val::Str | Val::Argument | Val::Bytes | Val::Failure
        )
    };
    if operator != B::Addition as u32 || !(stringy(&left) || stringy(&right)) {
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
        Val::Text(text) => vec![Piece::Text(text.get())],
        Val::Concat(pieces) => pieces.get().to_vec(),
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
