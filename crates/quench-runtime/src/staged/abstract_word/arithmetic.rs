//! The abstract word's arithmetic as the standard operator traits: the sum, difference and product
//! of every pair of members, and the logical right shift.

use super::{AbstractWord, SHIFT_64};

impl std::ops::Add for AbstractWord {
    type Output = Self;

    /// The wrapping sum.
    fn add(self, other: Self) -> Self {
        self.lift(other, u64::wrapping_add, |a, b| {
            let sum_mask = a.mask.wrapping_add(b.mask);
            let sum_value = a.value.wrapping_add(b.value);
            let carries = sum_mask.wrapping_add(sum_value) ^ sum_value;
            let mask = carries | a.mask | b.mask;
            let (low, low_over) = a.low.overflowing_add(b.low);
            let (high, high_over) = a.high.overflowing_add(b.high);
            let (low, high) = if low_over == high_over {
                (low, high)
            } else {
                (0, u64::MAX)
            };
            Self::from_parts(sum_value & !mask, mask, low, high)
        })
    }
}

impl std::ops::Sub for AbstractWord {
    type Output = Self;

    /// The wrapping difference.
    fn sub(self, other: Self) -> Self {
        self.lift(other, u64::wrapping_sub, |a, b| {
            let difference = a.value.wrapping_sub(b.value);
            let alpha = difference.wrapping_add(a.mask);
            let beta = difference.wrapping_sub(b.mask);
            let mask = (alpha ^ beta) | a.mask | b.mask;
            let (low, low_under) = a.low.overflowing_sub(b.high);
            let (high, high_under) = a.high.overflowing_sub(b.low);
            let (low, high) = if low_under == high_under {
                (low, high)
            } else {
                (0, u64::MAX)
            };
            Self::from_parts(difference & !mask, mask, low, high)
        })
    }
}

impl std::ops::Mul for AbstractWord {
    type Output = Self;

    /// The wrapping product: exact of constants, else the trailing zeros both factors' known low
    /// bits fix.
    fn mul(self, other: Self) -> Self {
        self.lift(other, u64::wrapping_mul, |a, b| {
            let zeros = (a.value | a.mask).trailing_zeros() + (b.value | b.mask).trailing_zeros();
            let mask = if zeros >= u64::BITS {
                0
            } else {
                u64::MAX << zeros
            };
            let interval = a
                .high
                .checked_mul(b.high)
                .map_or((0, u64::MAX), |high| (a.low * b.low, high));
            Self::from_parts(0, mask, interval.0, interval.1)
        })
    }
}

impl std::ops::Shr for AbstractWord {
    type Output = Self;

    /// The logical right shift by a count below 64; an unknown count shifts by any of its members.
    fn shr(self, count: Self) -> Self {
        self.lift(
            count,
            |a, b| a.wrapping_shr(b as u32),
            |a, b| match b.as_constant() {
                Some(shift) => {
                    let shift = (shift & SHIFT_64) as u32;
                    Self::from_parts(
                        a.value >> shift,
                        a.mask >> shift,
                        a.low >> shift,
                        a.high >> shift,
                    )
                }
                None => Self::interval(0, a.high),
            },
        )
    }
}
