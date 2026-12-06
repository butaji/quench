//! The operand kinds a binary operator reads its operands as (`numeric`, `numeric_pair`), and the constants they name.
use super::*;

/// The kind binary operator `operator` reads an operand of kind `kind` as: a Date's time value, a Number, where the
/// operator converts it with hint number (ToPrimitive calls the Date's `valueOf`): every operator but `+` (whose
/// hint is default: a Date's string) and the equalities (which compare a Date as the object it is).
pub(in crate::aot::residual) fn numeric(operator: u32, kind: &Val) -> Val {
    let by_identity = [
        B::Addition,
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    match kind {
        Val::Date if !by_identity.iter().any(|op| *op as u32 == operator) => Val::Number,
        // A text the build holds, read by an arithmetic operator, is its StringToNumber (`text_number`).
        Val::Text(text) if reads_text_as_number(operator) => {
            text_number(&text.get()).map_or_else(|| kind.clone(), super::kinds::number_kind)
        }
        // An int32 or `undefined` (NaN) as an operator that reads `undefined` as NaN reads it (`Val::Optional`); a
        // binary64 Number-or-absent holds `null` apart (`closed_code::NULL_NUMBER`), which the row reads as 0
        // (`absence`).
        Val::Optional(..) | Val::NumberOptional(_)
            if !by_identity.iter().any(|op| *op as u32 == operator) =>
        {
            Val::Number
        }
        kind => kind.clone(),
    }
}

/// Whether binary operator `operator` reads each operand by ToNumber whatever the other is: arithmetic other than `+`.
pub(in crate::aot::residual) fn reads_text_as_number(operator: u32) -> bool {
    [
        B::Subtraction,
        B::Multiplication,
        B::Division,
        B::Remainder,
        B::Exponential,
        B::ShiftLeft,
        B::ShiftRight,
        B::ShiftRightZeroFill,
        B::BitwiseOR,
        B::BitwiseXOR,
        B::BitwiseAnd,
    ]
    .iter()
    .any(|op| *op as u32 == operator)
}

/// StringToNumber of the text `text` the build holds; `None` past ASCII, which the build does not fold.
pub(in crate::aot::residual) fn text_number(text: &str) -> Option<f64> {
    quench_runtime::vm::number::ascii_string_number(text)
}

/// The kinds binary operator `operator` reads its two operands as (`numeric`), where `+` of an int32 or `undefined`
/// (`Val::Optional`) and a Number is a Number too: with no string or object on either side, ToPrimitive leaves both
/// as they are and `+` adds (`undefined` NaN). An equality of an int32-or-absent and a Number is the binary64
/// comparison too: `undefined` and `null` equal no Number, strictly or loosely, as their NaN equals none.
/// The kinds binary operator `operator` reads its two operands as (`numeric`), where `+` of an int32 or `undefined`
/// (`Val::Optional`) and a Number is a Number too: with no string or object on either side, ToPrimitive leaves both
/// as they are and `+` adds (`undefined` NaN). An equality of an int32-or-absent and a Number is the binary64
/// comparison too: `undefined` and `null` equal no Number, strictly or loosely, as their NaN equals none.
pub(in crate::aot::residual) fn numeric_pair(operator: u32, left: &Val, right: &Val) -> (Val, Val) {
    // A relation's `null` is the int32 zero ToNumber reads it as (`null_relation`).
    if null_relation(operator, left, right) {
        let zero = Val::Int(IntRange::singleton(0));
        let convert = |kind: &Val| {
            if *kind == Val::Null {
                zero.clone()
            } else {
                kind.clone()
            }
        };
        return (convert(left), convert(right));
    }
    let (left, right) = (numeric(operator, left), numeric(operator, right));
    (
        as_number(operator, left.clone(), &right),
        as_number(operator, right.clone(), &left),
    )
}

/// `kind` as binary `operator` reads it beside `other`: a Number where `adds` or `equals` holds, else `kind` itself.
fn as_number(operator: u32, kind: Val, other: &Val) -> Val {
    if adds(operator, &kind, other) || equals(operator, &kind, other) {
        Val::Number
    } else {
        kind
    }
}

/// Whether `+` reads an absent `kind` beside `other` as a Number: no Date beside it, and ToNumber of it a Number.
fn adds(operator: u32, kind: &Val, other: &Val) -> bool {
    operator == B::Addition as u32
        && kind.may_be_absent()
        && !matches!(other, Val::Date)
        && numeric(B::Subtraction as u32, other).rank().is_some()
}

/// Whether an equality reads an absent `kind` beside `other` as a Number: `other` a Number or absent too.
fn equals(operator: u32, kind: &Val, other: &Val) -> bool {
    EQUALITIES.iter().any(|op| *op as u32 == operator)
        && kind.may_be_absent()
        && (other.rank().is_some() || other.may_be_absent())
}

/// The constant number `operand` names, if it is one.
pub(in crate::aot::residual) fn constant_number(cx: &Context<'_>, operand: Operand) -> Option<f64> {
    match (
        operand.kind(),
        cx.program.constants.get(usize::from(operand.payload())),
    ) {
        (Some(OperandKind::Constant), Some(quench_runtime::bytecode::Constant::Number(number))) => {
            Some(*number)
        }
        _ => None,
    }
}
