//! Integer-range arithmetic: the one operator-to-method mapping of int32 + - * over `IntRange`,
//! which the typed facts, the AOT residual and the abstract stage's intervals all apply.

use super::IntRange;
use crate::vm::operations::{NumberArithmetic, NumberArithmeticStage};

/// The exact integer ranges of int32 + - * : results may leave int32 (`IntRange::fits_int32`),
/// which is where the operation overflows; division has no integer range.
pub struct ExactRanges;

crate::projection!(ExactRanges => Emit);

impl NumberArithmeticStage<IntRange> for ExactRanges {
    type Output = Option<IntRange>;
    fn add(&mut self, a: IntRange, b: IntRange) -> Option<IntRange> {
        a.checked_add(b)
    }
    fn subtract(&mut self, a: IntRange, b: IntRange) -> Option<IntRange> {
        a.subtract(b)
    }
    fn multiply(&mut self, a: IntRange, b: IntRange) -> Option<IntRange> {
        a.multiply(b)
    }
    fn divide(&mut self, _: IntRange, _: IntRange) -> Option<IntRange> {
        None
    }
}

/// The VM's int32 operators over ranges: the operator names are the runtime's (`NumberArithmetic`), so these are
/// an extension of the edge's `IntRange` rather than its inherent methods.
pub trait IntRangeArithmetic: Sized {
    /// The exact range of the int32 `operation` over operands of ranges `a` and `b`: it may
    /// leave int32 (`IntRange::fits_int32`), which is where the operation overflows.
    fn arithmetic(operation: NumberArithmetic, a: Self, b: Self) -> Option<Self>;
    /// The exact range of the int32 `operation` where its result is an integer that no integer type holds a
    /// negative zero of: `None` where `may_make_negative_zero`, else `arithmetic`.
    fn integer_arithmetic(operation: NumberArithmetic, a: Self, b: Self) -> Option<Self>;
    /// Whether a product of operands in these ranges may be negative zero, which no integer type
    /// holds: zero is a product of an operand that may be zero, and negative where the other may be.
    fn may_make_negative_zero(operation: NumberArithmetic, left: Self, right: Self) -> bool;
}

impl IntRangeArithmetic for IntRange {
    fn arithmetic(operation: NumberArithmetic, a: Self, b: Self) -> Option<Self> {
        operation.apply(&mut ExactRanges, a, b)
    }

    fn integer_arithmetic(operation: NumberArithmetic, a: Self, b: Self) -> Option<Self> {
        if Self::may_make_negative_zero(operation, a, b) {
            None
        } else {
            Self::arithmetic(operation, a, b)
        }
    }

    fn may_make_negative_zero(operation: NumberArithmetic, left: Self, right: Self) -> bool {
        let zero = IntRange::singleton(0);
        operation == NumberArithmetic::Multiply
            && ((left.contains(zero) && right.min < 0) || (right.contains(zero) && left.min < 0))
    }
}
