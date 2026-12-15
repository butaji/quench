//! The rows' common operand facts: one `Case` per staged Number row, its operation over the harness's operand registers.

use super::*;

/// One row as predicted: its operation on its common facts, and the facts' operand representations.
pub(super) struct Case {
    /// The row as the rows file names it (`NumberOperation::` and the variant; the test holds it to the file).
    pub(super) row: &'static str,
    pub(super) operation: NumberOperation,
    pub(super) kinds: [Domain; 2],
    pub(super) facts: &'static str,
}

/// The two-operand rows on their common facts (the facts of the row's C twin, `c_twin_rows.txt`).
pub(super) fn binary_cases() -> Vec<Case> {
    let (left, right, destination) = (Operand::register(Register::from_raw(0)), Operand::register(Register::from_raw(1)), DESTINATION);
    let mut cases = binary_arithmetic_cases(left, right, destination);
    cases.extend(binary_value_cases(left, right, destination));
    cases.extend(binary_numeric_cases(left, right, destination));
    cases
}

/// The addition and the relations of the two-operand rows.
fn binary_arithmetic_cases(left: Operand, right: Operand, destination: Register) -> Vec<Case> {
    use Domain::Int32;
    vec![
        Case {
            kinds: [Int32; 2],
            facts: "Add int32, overflow and -0 leave",
            row: "NumberOperation::Arithmetic",
            operation: NumberOperation::Arithmetic(ArithmeticOperation {
                destination,
                left,
                right,
                operation: NumberArithmetic::Add,
                domain: Int32,
                overflow: Overflow::Exit,
                zero: NegativeZero::Exit,
                mode: quench_runtime::staged::ArithmeticMode::Canonical,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "LessThan int32",
            row: "NumberOperation::Relation",
            operation: NumberOperation::Relation(RelationOperation {
                left,
                right,
                relation: NumberRelation::LessThan,
                domain: Int32,
            }),
        },
    ]
}

/// The Boolean-valued relation and the bitwise rows of the two-operand rows.
fn binary_value_cases(left: Operand, right: Operand, destination: Register) -> Vec<Case> {
    use Domain::{Float64, Int32};
    vec![
        Case {
            kinds: [Float64; 2],
            facts: "LessThan binary64, Boolean value",
            row: "NumberOperation::RelationValue",
            operation: NumberOperation::RelationValue(RelationValueOperation {
                destination,
                left,
                right,
                relation: NumberRelation::LessThan,
                domain: Float64,
                strict: false,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "And int32",
            row: "NumberOperation::Bitwise",
            operation: NumberOperation::Bitwise(BitwiseOperation {
                destination,
                left,
                right,
                operation: NumberBitwise::And,
                mode: quench_runtime::staged::numeric::ArithmeticMode::Canonical,
            }),
        },
    ]
}

/// The remainder, extreme and multiply rows of the two-operand rows.
fn remainder_case(left: Operand, right: Operand, destination: Register) -> Case {
    Case {
        kinds: [Domain::Int32; 2],
        facts: "int32, divisor unproven, -0 leaves",
        row: "NumberOperation::Remainder",
        operation: NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            domain: Domain::Int32,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
            mode: quench_runtime::staged::ArithmeticMode::Canonical,
        }),
    }
}

fn binary_numeric_cases(left: Operand, right: Operand, destination: Register) -> Vec<Case> {
    use Domain::{Float64, Int32};
    vec![
        remainder_case(left, right, destination),
        Case {
            kinds: [Float64; 2],
            facts: "max binary64",
            row: "NumberOperation::Extreme",
            operation: NumberOperation::Extreme(ExtremeOperation {
                destination,
                left,
                right,
                maximum: true,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "int32",
            row: "NumberOperation::Imul",
            operation: NumberOperation::Imul(ImulOperation {
                destination,
                left,
                right,
            }),
        },
    ]
}

/// The one-operand rows on their common facts.
pub(super) fn unary_cases() -> Vec<Case> {
    let (source, destination) = (Operand::register(Register::from_raw(0)), DESTINATION);
    let mut cases = unary_integer_cases(source, destination);
    cases.extend(unary_numeric_cases(source, destination));
    cases
}

/// The integer one-operand rows (increment, negate, bitwise not, numeric conversion).
fn unary_integer_cases(source: Operand, destination: Register) -> Vec<Case> {
    use Domain::Int32;
    vec![
        Case {
            kinds: [Int32; 2],
            facts: "increment int32, overflow leaves",
            row: "NumberOperation::IncDec",
            operation: NumberOperation::IncDec(IncDecOperation {
                destination,
                source: 0,
                decrement: false,
                overflow: Overflow::Exit,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "Negate int32",
            row: "NumberOperation::Unary",
            operation: NumberOperation::Unary(UnaryOperation {
                destination,
                source,
                operation: NumberUnary::Negate,
                domain: Int32,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "int32",
            row: "NumberOperation::BitwiseNot",
            operation: NumberOperation::BitwiseNot(BitwiseNotOperation {
                destination,
                source,
            }),
        },
    ]
}

/// The conversion, square root and table rows of the one-operand rows.
fn unary_numeric_cases(source: Operand, destination: Register) -> Vec<Case> {
    use Domain::{Float64, Int32};
    vec![
        Case {
            kinds: [Int32; 2],
            facts: "int32",
            row: "NumberOperation::ToNumeric",
            operation: NumberOperation::ToNumeric(ToNumericOperation {
                destination,
                source: 0,
            }),
        },
        Case {
            kinds: [Float64; 2],
            facts: "Sqrt binary64",
            row: "NumberOperation::Math",
            operation: NumberOperation::Math(MathOperation {
                destination,
                source,
                operation: staged::math::FloatUnary::Sqrt,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "int32, labels 0..=7",
            row: "NumberOperation::IntCase",
            operation: NumberOperation::IntCase(IntCaseOperation {
                destination,
                source,
                minimum: 0,
                maximum: 7,
                count: 8,
            }),
        },
    ]
}
