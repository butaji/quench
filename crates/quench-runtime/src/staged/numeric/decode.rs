//! The decode of a `Binary` operator into a Number operation, and the binary64 value of one. The operator tables
//! are the operations' own (`NumberArithmetic::from_operator` and its siblings).

use super::super::{Float64, Int32, NumberOf};
use super::*;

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
    if let Some(operation) = NumberArithmetic::from_operator(operator) {
        return Some(NumberOperation::Arithmetic(ArithmeticOperation {
            destination,
            left,
            right,
            operation,
            domain: Domain::Float64,
            overflow: Overflow::Widen,
            zero: NegativeZero::Ignore,
        }));
    }
    if operator == binary_operator::Remainder {
        return Some(NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            domain: Domain::Float64,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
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
    if let Some(operation) = NumberBitwise::from_operator(operator) {
        return Some(NumberOperation::Bitwise(BitwiseOperation {
            destination,
            left,
            right,
            operation,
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

/// The Number `operator`'s `binary_operation` row (an arithmetic, the remainder or a bitwise) computes of two
/// proved binary64s, boxed as `Value::number` boxes it: a construct plan's computed field (`plan_fields`) takes
/// the operator from the Number step's own decode, not a table of its own. A relation, or an operator with no
/// Number row (`**`), leaves at `miss`.
#[inline(always)]
pub(crate) fn binary64_value<S: NumericStage>(
    stage: &mut S,
    operator: u32,
    left: NumberOf<S>,
    right: NumberOf<S>,
    miss: S::Miss,
) -> Option<S::Word> {
    let number = match binary_operation(operator, 0, Operand::register(0), Operand::register(1)) {
        Some(NumberOperation::Arithmetic(ArithmeticOperation { operation, .. })) => {
            stage.float_arithmetic(operation, left.word(), right.word())
        }
        Some(NumberOperation::Remainder(_)) => stage.float_remainder(left.word(), right.word()),
        Some(NumberOperation::Bitwise(BitwiseOperation { operation, .. })) => {
            let edge = super::super::FactEdge::core_check_debt();
            let (left, right) = (
                Int32::truncating(stage, left, miss, &edge)?,
                Int32::truncating(stage, right, miss, &edge)?,
            );
            let bits = stage.int_bitwise(operation, left.word(), right.word());
            // A zero-fill shift's result is a uint32; every other bitwise result an int32.
            if operation == NumberBitwise::ShiftRightUnsigned {
                stage.u32_to_f64(bits)
            } else {
                stage.i32_to_f64(bits)
            }
        }
        _ => {
            let zero = stage.constant(0);
            let never = stage.ne_imm(zero, 0u64);
            stage.guard(never, miss)?;
            return None;
        }
    };
    Some(stage.box_number(Float64::of_row(number)))
}

/// `binary_operation` for two operands an int32 constant decides: add, subtract and multiply in
/// `Int32`, leaving at an overflow and at a negative zero, and the remainder in `Int32`, leaving at a
/// zero divisor and a negative zero. A division has no int32 result, and the other operators are
/// `binary_operation`'s own.
#[inline(always)]
pub fn int32_binary_operation(
    operator: u32,
    destination: Register,
    left: Operand,
    right: Operand,
) -> Option<NumberOperation> {
    let int32 = match NumberArithmetic::from_operator(operator) {
        Some(NumberArithmetic::Divide) => None,
        Some(operation) => Some(NumberOperation::Arithmetic(ArithmeticOperation {
            destination,
            left,
            right,
            operation,
            domain: Domain::Int32,
            overflow: Overflow::Exit,
            zero: NegativeZero::Exit,
        })),
        None if operator == binary_operator::Remainder => {
            Some(NumberOperation::Remainder(RemainderOperation {
                destination,
                left,
                right,
                domain: Domain::Int32,
                zero: NegativeZero::Exit,
                divisor_nonzero: false,
            }))
        }
        None => None,
    };
    int32.or_else(|| binary_operation(operator, destination, left, right))
}
