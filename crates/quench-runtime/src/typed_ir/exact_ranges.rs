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

impl IntRange {
    /// The exact range of the int32 `operation` over operands of ranges `a` and `b`: it may
    /// leave int32 (`IntRange::fits_int32`), which is where the operation overflows.
    pub fn arithmetic(operation: NumberArithmetic, a: Self, b: Self) -> Option<Self> {
        operation.apply(&mut ExactRanges, a, b)
    }
}
