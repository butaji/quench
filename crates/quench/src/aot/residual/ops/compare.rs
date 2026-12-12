//! Comparison operators: the decided outcomes of `===`, `<` and their kin over the kinds.
use super::*;

/// The comparison codes a residual jump keeps: the relations and the equalities, which on
/// Numbers agree whether strict or loose.
/// The answer of an equality the kinds decide without any value: `null` against a value never absent (a Number that is
/// an int or a binary64, never `undefined` nor an `Optional` that may hold it; a text; a boolean), two texts the
/// build holds, and two int32s whose ranges decide it. Null equals only `null` and `undefined`, and two strings are equal where their units are, so `==` and
/// `===` answer alike; the relations convert `null` to 0 and are left to their own rows.
pub(in crate::aot::residual) fn decided_comparison(
    operator: u32,
    left: &Val,
    right: &Val,
) -> Option<bool> {
    let Some((strict, negated)) = equality(operator) else {
        return undefined_relation(operator, left, right);
    };
    let same = same_value(strict, left, right)?;
    Some(same != negated)
}

/// Whether an equality by `operator` is strict and whether it is negated (`Comparison::of_operator`): Lua's value
/// equality is strict, as the runtime's relation canonicalizes it, past the `__eq` of two objects, which
/// `same_value` never decides.
fn equality(operator: u32) -> Option<(bool, bool)> {
    match quench_runtime::staged::Comparison::of_operator(operator) {
        quench_runtime::staged::Comparison::Equality { strict, negated } => Some((strict, negated)),
        quench_runtime::staged::Comparison::ValueEquality { negated } => Some((true, negated)),
        _ => None,
    }
}

/// A relation of `undefined` with a Number holds for no value: `undefined` is NaN to ToNumber, so `false`.
fn undefined_relation(operator: u32, left: &Val, right: &Val) -> Option<bool> {
    let undefined_number = matches!((left, right), (Val::Undefined, other) | (other, Val::Undefined)
        if is_number(other) || *other == Val::Undefined);
    (undefined_number && relational(operator)).then_some(false)
}

/// Whether two operands are the same value under a `strict` or loose equality, where their kinds decide it (`None`
/// where they do not).
fn same_value(strict: bool, left: &Val, right: &Val) -> Option<bool> {
    if let Some(same) = absent_same(strict, left, right) {
        return Some(same);
    }
    Some(match (left, right) {
        (Val::Text(a), Val::Text(b)) => a.get() == b.get(),
        (Val::Bool(a), Val::Bool(b)) => a == b,
        // A value is strictly equal to no value of another type.
        (left, right)
            if strict
                && super::super::types::types(left)
                    .zip(super::super::types::types(right))
                    .is_some_and(|(a, b)| a & b == 0) =>
        {
            false
        }
        // Two int32s (never NaN) are unequal where their ranges are disjoint, equal where both are one int.
        (Val::Int(a), Val::Int(b)) if a.max < b.min || b.max < a.min => false,
        (Val::Int(a), Val::Int(b)) if a.min == a.max && a == b => true,
        _ => return None,
    })
}

/// Whether an absent operand is the same value as the other: `null` and `undefined` are each one value, loosely equal
/// to each other, and equal to no value never absent.
fn absent_same(strict: bool, left: &Val, right: &Val) -> Option<bool> {
    match (left, right) {
        (Val::Null | Val::Undefined, Val::Null | Val::Undefined) => Some(!strict || left == right),
        (Val::Null | Val::Undefined, other) | (other, Val::Null | Val::Undefined)
            if super::super::types::never_absent(other) =>
        {
            Some(false)
        }
        _ => None,
    }
}

/// Whether `operator` holds where its operands are equal (`==`, `===`).
pub(in crate::aot::residual) fn affirms_equality(operator: u32) -> bool {
    [B::Equality, B::StrictEquality]
        .iter()
        .any(|op| *op as u32 == operator)
}

/// Whether `operator` is an equality of two strings the build does not decide (`decided_comparison` decides two texts
/// it holds), one of which may be absent (`Val::NullishStr`, unequal to every string): their string values are
/// compared by unit, never by address, and `==` and `===` answer alike.
pub(in crate::aot::residual) fn string_equality(operator: u32, left: &Val, right: &Val) -> bool {
    let string =
        |kind: &Val, other: &Val| kind.string() || (*kind == Val::NullishStr && other.string());
    EQUALITIES.iter().any(|op| *op as u32 == operator)
        && string(left, right)
        && string(right, left)
        && !matches!((left, right), (Val::Text(_), Val::Text(_)))
}

/// Whether `operator` is a relation (`<`, `<=`, `>`, `>=`) of two strings: the order of their units
/// (`lower::Edge::StringsOrder`) against 0 answers it.
pub(in crate::aot::residual) fn string_order(operator: u32, left: &Val, right: &Val) -> bool {
    relational(operator) && left.string() && right.string()
}

/// Whether a comparison jump by `operator` is answered by a test of its operands' values rather than a row: an
/// equality of strings, a relation of strings, an absence test, an identity of dynamic words (`dynamic::identity`), or an `instanceof`
/// a word's tag answers (`tag_test`).
pub(in crate::aot::residual) fn tested_by_value(
    facts: &Facts,
    operator: u32,
    left: &Val,
    right: &Val,
) -> bool {
    string_equality(operator, left, right)
        || string_order(operator, left, right)
        || absence_test(operator, left, right)
        || boolean_equality(operator, left, right).is_some()
        || super::super::dynamic::identity(operator, left, right).is_some()
        || tag_test(facts, operator, left, right).is_some()
        || super::super::instance::by_class(facts, operator, left, right).is_some()
}

/// The constant an equality by `operator` compares a boolean with (`true` or `false`), where one side is a boolean the
/// build does not hold: its byte answers it.
pub(in crate::aot::residual) fn boolean_equality(
    operator: u32,
    left: &Val,
    right: &Val,
) -> Option<bool> {
    let ((Val::Boolean, Val::Bool(known)) | (Val::Bool(known), Val::Boolean)) = (left, right)
    else {
        return None;
    };
    EQUALITIES
        .iter()
        .any(|op| *op as u32 == operator)
        .then_some(*known)
}

/// The tag whose address a word holds exactly where an `instanceof` by `operator` holds (`instance::Instance::Tagged`).
pub(in crate::aot::residual) fn tag_test(
    facts: &Facts,
    operator: u32,
    left: &Val,
    right: &Val,
) -> Option<i64> {
    match super::super::instance::instance(facts, operator, left, right)? {
        super::super::instance::Instance::Tagged(tag) => Some(tag),
        super::super::instance::Instance::Decided(_) => None,
    }
}

/// The answer of a comparison by `operator` of `left` and `right` that their kinds decide (`decided_comparison`), an
/// `instanceof` the classes of an object decide included (`instance::instance`).
pub(in crate::aot::residual) fn decided(
    facts: &Facts,
    operator: u32,
    left: &Val,
    right: &Val,
) -> Option<bool> {
    decided_comparison(operator, left, right)
        .or_else(|| super::super::instance::decided(facts, operator, left, right))
}

/// Whether `operator` is a loose equality of an int32-or-absent value (`Val::Optional`) with `null`: whether the value
/// is absent, `null` and `undefined` alike, read off its word (`closed_code::optional_present`).
pub(in crate::aot::residual) fn absence_test(operator: u32, left: &Val, right: &Val) -> bool {
    [B::Equality, B::Inequality]
        .iter()
        .any(|op| *op as u32 == operator)
        && matches!(
            (left, right),
            (Val::Optional(..), Val::Null) | (Val::Null, Val::Optional(..))
        )
}

/// Whether `operator` is a strict (in)equality, which compares values of two types as unequal.
pub(in crate::aot::residual) fn strict(operator: u32) -> bool {
    operator == B::StrictEquality as u32 || operator == B::StrictInequality as u32
}

/// Whether a relation (`<`, `<=`, `>`, `>=`) compares `null` with a Number: ToNumber reads `null` as 0, so the
/// relation is the Number one with `null` an int32 zero (`numeric_pair`, `register_emit`).
pub(in crate::aot::residual) fn null_relation(operator: u32, left: &Val, right: &Val) -> bool {
    relational(operator)
        && matches!((left, right), (Val::Null, other) | (other, Val::Null) if is_number(other))
}

/// Whether `operator` is a relation (`<`, `<=`, `>`, `>=`).
pub(in crate::aot::residual) fn relational(operator: u32) -> bool {
    [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
    ]
    .iter()
    .any(|op| *op as u32 == operator)
}

/// Whether a kind is a Number: an int32, an integer or a binary64.
pub(in crate::aot::residual) fn is_number(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Number | Val::Real(..) | Val::Integer(_) | Val::Int(_)
    )
}

/// The equality operators, which tell `undefined` and `null` from a Number by identity.
pub(in crate::aot::residual) const EQUALITIES: [B; 4] = [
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
    if string_equality(operator, left, right) {
        return None;
    }
    if left.is_pointer()
        || right.is_pointer()
        || *left == Val::Undefined
        || *right == Val::Undefined
    {
        return super::super::heap::pointer_rank(operator, left, right);
    }
    numeric_relation_rank(operator, left, right)
}

/// The rank of a relation of two Numbers' kinds, where the operator is one a comparison of Numbers answers.
fn numeric_relation_rank(operator: u32, left: &Val, right: &Val) -> Option<u8> {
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

/// The int32 a sum, difference or product reads an int32-or-hole `kind` (`Val::Optional`, never `null`) as beside a
/// numeric `other`, where the run has an exact fallback: the row checks the hole once where it reads it and restarts
/// the run as the engine's on one (`Emitter::present_operands`). Read as NaN instead, a sum of an array's elements
/// with holes is a Number, which stored back widens the array's elements to Numbers for good.
pub(in crate::aot::residual) fn checked_present(
    operator: u32,
    kind: &Val,
    other: &Val,
) -> Option<Val> {
    let arithmetic = [B::Addition, B::Subtraction, B::Multiplication];
    let Val::Optional(range, false) = kind else {
        return None;
    };
    let numeric = other.rank().is_some() || matches!(other, Val::Optional(..));
    (arithmetic.iter().any(|op| *op as u32 == operator) && numeric && super::super::heap::assume())
        .then_some(Val::Int(*range))
}
