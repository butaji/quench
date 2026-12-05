//! Number x Number semantics over `Stage`/`Frame`, shared by the interpreter and native tiers.

use super::{Frame, Stage, Step};
use crate::bytecode::{Operand, Register};
#[cfg(not(stencil_build))]
use crate::vm::operations::binary_operator;
use crate::vm::operations::{
    CheckedInt32Stage, NumberArithmetic, NumberArithmeticStage, NumberBitwise, NumberF64Stage,
    NumberRelation, NumberUnary, PartialOrderStage, int32_bitwise_bits,
};

/// The representation both operands and the result of a Number operation have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Domain {
    Int32,
    Float64,
}

/// What an int32 operation does at an overflow or a negative zero.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overflow {
    /// Leave at the frame's miss edge.
    Exit,
    /// Keep the wrapping int32 result.
    Wrap,
    /// Continue as the binary64 result.
    Widen,
    /// A tier's range proof makes the exact int32 result fit: no overflow test, computed as `Wrap`.
    Impossible,
}

/// What an int32 product does at a zero whose sign is negative, which no int32 holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NegativeZero {
    /// Leave at the frame's miss edge.
    Exit,
    /// Keep the int32 zero: a tier that proved no consumer reads its sign, or that no operand
    /// pair makes one, selects it.
    Ignore,
}

#[path = "numeric/frame.rs"]
mod frame;
pub use frame::NumericFrame;
#[path = "numeric/operation.rs"]
mod operation;
pub use operation::NumberOperation;
#[path = "numeric/arithmetic.rs"]
mod arithmetic;
#[path = "numeric/bitwise.rs"]
mod bitwise;
#[path = "numeric/comparison.rs"]
mod comparison;
#[cfg(not(stencil_build))]
#[path = "numeric/decode.rs"]
mod decode;
#[path = "numeric/int_arithmetic.rs"]
mod int_arithmetic;
#[path = "numeric/intrinsic.rs"]
mod intrinsic;
#[path = "numeric/operands.rs"]
mod operands;
#[path = "numeric/remainder.rs"]
mod remainder;
#[path = "numeric/switch.rs"]
mod switch;
#[path = "numeric/unary.rs"]
mod unary;

use arithmetic::arithmetic;
use bitwise::{bitwise_not, bitwise_value};
pub(super) use comparison::relation_holds;
use comparison::{relation, relation_value};
#[cfg(not(stencil_build))]
pub(crate) use decode::binary64_value;
#[cfg(not(stencil_build))]
pub use decode::{binary_operation, int32_binary_operation};
use int_arithmetic::{int_arithmetic_result, negative_zero};
use intrinsic::{extreme, imul, math};
pub(super) use operands::bitwise_word;
use operands::{both_tests, define_int, define_number, fast_int, operands};
use remainder::remainder;
use switch::int_case;
use unary::{general_unary, increment, to_numeric, unary};
#[path = "numeric/stage.rs"]
mod stage;
pub use stage::NumericStage;
#[path = "numeric/concrete.rs"]
mod concrete;

/// A constant operand's int32 and Number readings (`NumericFrame::constant_operand`). The stencil
/// build holds no constant table, so there no constant reaches them.
#[cfg(not(stencil_build))]
#[inline(always)]
fn constant_int(value: crate::Value) -> Option<i32> {
    value.as_int()
}
#[cfg(stencil_build)]
#[inline(always)]
fn constant_int(_value: crate::Value) -> Option<i32> {
    None
}
#[cfg(not(stencil_build))]
#[inline(always)]
fn constant_number(value: crate::Value) -> Option<f64> {
    value.as_number()
}
#[cfg(stencil_build)]
#[inline(always)]
fn constant_number(_value: crate::Value) -> Option<f64> {
    None
}
/// ToInt32 of a constant Number (`crate::value::number_to_u32`'s bits).
#[cfg(not(stencil_build))]
#[inline(always)]
fn constant_int32(number: f64) -> i32 {
    crate::value::number_to_u32(number) as i32
}
#[cfg(stencil_build)]
#[inline(always)]
fn constant_int32(_number: f64) -> i32 {
    0
}

/// Run the Number `operation` on `frame`; its word, or `Unresolved` where it left.
#[inline(always)]
pub(crate) fn step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    let operation = frame.number_by_facts(operation);
    step_of::<{ kind::ANY }, S, F>(stage, frame, operation)
}

/// The `NumberOperation` variants as numbers, for `step_of`'s compile-time choice of arm: `ANY` runs every arm.
pub mod kind {
    pub const ANY: u8 = 0;
    pub const ARITHMETIC: u8 = 1;
    pub(crate) const RELATION: u8 = 2;
    pub const RELATION_VALUE: u8 = 3;
    pub const BITWISE: u8 = 4;
    pub const REMAINDER: u8 = 5;
    pub(crate) const INC_DEC: u8 = 6;
    pub(crate) const BITWISE_NOT: u8 = 7;
    pub(crate) const TO_NUMERIC: u8 = 8;
    pub(crate) const UNARY: u8 = 9;
    pub(crate) const MATH: u8 = 10;
    pub(crate) const EXTREME: u8 = 11;
    pub(crate) const IMUL: u8 = 12;
    pub(crate) const INT_CASE: u8 = 13;
}

/// `step` where the caller knows the operation's variant `KIND` (`kind`) at compile time: every other arm is
/// unresolved in a `const` test, which rustc drops before code generation, so a stencil row instantiates only its
/// own arm. `kind::ANY` is `step`.
#[inline(always)]
pub fn step_of<const KIND: u8, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: NumberOperation,
) -> Step<S::Word, F::Control> {
    // The general operator is decoded only once the words leave the row, so a decided row pays nothing for it.
    #[cfg(not(stencil_build))]
    let general = frame.general_operators().then_some(operation);
    #[cfg(stencil_build)]
    let general: Option<NumberOperation> = None;
    let step = match operation {
        NumberOperation::Arithmetic {
            destination,
            left,
            right,
            operation,
            domain,
            overflow,
            zero,
        } => {
            if const { KIND == kind::ANY || KIND == kind::ARITHMETIC } {
                arithmetic(
                    stage,
                    frame,
                    destination,
                    left,
                    right,
                    operation,
                    domain,
                    (overflow, zero),
                )
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Relation {
            left,
            right,
            relation,
            domain,
        } => {
            if const { KIND == kind::ANY || KIND == kind::RELATION } {
                self::relation(stage, frame, left, right, relation, domain)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::RelationValue {
            destination,
            left,
            right,
            relation,
            domain,
        } => {
            if const { KIND == kind::ANY || KIND == kind::RELATION_VALUE } {
                relation_value(stage, frame, destination, left, right, relation, domain)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Bitwise {
            destination,
            left,
            right,
            operation,
        } => {
            if const { KIND == kind::ANY || KIND == kind::BITWISE } {
                bitwise_value(stage, frame, destination, left, right, operation)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Remainder {
            destination,
            left,
            right,
            domain,
            zero,
            divisor_nonzero,
        } => {
            if const { KIND == kind::ANY || KIND == kind::REMAINDER } {
                remainder(
                    stage,
                    frame,
                    destination,
                    left,
                    right,
                    domain,
                    (zero, divisor_nonzero),
                )
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::IncDec {
            destination,
            source,
            decrement,
            overflow,
        } => {
            if const { KIND == kind::ANY || KIND == kind::INC_DEC } {
                increment(stage, frame, destination, source, decrement, overflow)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::BitwiseNot {
            destination,
            source,
        } => {
            if const { KIND == kind::ANY || KIND == kind::BITWISE_NOT } {
                bitwise_not(stage, frame, destination, source)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::ToNumeric {
            destination,
            source,
        } => {
            if const { KIND == kind::ANY || KIND == kind::TO_NUMERIC } {
                to_numeric(stage, frame, destination, source)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Unary {
            destination,
            source,
            operation,
            domain,
        } => {
            if const { KIND == kind::ANY || KIND == kind::UNARY } {
                unary(stage, frame, destination, source, operation, domain)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Math {
            destination,
            source,
            operation,
        } => {
            if const { KIND == kind::ANY || KIND == kind::MATH } {
                math(stage, frame, destination, source, operation)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Extreme {
            destination,
            left,
            right,
            maximum,
        } => {
            if const { KIND == kind::ANY || KIND == kind::EXTREME } {
                extreme(stage, frame, destination, (left, right), maximum)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::Imul {
            destination,
            left,
            right,
        } => {
            if const { KIND == kind::ANY || KIND == kind::IMUL } {
                imul(stage, frame, destination, left, right)
            } else {
                Step::Unresolved
            }
        }
        NumberOperation::IntCase {
            destination,
            source,
            minimum,
            maximum,
            count,
        } => {
            if const { KIND == kind::ANY || KIND == kind::INT_CASE } {
                int_case(stage, frame, destination, source, (minimum, maximum), count)
            } else {
                Step::Unresolved
            }
        }
    };
    match (general, step) {
        #[cfg(not(stencil_build))]
        (Some(operation), Step::Unresolved) => match general_binary(&operation) {
            Some((call, destination)) => super::callout::calling(stage, frame, call, destination),
            None => Step::Unresolved,
        },
        (_, step) => step,
    }
}

/// The general binary operation a Number operation computes where its words do not decide it: the
/// `Binary` of its operator over its operands (`CallOut::Binary`), with the register it defines. `None`
/// for an operation that is no binary operator's. A relation's value is left out where it is `==` or `===`,
/// which one relation names both of: the `Binary` row of that record asks the VM for it.
#[cfg(not(stencil_build))]
#[cold]
#[inline(never)]
fn general_binary(operation: &NumberOperation) -> Option<(super::CallOut, Option<Register>)> {
    let (destination, left, right, operator) = binary_parts(operation)?;
    Some((
        super::CallOut::Binary {
            left,
            right,
            operator,
        },
        Some(destination),
    ))
}

/// The destination, operands and operator of the `Binary` a Number operation is (`general_binary`).
#[cfg(not(stencil_build))]
#[cold]
#[inline(never)]
fn binary_parts(operation: &NumberOperation) -> Option<(Register, Operand, Operand, u32)> {
    Some(match *operation {
        NumberOperation::Arithmetic {
            destination,
            left,
            right,
            operation,
            ..
        } => (destination, left, right, operation.binary_operator()),
        NumberOperation::Remainder {
            destination,
            left,
            right,
            ..
        } => (destination, left, right, binary_operator::Remainder),
        NumberOperation::Bitwise {
            destination,
            left,
            right,
            operation,
        } => (destination, left, right, operation.binary_operator()),
        NumberOperation::RelationValue {
            destination,
            left,
            right,
            relation,
            ..
        } if !relation.is_equality() => (destination, left, right, relation.binary_operator()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
