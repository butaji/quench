//! Strict equality of heap values: strings and BigInts are equal by contents, every other
//! heap value only to itself.
use super::*;

impl Vm {
    /// `strict_equal` of two values that are no Numbers and not identical: equal strings or
    /// BigInts, of equal contents.
    #[inline(always)]
    pub fn heap_values_strictly_equal(&self, a: Value, b: Value) -> bool {
        a.is_heap() && b.is_heap() && self.distinct_heap_values_equal(a, b)
    }

    /// Whether `===` with `value` on either side is the identity of the two values' bits: `value`
    /// is no Number and no heap value compared by content (a string, a BigInt or an exact int64).
    pub fn identity_comparable(&self, value: Value) -> bool {
        value.as_number().is_none()
            && (!value.is_heap()
                || (self.heap.string(value).is_none()
                    && !matches!(
                        self.heap.get(value),
                        Some(Cell::BigInt(_) | Cell::ExactInt64(_))
                    )))
    }

    /// `heap_values_strictly_equal` of two distinct heap values, as the lane's `===` proved
    /// them before it left a pair of strings or BigInt cells here.
    #[inline(always)]
    pub(in crate::vm) fn distinct_heap_values_equal(&self, a: Value, b: Value) -> bool {
        use crate::value::DistinctHeapPair::{Slots, Strings, Unequal};
        match a.distinct_heap_pair(b) {
            Unequal => false,
            Strings => {
                matches!((self.heap.string(a), self.heap.string(b)), (Some(a), Some(b)) if a == b)
            }
            Slots => {
                matches!(
                    (self.heap.get(a), self.heap.get(b)),
                    (Some(Cell::BigInt(a)), Some(Cell::BigInt(b))) if a == b
                ) || matches!(
                    (self.heap.get(a), self.heap.get(b)),
                    (Some(Cell::ExactInt64(a)), Some(Cell::ExactInt64(b))) if a == b
                )
            }
        }
    }
}

#[cfg(test)]
#[path = "strict_equality_tests.rs"]
mod tests;
