//! The comparison kinds: the answers an equality or a relation decides on its operands' kinds, and the rank a
//! comparison reads them at (`comparison`).
use super::*;

/// The comparison codes a residual jump keeps: the relations and the equalities, which on
/// Numbers agree whether strict or loose.
/// The answer of an equality the kinds decide without any value: `null` against a value never absent (a Number that is
/// an int or a binary64, never `undefined` nor an `Optional` that may hold it; a text; a boolean), and two texts the
/// build holds. Null equals only `null` and `undefined`, and two strings are equal where their units are, so `==` and
/// `===` answer alike; the relations convert `null` to 0 and are left to their own rows.
pub(in crate::aot::residual) fn decided_comparison(
    operator: u32,
    left: &Val,
    right: &Val,
) -> Option<bool> {
    let equal = [B::Equality, B::StrictEquality]
        .iter()
        .any(|op| *op as u32 == operator);
    let unequal = [B::Inequality, B::StrictInequality]
        .iter()
        .any(|op| *op as u32 == operator);
    if !equal && !unequal {
        return None;
    }
    let same = match (left, right) {
        (Val::Null, other) | (other, Val::Null) if never_absent(other) => false,
        (Val::Text(a), Val::Text(b)) => a.get() == b.get(),
        _ => return None,
    };
    Some(same != unequal)
}

/// Whether a kind's values are never `undefined` or `null`: a Number that is an int or a binary64, a text, a boolean.
fn never_absent(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Number
            | Val::Real(..)
            | Val::Integer(_)
            | Val::Int(_)
            | Val::Text(_)
            | Val::Concat(_)
            | Val::Bool(_)
            | Val::Boolean
    )
}

/// Whether a relation (`<`, `<=`, `>`, `>=`) compares `null` with a Number: ToNumber reads `null` as 0, so the
/// relation is the Number one with `null` an int32 zero (`numeric_pair`, `register_emit`).
pub(in crate::aot::residual) fn null_relation(operator: u32, left: &Val, right: &Val) -> bool {
    let relational = [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
    ]
    .iter()
    .any(|op| *op as u32 == operator);
    let number = |kind: &Val| {
        matches!(
            kind,
            Val::Number | Val::Real(..) | Val::Integer(_) | Val::Int(_)
        )
    };
    relational && matches!((left, right), (Val::Null, other) | (other, Val::Null) if number(other))
}

/// The equality operators, which tell `undefined` and `null` from a Number by identity.
pub(super) const EQUALITIES: [B; 4] = [
    B::StrictEquality,
    B::StrictInequality,
    B::Equality,
    B::Inequality,
];

/// How the operator of `instruction` reads its operands that may be absent (`closed::Absence`): an equality of two
/// such operands by the absence-aware equality, any other operator `null` as 0 where an operand may hold it, else
/// absent as NaN.
pub(in crate::aot::residual) fn absence(
    instruction: WideInstruction,
    operands: [&Val; 2],
) -> Absence {
    let equality = instruction.op().immediate_role() == ImmediateRole::BinaryOperator
        && EQUALITIES
            .iter()
            .any(|op| *op as u32 == instruction.binary_operator());
    let null = operands
        .iter()
        .any(|kind| matches!(kind, Val::NumberOptional(true) | Val::Optional(_, true)));
    match equality {
        true if operands.iter().all(|kind| kind.may_be_absent()) => Absence::Equal,
        false if null => Absence::NullZero,
        _ => Absence::Nan,
    }
}

/// The rank a comparison by `operator` reads `left` and `right` at (`compared_rank`), or why it reads them at none.
pub(in crate::aot::residual) fn comparison(
    operator: u32,
    left: &Val,
    right: &Val,
) -> Result<u8, String> {
    compared_rank(operator, left, right)
        .ok_or_else(|| format!("comparison operator {operator} of {left:?} and {right:?}"))
}

/// The rank a comparison by `operator` reads `left` and `right` at: their numeric kinds' wider, or an address's
/// (`heap::pointer_rank`); `None` where it compares them as neither.
pub(in crate::aot::residual) fn compared_rank(
    operator: u32,
    left: &Val,
    right: &Val,
) -> Option<u8> {
    if *left == Val::Unset || *right == Val::Unset {
        return Some(0);
    }
    if null_relation(operator, left, right) {
        let (left, right) = numeric_pair(operator, left, right);
        return left.rank().zip(right.rank()).map(|(a, b)| a.max(b));
    }
    if left.is_pointer()
        || right.is_pointer()
        || *left == Val::Undefined
        || *right == Val::Undefined
    {
        return super::heap::pointer_rank(operator, left, right);
    }
    let (left, right) = &numeric_pair(operator, left, right);
    let rank = left.rank().zip(right.rank()).map(|(a, b)| a.max(b))?;
    let known = [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    known
        .iter()
        .any(|op| *op as u32 == operator)
        .then_some(rank)
}
