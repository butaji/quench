// ---------------------------------------------------------------------------------------------
// Independent references: the ECMAScript operations, written over i64 and f64.
// ---------------------------------------------------------------------------------------------

/// What the reference says `operation` answers on `left` and `right`, and whether a leave may stand
/// for that answer (`conservative_wrap_leave`).
pub(crate) fn reference(
    operation: NumberOperation,
    left: NumberWord,
    right: NumberWord,
) -> (Outcome, bool) {
    match operation {
        NumberOperation::Arithmetic(ArithmeticOperation {
            operation,
            domain,
            overflow,
            zero,
            ..
        }) => (
            reference_arithmetic(operation, left, right, domain, overflow, zero),
            conservative_wrap_leave(operation, left, right, domain, overflow, zero),
        ),
        _ => reference_other(operation, left, right),
    }
}

/// The references of the rows that never take a conservative wrap leave: relations, bitwise,
/// remainder and increments.
fn reference_other(
    operation: NumberOperation,
    left: NumberWord,
    right: NumberWord,
) -> (Outcome, bool) {
    match operation {
        NumberOperation::Relation(RelationOperation {
            relation, domain, ..
        }) => (
            Some(NumberWord::Int(i32::from(reference_relation(
                relation, left, right, domain,
            )))),
            false,
        ),
        NumberOperation::Bitwise(BitwiseOperation { operation, .. }) => {
            let (NumberWord::Int(a), NumberWord::Int(b)) = (left, right) else {
                unreachable!("int states")
            };
            (reference_bitwise(operation, a, b), false)
        }
        NumberOperation::Remainder(RemainderOperation { domain, .. }) => {
            (reference_remainder(left, right, domain), false)
        }
        NumberOperation::IncDec(IncDecOperation {
            decrement,
            overflow,
            ..
        }) => {
            let NumberWord::Int(value) = left else {
                unreachable!("int states")
            };
            (reference_increment(value, decrement, overflow), false)
        }
        _ => unreachable!("a row `rows` makes"),
    }
}

/// The int32 range as an i64 interval test.
fn fits_int32(value: i64) -> bool {
    i64::from(i32::MIN) <= value && value <= i64::from(i32::MAX)
}

/// `left op right` on Numbers, the operand values as ECMAScript reads them in `domain`.
fn reference_arithmetic(
    operation: NumberArithmetic,
    left: NumberWord,
    right: NumberWord,
    domain: Domain,
    overflow: Overflow,
    zero: NegativeZero,
) -> Outcome {
    let (a, b) = (int_value(left), int_value(right));
    match domain {
        Domain::Int32 => {
            let (a, b) = (
                i64::from(a.expect("an int32 operand")),
                i64::from(b.expect("an int32 operand")),
            );
            int32_arithmetic(operation, a, b, overflow, zero)
        }
        Domain::Float64 => {
            let (x, y) = (value_f64(left), value_f64(right));
            Some(NumberWord::Float(float64_arithmetic(operation, x, y)))
        }
    }
}

/// `a op b` on int32 operands, under the int32 policies: the exact result in range, a negative
/// zero where the product's operands differ in sign, else the overflow policy's answer.
fn int32_arithmetic(
    operation: NumberArithmetic,
    a: i64,
    b: i64,
    overflow: Overflow,
    zero: NegativeZero,
) -> Outcome {
    let exact = match operation {
        NumberArithmetic::Add => a + b,
        NumberArithmetic::Subtract => a - b,
        NumberArithmetic::Multiply => a * b,
        NumberArithmetic::Divide => unreachable!("division has no int32 row"),
    };
    // A product of zero is -0 where its operands' signs differ (the one zero of an int32 product).
    if is_negative_zero_product(operation, a, b, exact) {
        return negative_zero_product(overflow, zero);
    }
    if fits_int32(exact) {
        return Some(NumberWord::Int(exact as i32));
    }
    overflow_result(overflow, exact)
}

fn is_negative_zero_product(operation: NumberArithmetic, a: i64, b: i64, exact: i64) -> bool {
    operation == NumberArithmetic::Multiply && exact == 0 && ((a < 0) != (b < 0))
}

fn negative_zero_product(overflow: Overflow, zero: NegativeZero) -> Outcome {
    match (overflow, zero) {
        (Overflow::Widen, _) => Some(NumberWord::Float(-0.0)),
        (_, NegativeZero::Ignore) => Some(NumberWord::Int(0)),
        (_, NegativeZero::Exit) => None,
    }
}

/// An out-of-range int32 `exact` under an overflow policy.
fn overflow_result(overflow: Overflow, exact: i64) -> Outcome {
    match overflow {
        Overflow::Exit | Overflow::Impossible => None,
        Overflow::Wrap => Some(NumberWord::Int(exact as i32)),
        Overflow::Widen => Some(NumberWord::Float(exact as f64)),
    }
}

fn float64_arithmetic(operation: NumberArithmetic, x: f64, y: f64) -> f64 {
    match operation {
        NumberArithmetic::Add => x + y,
        NumberArithmetic::Subtract => x - y,
        NumberArithmetic::Multiply => x * y,
        NumberArithmetic::Divide => x / y,
    }
}

fn int_value(word: NumberWord) -> Option<i32> {
    match word {
        NumberWord::Int(value) => Some(value),
        NumberWord::Float(_) => None,
    }
}

/// The binary64 value an operand has in a Float64 operation.
fn value_f64(word: NumberWord) -> f64 {
    match word {
        NumberWord::Int(value) => f64::from(value),
        NumberWord::Float(value) => value,
    }
}

/// `left rel right` as ECMAScript decides it: int32 operands compare as integers, otherwise as
/// binary64 values with IEEE semantics (NaN relates to nothing, and `!=` holds).
fn reference_relation(
    relation: NumberRelation,
    left: NumberWord,
    right: NumberWord,
    domain: Domain,
) -> bool {
    match domain {
        Domain::Int32 => {
            let (a, b) = (
                i64::from(int_value(left).expect("an int32 operand")),
                i64::from(int_value(right).expect("an int32 operand")),
            );
            ordered(relation, a.cmp(&b))
        }
        Domain::Float64 => {
            let (x, y) = (value_f64(left), value_f64(right));
            match relation {
                NumberRelation::Equal => x == y,
                NumberRelation::NotEqual => x != y,
                NumberRelation::LessThan => x < y,
                NumberRelation::LessEqual => x <= y,
                NumberRelation::GreaterThan => x > y,
                NumberRelation::GreaterEqual => x >= y,
            }
        }
    }
}

fn ordered(relation: NumberRelation, ordering: std::cmp::Ordering) -> bool {
    match relation {
        NumberRelation::Equal => ordering.is_eq(),
        NumberRelation::NotEqual => ordering.is_ne(),
        NumberRelation::LessThan => ordering.is_lt(),
        NumberRelation::LessEqual => ordering.is_le(),
        NumberRelation::GreaterThan => ordering.is_gt(),
        NumberRelation::GreaterEqual => ordering.is_ge(),
    }
}

/// `left op right` for the bitwise operators (ToInt32 of each operand, the count modulo 32). A
/// zero-fill shift whose result is above `i32::MAX` is no int32, and leaves.
fn reference_bitwise(operation: NumberBitwise, left: i32, right: i32) -> Outcome {
    let count = (right as u32) & 31;
    let bits = match operation {
        NumberBitwise::And => left & right,
        NumberBitwise::Or => left | right,
        NumberBitwise::Xor => left ^ right,
        NumberBitwise::ShiftLeft => (i64::from(left) << count) as i32,
        NumberBitwise::ShiftRight => left >> count,
        NumberBitwise::ShiftRightUnsigned => {
            let unsigned = (left as u32) >> count;
            return (unsigned <= i32::MAX as u32).then_some(NumberWord::Int(unsigned as i32));
        }
    };
    Some(NumberWord::Int(bits))
}

/// `left % right` as ECMAScript computes it: an int32 result is the exact remainder, which leaves
/// where it would be NaN (a zero divisor) or `-0` (a zero remainder of a negative dividend). A
/// binary64 result is the IEEE remainder, which is the Rust `%` on binary64.
fn reference_remainder(left: NumberWord, right: NumberWord, domain: Domain) -> Outcome {
    match domain {
        Domain::Int32 => {
            let (a, b) = (
                i64::from(int_value(left).expect("an int32 operand")),
                i64::from(int_value(right).expect("an int32 operand")),
            );
            if b == 0 || (a % b == 0 && a < 0) {
                return None;
            }
            Some(NumberWord::Int((a % b) as i32))
        }
        Domain::Float64 => Some(NumberWord::Float(value_f64(left) % value_f64(right))),
    }
}

/// `source + 1` or `source - 1` of an int32: in range, or per the overflow policy.
fn reference_increment(value: i32, decrement: bool, overflow: Overflow) -> Outcome {
    let exact = i64::from(value) + if decrement { -1 } else { 1 };
    if fits_int32(exact) {
        return Some(NumberWord::Int(exact as i32));
    }
    overflow_result(overflow, exact)
}

/// A Wrap product whose exact value is no zero but whose wrapped word is, with a negative factor:
/// the row leaves there (`numeric.rs`, `negative_zero`, which tests the wrapped word and the
/// factors' sign bits). The leave is the interpreter's answer, so it stands for the value; the
/// exact rule would define the wrapped zero. Only Wrap with `NegativeZero::Exit`, where the
/// negative-zero test runs on a result that wrapped.
fn conservative_wrap_leave(
    operation: NumberArithmetic,
    left: NumberWord,
    right: NumberWord,
    domain: Domain,
    overflow: Overflow,
    zero: NegativeZero,
) -> bool {
    if domain != Domain::Int32
        || operation != NumberArithmetic::Multiply
        || overflow != Overflow::Wrap
        || zero != NegativeZero::Exit
    {
        return false;
    }
    let (Some(a), Some(b)) = (int_value(left), int_value(right)) else {
        return false;
    };
    let exact = i64::from(a) * i64::from(b);
    exact != 0 && exact as i32 == 0 && (a < 0 || b < 0)
}

// The operand states, the seeded generator and the edge values are in `states.rs`.
