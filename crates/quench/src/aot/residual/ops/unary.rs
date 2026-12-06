//! Unary operators: `typeof`, `!`, `+`, `-` and `~`, and the `++` and `--` steps (`inc_dec`).
use super::*;

/// The kind `++` or `--` defines: an int32 where the operand's range keeps the step inside int32's (a
/// branch's bound below another int32, a narrow integer), else a Number.
pub(in crate::aot::residual) fn inc_dec(
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let one = IntRange::singleton(1);
    Ok(
        match (
            register(state, instruction.register_b())?,
            instruction.boolean_flag(),
        ) {
            (kind @ (Val::Int(_) | Val::Below(..) | Val::Length(_)), Some(decrement)) => match {
                let range = kind.range().unwrap_or(IntRange::FULL);
                if decrement {
                    range.subtract(one)
                } else {
                    range.add(one)
                }
            } {
                Some(stepped) if stepped.fits_int32() => Val::Int(stepped),
                _ => integer_step(kind.range().unwrap_or(IntRange::FULL), decrement),
            },
            (Val::Integer(range), Some(decrement)) => integer_step(range, decrement),
            // A Number-or-`undefined` with no `null` steps as its binary64: `undefined`'s NaN steps to NaN, as
            // ToNumeric(undefined) + 1 is.
            (Val::Number | Val::Real(..) | Val::NumberOptional(false), Some(_)) => Val::Number,
            (Val::Unset, _) => Val::Unset,
            (other, _) => return Err(format!("an update of {other:?}")),
        },
    )
}

/// An update's integer result past int32, as an `Integer`: a binary64 step of an `Integer` rounds to one
/// (`integral::arithmetic`), so a counter's range settles where rounding stops it instead of leaving the integers.
fn integer_step(range: IntRange, decrement: bool) -> Val {
    let operation = if decrement {
        NumberArithmetic::Subtract
    } else {
        NumberArithmetic::Add
    };
    integral::arithmetic(operation, range, IntRange::singleton(1)).map_or(Val::Number, Val::Integer)
}
/// The value a unary `operator` defines of `operand`: a `typeof` test, else the operator's own value (`unary_value`).
pub(super) fn unary(operator: u32, operand: Val) -> Result<Val, String> {
    // `typeof x === name` of a kind that decides its `typeof`: a boolean the build knows.
    if let Some((index, negated)) = quench_runtime::bytecode::typeof_test(operator) {
        if operand == Val::Unset {
            return Ok(Val::Unset);
        }
        let name = typeof_name(&operand).ok_or_else(|| format!("typeof of {operand:?}"))?;
        return Ok(Val::Bool(
            (quench_runtime::bytecode::TYPEOF_NAMES[index] == name) != negated,
        ));
    }
    unary_value(operator, operand)
}

/// The value of a unary `operator` other than a `typeof` test: `typeof`, a string part, `!`, else a numeric operator.
fn unary_value(operator: u32, operand: Val) -> Result<Val, String> {
    match (operand, operator) {
        (Val::Unset, _) => Ok(Val::Unset),
        // `typeof` of a kind that decides it: the text, which the build holds whole.
        (value, op) if op == U::Typeof as u32 => typeof_name(&value)
            .map(|name| Val::Text(name.into()))
            .ok_or_else(|| format!("typeof of {value:?}")),
        // A string chain's or a template's part: the part itself where ToString of it runs no guest code (a
        // primitive, which its piece converts where the concatenation is written).
        (value, op)
            if (op == quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING
                || op == quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE)
                && pieces_of(0, 0, value.clone()).is_ok() =>
        {
            Ok(value)
        }
        (value, op) if op == U::LogicalNot as u32 => logical_not(value, op),
        (value, op) => numeric_unary(value, op),
    }
}

/// `!x`: a boolean the build knows where the kind decides its truthiness; of a boolean or an object that may be null,
/// the byte its truthiness row tests (`register_frame::logical_not`).
fn logical_not(value: Val, op: u32) -> Result<Val, String> {
    match value.truth() {
        Some(truth) => Ok(Val::Bool(!truth)),
        None if value == Val::Boolean || value.is_pointer() => Ok(Val::Boolean),
        None => Err(format!("unary operator {op} of {value:?}")),
    }
}

/// The value of a unary `+`, `-` or `~` of `value`: a Number, the operand's own kind where it is one already, or an
/// int32 over its range.
fn numeric_unary(value: Val, op: u32) -> Result<Val, String> {
    match (value, op) {
        (Val::Argument, op) if op == U::UnaryPlus as u32 => Ok(Val::Number),
        (value, op) if op == U::UnaryPlus as u32 && value.rank().is_some() => Ok(value),
        // `-undefined` is NaN, a Number, as `-` of an `undefined` element's NaN is (`NumberOptional`'s own read).
        (value, op) if op == U::UnaryNegation as u32 && value.numeric_or_undefined() => {
            Ok(Val::Number)
        }
        // `~` of an int32 is an int32 (ToInt32 is the identity on it): `-x - 1` over its range.
        (value, op)
            if op == U::BitwiseNot as u32
                && value.rank() == Some(RANK_INT32)
                && !matches!(value, Val::Wrapped(_)) =>
        {
            let range = value.range().unwrap_or(IntRange::FULL);
            Ok(IntRange::bounds(-range.max - 1, -range.min - 1).map_or(INT32, Val::Int))
        }
        (value, op) => Err(format!("unary operator {op} of {value:?}")),
    }
}

/// The name `typeof` yields for a value of `kind`, where the kind decides it.
fn typeof_name(kind: &Val) -> Option<&'static str> {
    Some(match kind {
        Val::Undefined => "undefined",
        Val::Boolean | Val::Bool(_) => "boolean",
        Val::Text(_) | Val::Concat(_) | Val::Argument | Val::Bytes | Val::Str => "string",
        Val::Closure(_)
        | Val::Bound(_)
        | Val::Closures(_, false)
        | Val::Push(_)
        | Val::Pop(_)
        | Val::Join(_)
        | Val::Log
        | Val::LogBind
        | Val::MathFunction(_)
        | Val::Builtin(_)
        | Val::NumberMethod(_)
        | Val::CharCodeAt
        | Val::CharAt
        | Val::Substr
        | Val::Invoke(_)
        | Val::Apply(_)
        | Val::Constructor(_) => "function",
        kind if kind.rank().is_some() => "number",
        kind if kind.class().is_some() || kind.objects().is_some() => "object",
        Val::Null
        | Val::Array(..)
        | Val::Arrays(_)
        | Val::Prototype(_)
        | Val::Process
        | Val::Math
        | Val::Date
        | Val::Failure
        | Val::Console => "object",
        _ => return None,
    })
}
