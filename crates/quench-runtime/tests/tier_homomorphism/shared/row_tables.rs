//! Tier homomorphism shared rows and frames: row tables.

use super::*;

/// The `NumberOperation` rows whose operator is a table row, with the shapes a tier decodes them
/// into. Remainder and increment are single rows of the Number family, enumerated here by hand.
pub(crate) const REMAINDER_DOMAINS: [Domain; 2] = [Domain::Int32, Domain::Float64];

pub(crate) const INCREMENT_DIRECTIONS: [bool; 2] = [false, true];

/// One row: its operation with its decoded fields (operands in registers 0 and 1, destination
/// register 2), and the operand states it runs on. An increment reads register 0 alone.
pub(crate) struct Row {
    pub(crate) label: String,
    pub(crate) operation: NumberOperation,
    pub(crate) states: Vec<(NumberWord, NumberWord)>,
}

pub(super) fn arithmetic(
    operation: NumberArithmetic,
    domain: Domain,
    overflow: Overflow,
    zero: NegativeZero,
) -> NumberOperation {
    NumberOperation::Arithmetic {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        operation,
        domain,
        overflow,
        zero,
    }
}

/// Every row with its states, in a fixed order that draws the same random states for a given seed.
/// Arithmetic: binary64 (`Divide` too), and int32 under each overflow and negative-zero policy, the
/// policies of one row sharing its states. Relations in both domains. Bitwise of int32 operands only
/// (ToInt32 of a binary64 is the frame's own read, not under test here). Remainder in both domains
/// (the divisor is the right operand, so a zero divisor is an edge state). Increment and decrement of
/// an int32 under each overflow policy.
pub(crate) fn rows(rng: &mut Rng, cases: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    push_arithmetic_rows(rng, cases, &mut rows);
    push_relation_and_bitwise_rows(rng, cases, &mut rows);
    push_remainder_and_increment_rows(rng, cases, &mut rows);
    rows
}

pub(super) fn push_arithmetic_rows(rng: &mut Rng, cases: usize, rows: &mut Vec<Row>) {
    for (operation, int_form) in arithmetic_rows() {
        let states = number_states(rng, cases);
        rows.push(Row {
            label: format!("{operation:?} Float64"),
            states,
            operation: arithmetic(
                operation,
                Domain::Float64,
                Overflow::Exit,
                NegativeZero::Exit,
            ),
        });
        if !int_form {
            continue;
        }
        let states = int_states(rng, cases);
        for overflow in [Overflow::Exit, Overflow::Wrap, Overflow::Widen] {
            for zero in [NegativeZero::Exit, NegativeZero::Ignore] {
                rows.push(Row {
                    label: format!("{operation:?} Int32 overflow {overflow:?} zero {zero:?}"),
                    states: states.clone(),
                    operation: arithmetic(operation, Domain::Int32, overflow, zero),
                });
            }
        }
    }
}

pub(super) fn push_relation_and_bitwise_rows(rng: &mut Rng, cases: usize, rows: &mut Vec<Row>) {
    for relation in relation_rows() {
        for domain in [Domain::Int32, Domain::Float64] {
            rows.push(Row {
                label: format!("{relation:?} {domain:?}"),
                states: states_of(rng, cases, domain),
                operation: NumberOperation::Relation {
                    left: Operand::register(0),
                    right: Operand::register(1),
                    relation,
                    domain,
                },
            });
        }
    }
    for operation in bitwise_rows() {
        rows.push(Row {
            label: format!("{operation:?}"),
            states: int_states(rng, cases),
            operation: NumberOperation::Bitwise {
                destination: 2,
                left: Operand::register(0),
                right: Operand::register(1),
                operation,
            },
        });
    }
}

pub(super) fn push_remainder_and_increment_rows(rng: &mut Rng, cases: usize, rows: &mut Vec<Row>) {
    for domain in REMAINDER_DOMAINS {
        rows.push(Row {
            label: format!("Remainder {domain:?}"),
            states: states_of(rng, cases, domain),
            operation: NumberOperation::Remainder {
                destination: 2,
                left: Operand::register(0),
                right: Operand::register(1),
                domain,
                zero: NegativeZero::Exit,
                divisor_nonzero: false,
            },
        });
    }
    for decrement in INCREMENT_DIRECTIONS {
        for overflow in [Overflow::Exit, Overflow::Wrap, Overflow::Widen] {
            let states = int_states(rng, cases)
                .into_iter()
                .map(|(left, _)| (left, left))
                .collect();
            rows.push(Row {
                label: format!("IncDec decrement {decrement} overflow {overflow:?}"),
                states,
                operation: NumberOperation::IncDec {
                    destination: 2,
                    source: 0,
                    decrement,
                    overflow,
                },
            });
        }
    }
}

/// The row count `rows` makes: each arithmetic row once for binary64, and once per int32 policy pair
/// (6 more) where it has an int32 form; each relation in both domains; each bitwise, remainder domain
/// and increment policy.
pub(crate) fn expected_row_count() -> usize {
    arithmetic_rows()
        .iter()
        .map(|(_, int_form)| if *int_form { 7 } else { 1 })
        .sum::<usize>()
        + relation_rows().len() * 2
        + bitwise_rows().len()
        + REMAINDER_DOMAINS.len()
        + INCREMENT_DIRECTIONS.len() * 3
}

pub(crate) fn int_word(value: i32) -> u64 {
    u64::from(value as u32)
}

/// The int32 range as an i64 interval test.
pub(super) fn fits_int32(value: i64) -> bool {
    i64::from(i32::MIN) <= value && value <= i64::from(i32::MAX)
}

/// `left op right` on Numbers, the operand values as ECMAScript reads them in `domain`.
pub(super) fn reference_arithmetic(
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
pub(super) fn int32_arithmetic(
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

pub(super) fn float64_arithmetic(operation: NumberArithmetic, x: f64, y: f64) -> f64 {
    match operation {
        NumberArithmetic::Add => x + y,
        NumberArithmetic::Subtract => x - y,
        NumberArithmetic::Multiply => x * y,
        NumberArithmetic::Divide => x / y,
    }
}
