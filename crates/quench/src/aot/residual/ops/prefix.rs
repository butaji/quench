//! The unary operators: `typeof` tests and `typeof`, `!`, `+`, `-` and `~`.
use super::values::pieces_of;
use super::*;

/// The value of a unary operator of `operand`: a `typeof` test the kind decides, else `unary_operator`.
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
    unary_operator(operator, operand)
}

/// A unary operator that is no `typeof` test: `typeof` of a kind that decides it, a string part, or `!` (`logical_not`).
/// The numeric operators are `numeric_unary`.
fn unary_operator(operator: u32, operand: Val) -> Result<Val, String> {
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
        (value, op) if op == U::LogicalNot as u32 => {
            logical_not(&value).ok_or_else(|| format!("unary operator {op} of {value:?}"))
        }
        (value, op) => numeric_unary(op, value),
    }
}

/// The value of a numeric unary operator (`+`, `-`, `~`) of `value`: a Number, an int32 complement, or the value itself.
fn numeric_unary(operator: u32, value: Val) -> Result<Val, String> {
    match (value, operator) {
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

/// `!x` where the kind decides the truthiness: a boolean the build knows. Of a boolean or an object that may be null, the
/// byte its truthiness row tests (`register_frame::logical_not`). `None` for any other kind.
fn logical_not(value: &Val) -> Option<Val> {
    match value.truth() {
        Some(truth) => Some(Val::Bool(!truth)),
        None if *value == Val::Boolean || value.is_pointer() => Some(Val::Boolean),
        None => None,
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
        | Val::MathFunction(_)
        | Val::Builtin(_)
        | Val::NumberMethod(_)
        | Val::CharCodeAt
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
