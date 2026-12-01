//! Enum member values: TypeScript's constant evaluation, then one of two emits.
//! An enum whose members all fold becomes one object literal with fixed keys (a
//! stable shape, so member reads are field reads); any other enum keeps
//! TypeScript's incremental emit.

use oxc_ast::ast::*;
use rustc_hash::FxHashMap;

/// The bits of a bitwise shift count that JavaScript keeps (`x << y` shifts by `y & 31`).
const SHIFT_COUNT_MASK: i64 = 31;
/// The quote characters around a quoted string.
const QUOTES: usize = 2;
/// The first code point that must be escaped as `\uXXXX`: the control characters below it.
const FIRST_PRINTABLE_CODE_POINT: u32 = 0x20;

#[derive(Clone)]
pub(super) enum Value {
    Number(f64),
    String(String),
}

pub(super) enum Member {
    Constant(Value),
    /// A value only the run time knows.
    Computed(Computed),
}

pub(super) enum Computed {
    /// The enum's runtime initializer at this index of its initializer list.
    Initializer(usize),
    /// The previous member's value plus one, when that member's value is not constant.
    Successor(String),
}

pub(super) fn member_name(name: &TSEnumMemberName<'_>) -> Option<String> {
    match name {
        TSEnumMemberName::Identifier(identifier) => Some(identifier.name.to_string()),
        TSEnumMemberName::String(literal) | TSEnumMemberName::ComputedString(literal) => {
            Some(literal.value.to_string())
        }
        TSEnumMemberName::ComputedTemplateString(template) => {
            template.single_quasi().map(|quasi| quasi.to_string())
        }
    }
}

/// Fold `expression` against the members declared before it (`enum_name.X`,
/// `enum_name["X"]` and bare `X` all name a member).
pub(super) fn fold(
    expression: &Expression<'_>,
    enum_name: &str,
    known: &FxHashMap<String, Value>,
) -> Option<Value> {
    match expression.without_parentheses() {
        Expression::NumericLiteral(literal) => Some(Value::Number(literal.value)),
        Expression::StringLiteral(literal) => Some(Value::String(literal.value.to_string())),
        Expression::TemplateLiteral(template) => template
            .single_quasi()
            .map(|quasi| Value::String(quasi.to_string())),
        Expression::Identifier(identifier) => identifier_fold(identifier.name.as_str(), known),
        Expression::StaticMemberExpression(member) => static_member_fold(member, enum_name, known),
        Expression::ComputedMemberExpression(member) => {
            computed_member_fold(member, enum_name, known)
        }
        Expression::UnaryExpression(unary) => unary_fold(unary, enum_name, known),
        Expression::BinaryExpression(binary) => binary_fold(binary, enum_name, known),
        _ => None,
    }
}

/// A name's value: `Infinity` and `NaN`, else a member of the enum's own known names.
fn identifier_fold(name: &str, known: &FxHashMap<String, Value>) -> Option<Value> {
    match name {
        "Infinity" => Some(Value::Number(f64::INFINITY)),
        "NaN" => Some(Value::Number(f64::NAN)),
        name => known.get(name).cloned(),
    }
}

/// A member of the enum read by name: `E.A`.
fn static_member_fold(
    member: &StaticMemberExpression<'_>,
    enum_name: &str,
    known: &FxHashMap<String, Value>,
) -> Option<Value> {
    match &member.object {
        Expression::Identifier(object) if object.name == enum_name => {
            known.get(member.property.name.as_str()).cloned()
        }
        _ => None,
    }
}

/// A member of the enum read by a string key: `E["A"]`.
fn computed_member_fold(
    member: &ComputedMemberExpression<'_>,
    enum_name: &str,
    known: &FxHashMap<String, Value>,
) -> Option<Value> {
    match (&member.object, &member.expression) {
        (Expression::Identifier(object), Expression::StringLiteral(key))
            if object.name == enum_name =>
        {
            known.get(key.value.as_str()).cloned()
        }
        _ => None,
    }
}

fn number(
    expression: &Expression<'_>,
    enum_name: &str,
    known: &FxHashMap<String, Value>,
) -> Option<f64> {
    match fold(expression, enum_name, known)? {
        Value::Number(value) => Some(value),
        Value::String(_) => None,
    }
}

fn unary_fold(
    unary: &UnaryExpression<'_>,
    enum_name: &str,
    known: &FxHashMap<String, Value>,
) -> Option<Value> {
    let value = number(&unary.argument, enum_name, known)?;
    Some(Value::Number(match unary.operator {
        UnaryOperator::UnaryPlus => value,
        UnaryOperator::UnaryNegation => -value,
        UnaryOperator::BitwiseNot => f64::from(!crate::value::number_to_i32(value)),
        _ => return None,
    }))
}

fn binary_fold(
    binary: &BinaryExpression<'_>,
    enum_name: &str,
    known: &FxHashMap<String, Value>,
) -> Option<Value> {
    let left = fold(&binary.left, enum_name, known)?;
    let right = fold(&binary.right, enum_name, known)?;
    if binary.operator == BinaryOperator::Addition
        && let (Value::String(_), _) | (_, Value::String(_)) = (&left, &right)
    {
        return Some(Value::String(format!(
            "{}{}",
            display(&left)?,
            display(&right)?
        )));
    }
    let (Value::Number(a), Value::Number(b)) = (left, right) else {
        return None;
    };
    binary_number(binary.operator, a, b).map(Value::Number)
}

/// The number a binary operator computes from two numbers, None for an operator that is not
/// folded.
fn binary_number(operator: BinaryOperator, a: f64, b: f64) -> Option<f64> {
    Some(match operator {
        BinaryOperator::Addition => a + b,
        BinaryOperator::Subtraction => a - b,
        BinaryOperator::Multiplication => a * b,
        BinaryOperator::Division => a / b,
        BinaryOperator::Remainder => crate::vm::operations::number_remainder(a, b),
        BinaryOperator::Exponential => a.powf(b),
        BinaryOperator::BitwiseOR
        | BinaryOperator::BitwiseAnd
        | BinaryOperator::BitwiseXOR
        | BinaryOperator::ShiftLeft
        | BinaryOperator::ShiftRight
        | BinaryOperator::ShiftRightZeroFill => bitwise_number(operator, a, b)?,
        _ => return None,
    })
}

/// The number a bitwise operator or shift computes from two numbers, as int32 operands.
fn bitwise_number(operator: BinaryOperator, a: f64, b: f64) -> Option<f64> {
    let (ia, ib) = (
        crate::value::number_to_i32(a),
        crate::value::number_to_i32(b),
    );
    let shift = (b as i64 & SHIFT_COUNT_MASK) as u32;
    Some(match operator {
        BinaryOperator::BitwiseOR => f64::from(ia | ib),
        BinaryOperator::BitwiseAnd => f64::from(ia & ib),
        BinaryOperator::BitwiseXOR => f64::from(ia ^ ib),
        BinaryOperator::ShiftLeft => f64::from(ia.wrapping_shl(shift)),
        BinaryOperator::ShiftRight => f64::from(ia.wrapping_shr(shift)),
        BinaryOperator::ShiftRightZeroFill => f64::from((ia as u32).wrapping_shr(shift)),
        _ => return None,
    })
}

/// The JavaScript text of a folded value, when it is exact without runtime help
/// (safe integers; other numbers keep TypeScript's runtime emit).
pub(super) fn display(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) if !(*number == 0.0 && number.is_sign_negative()) => {
            crate::vm::operations::safe_integer(*number).map(|integer| integer.to_string())
        }
        Value::Number(_) => None,
        Value::String(text) => Some(text.clone()),
    }
}

pub(super) fn quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + QUOTES);
    quoted.push('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            character
                if (character as u32) < FIRST_PRINTABLE_CODE_POINT
                    || matches!(character, '\u{2028}' | '\u{2029}') =>
            {
                quoted.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}
