//! The kinds binary operators read their operands as, and the comparisons those kinds decide.
use super::*;

/// The comparison codes a residual jump keeps: the relations and the equalities, which on
/// Numbers agree whether strict or loose.
/// The answer of an equality the kinds decide without any value: `null` against a Number that is an int or a binary64
/// (never `undefined`, nor an `Optional` that may hold it). Null equals only `null` and `undefined`, so `==` and `===`
/// are false and their negations true; the relations convert `null` to 0 and are left to their own rows.
pub(crate) fn decided_comparison(operator: u32, left: &Val, right: &Val) -> Option<bool> {
    if !null_and_number(left, right) {
        return None;
    }
    let equal = [B::Equality, B::StrictEquality]
        .iter()
        .any(|op| *op as u32 == operator);
    let unequal = [B::Inequality, B::StrictInequality]
        .iter()
        .any(|op| *op as u32 == operator);
    (equal || unequal).then_some(unequal)
}

/// Whether a relation (`<`, `<=`, `>`, `>=`) compares `null` with a Number: ToNumber reads `null` as 0, so the
/// relation is the Number one with `null` an int32 zero (`numeric_pair`, `register_emit`).
pub(crate) fn null_relation(operator: u32, left: &Val, right: &Val) -> bool {
    let relational = [
        B::LessThan,
        B::LessEqualThan,
        B::GreaterThan,
        B::GreaterEqualThan,
    ]
    .iter()
    .any(|op| *op as u32 == operator);
    relational && null_and_number(left, right)
}

/// Whether one operand is `null` and the other a Number that is an int or a binary64.
fn null_and_number(left: &Val, right: &Val) -> bool {
    let number = |kind: &Val| {
        matches!(
            kind,
            Val::Number | Val::Real(..) | Val::Integer(_) | Val::Int(_)
        )
    };
    matches!((left, right), (Val::Null, other) | (other, Val::Null) if number(other))
}

/// The equality operators, which tell `undefined` and `null` from a Number by identity.
const EQUALITIES: [B; 4] = [
    B::StrictEquality,
    B::StrictInequality,
    B::Equality,
    B::Inequality,
];

/// How the operator of `instruction` reads its operands that may be absent (`closed::Absence`): an equality of two
/// such operands by the absence-aware equality, any other operator `null` as 0 where an operand may hold it, else
/// absent as NaN.
pub(crate) fn absence(instruction: WideInstruction, operands: [&Val; 2]) -> Absence {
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

pub(crate) fn comparison(operator: u32, left: &Val, right: &Val) -> Result<u8, String> {
    if *left == Val::Unset || *right == Val::Unset {
        return Ok(0);
    }
    if null_relation(operator, left, right) {
        let (left, right) = numeric_pair(operator, left, right);
        return left
            .rank()
            .zip(right.rank())
            .map(|(a, b)| a.max(b))
            .ok_or_else(|| format!("a comparison of {left:?} and {right:?}"));
    }
    if left.is_pointer() || right.is_pointer() {
        return heap::pointer_comparison(operator, left, right);
    }
    if *left == Val::Undefined || *right == Val::Undefined {
        return heap::pointer_comparison(operator, left, right);
    }
    let (left, right) = &numeric_pair(operator, left, right);
    let rank = left
        .rank()
        .zip(right.rank())
        .map(|(a, b)| a.max(b))
        .ok_or_else(|| format!("a comparison of {left:?} and {right:?}"))?;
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
        .ok_or_else(|| format!("comparison operator {operator}"))
}

/// The kind binary operator `operator` reads an operand of kind `kind` as: a Date's time value, a Number, where the
/// operator converts it with hint number (ToPrimitive calls the Date's `valueOf`): every operator but `+` (whose
/// hint is default: a Date's string) and the equalities (which compare a Date as the object it is).
fn numeric(operator: u32, kind: &Val) -> Val {
    let by_identity = [
        B::Addition,
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    match kind {
        Val::Date if !by_identity.iter().any(|op| *op as u32 == operator) => Val::Number,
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

/// The kinds binary operator `operator` reads its two operands as (`numeric`), where `+` of an int32 or `undefined`
/// (`Val::Optional`) and a Number is a Number too: with no string or object on either side, ToPrimitive leaves both
/// as they are and `+` adds (`undefined` NaN). An equality of an int32-or-absent and a Number is the binary64
/// comparison too: `undefined` and `null` equal no Number, strictly or loosely, as their NaN equals none.
pub(crate) fn numeric_pair(operator: u32, left: &Val, right: &Val) -> (Val, Val) {
    // A relation's `null` is the int32 zero ToNumber reads it as (`null_relation`).
    if null_relation(operator, left, right) {
        return null_as_zero(left, right);
    }
    let (left, right) = (numeric(operator, left), numeric(operator, right));
    let adds = |kind: &Val, other: &Val| {
        operator == B::Addition as u32
            && kind.may_be_absent()
            && !matches!(other, Val::Date)
            && numeric(B::Subtraction as u32, other).rank().is_some()
    };
    let equals = |kind: &Val, other: &Val| {
        EQUALITIES.iter().any(|op| *op as u32 == operator)
            && kind.may_be_absent()
            && other.numeric_or_undefined()
    };
    let as_number = |kind: Val, other: &Val| {
        if adds(&kind, other) || equals(&kind, other) {
            Val::Number
        } else {
            kind
        }
    };
    (
        as_number(left.clone(), &right),
        as_number(right.clone(), &left),
    )
}

/// The operands of a relation that compares `null`, each `null` read as the int32 zero ToNumber gives it.
fn null_as_zero(left: &Val, right: &Val) -> (Val, Val) {
    let zero = Val::Int(IntRange::singleton(0));
    let convert = |kind: &Val| {
        if *kind == Val::Null {
            zero.clone()
        } else {
            kind.clone()
        }
    };
    (convert(left), convert(right))
}

/// The constant number `operand` names, if it is one.
pub(crate) fn constant_number(cx: &Context<'_>, operand: Operand) -> Option<f64> {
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
