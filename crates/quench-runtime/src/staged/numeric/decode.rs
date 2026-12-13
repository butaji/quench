//! The decode of a `Binary` operator into a Number operation, and the binary64 value of one. The operator tables
//! are the operations' own (`NumberArithmetic::from_operator` and its siblings).

use super::super::{Float64, Int32, NumberOf};
use super::*;

#[inline(always)]
fn arithmetic_operation(
    operation: NumberArithmetic,
    mode: ArithmeticMode,
    destination: Register,
    left: Operand,
    right: Operand,
    domain: Domain,
) -> NumberOperation {
    let overflow =
        if domain == Domain::Int32 || (mode == ArithmeticMode::Exact && operation.integral()) {
            Overflow::Exit
        } else {
            Overflow::Widen
        };
    let zero = if domain == Domain::Int32 && mode != ArithmeticMode::Exact {
        NegativeZero::Exit
    } else {
        NegativeZero::Ignore
    };
    NumberOperation::Arithmetic(ArithmeticOperation {
        destination,
        left,
        right,
        operation,
        domain,
        overflow,
        zero,
        mode,
    })
}

/// The Number operation a `Binary` of `operator` over `left` and `right` denotes, defining
/// `destination`: an arithmetic, a remainder, a bitwise or a relation. The decode cannot see the
/// operands' representations, so it names the widest domain (`Float64`; a bitwise is int32 by its
/// operator). `None` for any other operator (equality, `in`, `instanceof`): the VM's. The operator
/// tables are the operations' own (`NumberArithmetic::from_operator` and its siblings).
#[inline(always)]
pub fn binary_operation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    if let Some((operation, mode)) = ArithmeticMode::from_operator(operator) {
        return Some(arithmetic_operation(
            operation,
            mode,
            destination,
            left,
            right,
            Domain::Float64,
        ));
    }
    if operator == binary_operator::Remainder || operator == BINARY_OP_FLOOR_REMAINDER {
        let mode = if operator == BINARY_OP_FLOOR_REMAINDER {
            ArithmeticMode::Exact
        } else {
            ArithmeticMode::Canonical
        };
        return Some(NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            domain: Domain::Float64,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
            mode,
        }));
    }
    bitwise_or_relation(operator, destination, left, right)
}

/// `binary_operation` of a bitwise or a relation operator; `None` for any other operator.
#[inline(always)]
fn bitwise_or_relation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    if let Some((operation, mode)) = ArithmeticMode::bitwise_from_operator(operator) {
        return Some(NumberOperation::Bitwise(BitwiseOperation {
            destination,
            left,
            right,
            operation,
            mode,
        }));
    }
    NumberRelation::from_operator(operator).map(|relation| {
        NumberOperation::RelationValue(RelationValueOperation {
            destination,
            left,
            right,
            relation,
            domain: Domain::Float64,
            strict: crate::vm::operations::equality_operator(operator)
                .is_some_and(|(strict, _)| strict),
        })
    })
}

#[inline(always)]
fn binary64_bitwise_value<S: NumericStage>(
    stage: &mut S,
    operation: NumberBitwise,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<S::Word> {
    let edge = super::super::FactEdge::core_check_debt();
    let (left, right) = (
        Int32::truncating(stage, left, miss, &edge)?,
        Int32::truncating(stage, right, miss, &edge)?,
    );
    let bits = stage.int_bitwise(operation, left.word(), right.word());
    // A zero-fill shift's result is a uint32; every other bitwise result an int32.
    Some(if operation == NumberBitwise::ShiftRightUnsigned {
        stage.u32_to_f64(bits)
    } else {
        stage.i32_to_f64(bits)
    })
}

/// The Number `operator`'s `binary_operation` row (an arithmetic, the remainder or a bitwise) computes of two
/// proved binary64s, as its binary64 word and whether the row is exact (boxed as `box_float`, not `box_number`).
/// A relation, or an operator with no Number row (`**`), leaves at `miss`. The unboxed core of `binary64_value`
/// and `binary64_operator`: every binary64 Number value takes its composition here.
#[inline(always)]
pub(crate) fn binary64_number<S: NumericStage>(
    stage: &mut S,
    operator: u32,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<(S::Word, bool)> {
    match binary_operation(operator, 0, Operand::register(0), Operand::register(1)) {
        Some(NumberOperation::Arithmetic(ArithmeticOperation {
            operation, mode, ..
        })) => Some((
            stage.float_arithmetic(operation, left.word(), right.word()),
            mode == ArithmeticMode::Exact,
        )),
        Some(NumberOperation::Remainder(RemainderOperation {
            mode: ArithmeticMode::Canonical,
            ..
        })) => Some((stage.float_remainder(left.word(), right.word()), false)),
        Some(NumberOperation::Bitwise(BitwiseOperation {
            operation,
            mode: ArithmeticMode::Canonical,
            ..
        })) => Some((
            binary64_bitwise_value(stage, operation, left, right, miss)?,
            false,
        )),
        _ => {
            let zero = stage.constant(0);
            let never = stage.ne_imm(zero, 0u64);
            stage.guard(never, miss)?;
            None
        }
    }
}

/// The Number `operator`'s row (`binary64_number`) boxed as `Value::number` boxes it (or `box_float` where
/// the row is exact): a construct plan's computed field (`plan_fields`) takes the operator from the Number
/// step's own decode, not a table of its own.
#[inline(always)]
pub(crate) fn binary64_value<S: NumericStage>(
    stage: &mut S,
    operator: u32,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<S::Word> {
    let (number, exact) = binary64_number(stage, operator, left, right, miss)?;
    Some(if exact {
        stage.box_float(Float64::of_row(number))
    } else {
        stage.box_number(Float64::of_row(number))
    })
}

/// The binary64 value of `operator`'s Number row (`binary64_number`) over two binary64s, on the
/// interpreter's stage: the engine's loop kernels take every Number operator's value here. `None` for a
/// relation, or an operator with no Number row (`**`).
#[inline]
pub fn binary64_operator(operator: u32, left: f64, right: f64) -> Option<f64> {
    let mut stage = super::super::Concrete::new(std::ptr::null());
    binary64_number(
        &mut stage,
        operator,
        Float64::of_row(left.to_bits()),
        Float64::of_row(right.to_bits()),
        (),
    )
    .map(|(word, _)| f64::from_bits(word))
}

/// `binary_operation` for two operands an int32 constant decides: add, subtract and multiply in
/// `Int32`, leaving at an overflow and at a negative zero (or ignoring negative zero under `Exact`),
/// and the remainder in `Int32`, leaving at a zero divisor and a negative zero. A division has no int32
/// result, and the other operators are `binary_operation`'s own.
#[inline(always)]
fn remainder_mode_for_operator(operator: u32) -> Option<ArithmeticMode> {
    if operator == binary_operator::Remainder {
        Some(ArithmeticMode::Canonical)
    } else if operator == BINARY_OP_FLOOR_REMAINDER {
        Some(ArithmeticMode::Exact)
    } else {
        None
    }
}

#[inline(always)]
pub fn int32_binary_operation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    let int32 = match ArithmeticMode::from_operator(operator) {
        Some((NumberArithmetic::Divide, _)) => None,
        Some((operation, mode)) => Some(arithmetic_operation(
            operation,
            mode,
            destination,
            left,
            right,
            Domain::Int32,
        )),
        None => remainder_mode_for_operator(operator).map(|mode| {
            NumberOperation::Remainder(RemainderOperation {
                destination,
                left,
                right,
                domain: Domain::Int32,
                zero: NegativeZero::Exit,
                divisor_nonzero: false,
                mode,
            })
        }),
    };
    int32.or_else(|| binary_operation(operator, destination, left, right))
}
