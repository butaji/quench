/// The magnitude bits within which a signed 64-bit word holds an integer Number and the sum,
/// difference or product of two int32s without wrapping: the span of `IntRange::WORD`.
pub(crate) const WORD_BITS: u32 = i64::BITS - 2;

/// The significand bits of a binary64: the integers within `IntRange::EXACT` are the Numbers
/// that hold them exactly, so a 64-bit word of that span and the Number are the same value.
pub(crate) const EXACT_BITS: u32 = f64::MANTISSA_DIGITS;

/// A closed interval of integers a Number may hold, exact over `i64`: arithmetic on ranges is
/// mathematical, not wrapping, and a result `None` where it leaves even `i64`. Whether a range
/// fits int32 (`fits_int32`) is the caller's question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntRange {
    pub min: i64,
    pub max: i64,
}

impl IntRange {
    /// The span of int32: what an int32-represented value holds at widest, and where widening settles.
    pub const FULL: Self = Self {
        min: i32::MIN as i64,
        max: i32::MAX as i64,
    };

    /// The span of a length or index: int32's non-negative half.
    pub const NON_NEGATIVE: Self = Self {
        min: 0,
        max: Self::FULL.max,
    };

    /// The widest span integer arithmetic over int32s stays within without wrapping an i64,
    /// where widening settles a range that left int32: a result outside it has no range.
    pub const WORD: Self = Self {
        min: -(1 << WORD_BITS),
        max: 1 << WORD_BITS,
    };

    /// The integers a Number holds exactly.
    pub const EXACT: Self = Self {
        min: -(1 << EXACT_BITS),
        max: 1 << EXACT_BITS,
    };

    /// What an int32 observed to be `value` gives a later entry to guard once: its sign.
    pub const fn entering(value: i32) -> Self {
        if value >= 0 {
            Self::NON_NEGATIVE
        } else {
            Self::FULL
        }
    }

    pub fn singleton(value: impl Into<i64>) -> Self {
        let value = value.into();
        Self {
            min: value,
            max: value,
        }
    }

    pub fn packed() -> Self {
        let half = 1_i64 << (crate::encoding::NarrowLayout::INTEGER_BITS - 1);
        Self {
            min: -half,
            max: half - 1,
        }
    }

    pub fn bounds(min: i64, max: i64) -> Option<Self> {
        (min <= max).then_some(Self { min, max })
    }

    pub fn fits_int32(&self) -> bool {
        Self::FULL.contains(*self)
    }

    /// The range of the binary64 Numbers the integers of `self` round to. Rounding to nearest
    /// is monotone, so the bounds' own are the range's: `self` within `EXACT`, wider beyond.
    pub fn rounded(self) -> Self {
        Self {
            min: self.min as f64 as i64,
            max: self.max as f64 as i64,
        }
    }

    pub fn join(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Open upward: the maximum to 0 (a count down that stops at zero), to int32's, or from there
    /// to `WORD`'s.
    pub(crate) fn widen_up(self) -> Self {
        Self {
            max: if self.max <= 0 {
                0
            } else if self.max <= Self::FULL.max {
                Self::FULL.max
            } else {
                Self::WORD.max
            },
            ..self
        }
    }

    /// Open downward: the minimum to 0 (a count that never goes below zero, as a recursion on
    /// `n - 1` guarded by `n < k` does), to int32's, or from there to `WORD`'s.
    pub(crate) fn widen_down(self) -> Self {
        Self {
            min: if self.min >= 0 {
                0
            } else if self.min >= Self::FULL.min {
                Self::FULL.min
            } else {
                Self::WORD.min
            },
            ..self
        }
    }

    /// `self` joined with `next`, each bound `next` moved opened a step (int32's, then
    /// `WORD`'s), so a chain of widenings is finite.
    pub fn widen(self, next: Self) -> Self {
        let hull = self.join(next);
        let up = if hull.max > self.max {
            hull.widen_up()
        } else {
            hull
        };
        if hull.min < self.min {
            up.widen_down()
        } else {
            up
        }
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        Self::bounds(self.min.max(other.min), self.max.min(other.max))
    }

    pub fn contains(self, other: Self) -> bool {
        self.min <= other.min && other.max <= self.max
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        Some(Self {
            min: self.min.checked_add(other.min)?,
            max: self.max.checked_add(other.max)?,
        })
    }

    pub fn subtract(self, other: Self) -> Option<Self> {
        Some(Self {
            min: self.min.checked_sub(other.max)?,
            max: self.max.checked_sub(other.min)?,
        })
    }

    pub fn multiply(self, other: Self) -> Option<Self> {
        let corners = [
            (self.min, other.min),
            (self.min, other.max),
            (self.max, other.min),
            (self.max, other.max),
        ];
        let [a, b, c, d] = corners.map(|(left, right)| left.checked_mul(right));
        let products = [a?, b?, c?, d?];
        Some(Self {
            min: *products.iter().min()?,
            max: *products.iter().max()?,
        })
    }

    /// Sign-extended N-bit operands remain sign-extended after &, | or ^.
    /// Unlike independent known bits, this retains the correlation of high
    /// bits with the sign even when the input interval crosses zero.
    pub fn bitwise_hull(self, other: Self) -> Self {
        let inputs = self.join(other);
        let magnitude = [inputs.min, inputs.max].map(|value| value.max(!value) as u64);
        let width = u64::BITS - (magnitude[0] | magnitude[1]).leading_zeros() + 1;
        let half = 1_i64 << (width - 1);
        Self {
            min: -half,
            max: half - 1,
        }
    }

    pub fn shift_right(self, count: Self) -> Option<Self> {
        if count.min != count.max {
            return None;
        }
        let shift = (count.min as u32) & super::WORD32_SHIFT_MASK;
        Some(Self {
            min: self.min >> shift,
            max: self.max >> shift,
        })
    }

    /// The range of `self >>> count` where `count` is one known shift of nonzero amount. A
    /// shift of 1 or more leaves [0, 2^31); a non-negative operand shifts its bounds. Any other
    /// operand is reinterpreted as a uint32 first, so only the upper bound of the shifted uint32
    /// is known. A zero shift keeps the uint32, which is not an int32: `None`.
    pub fn shift_right_unsigned(self, count: Self) -> Option<Self> {
        if count.min != count.max {
            return None;
        }
        let shift = (count.min as u32) & super::WORD32_SHIFT_MASK;
        if shift == 0 {
            return None;
        }
        if self.min >= 0 {
            return Some(Self {
                min: self.min >> shift,
                max: self.max >> shift,
            });
        }
        Some(Self {
            min: 0,
            max: i64::from(u32::MAX >> shift),
        })
    }
}

#[cfg(test)]
mod widening_tests {
    use super::IntRange;

    #[test]
    fn widening_covers_both_inputs_and_stabilizes_at_each_threshold() {
        let bounds = [
            IntRange::WORD.min,
            IntRange::FULL.min - 1,
            IntRange::FULL.min,
            -1,
            0,
            1,
            IntRange::FULL.max,
            IntRange::FULL.max + 1,
            IntRange::WORD.max,
        ];
        for x in bounds {
            for y in bounds {
                let old = IntRange::singleton(x);
                let next = IntRange::singleton(y);
                let widened = old.widen(next);
                assert!(widened.contains(old) && widened.contains(next));
                assert_eq!(widened.widen(next), widened);
                assert!(IntRange::WORD.contains(widened));
            }
        }
    }
}
