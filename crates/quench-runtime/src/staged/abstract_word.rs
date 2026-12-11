//! The abstract word: what a build knows of a 64-bit machine word without its run, as the bits it
//! knows (a tristate number: `value` holds the known bits, `mask` the unknown ones) together with
//! the unsigned interval the word lies in. The two are reduced against each other after every
//! operation. Every row of the one semantics runs over it (`staged::abstract_stage`), so a fact of
//! a register (its tag, its int32 range, a Boolean's byte) is derived from the row the interpreter
//! runs, never written per operation. The transfer of each machine operation is the standard one
//! of the two domains (tristate numbers: Vishwanathan et al., CGO 2022; intervals: Cousot and
//! Cousot, POPL 1977); each is checked against the concrete operation on sampled members.

/// The low 32 bits of a word: what a 32-bit operation reads and a zero-extended result holds.
const LOW_32: u64 = u32::MAX as u64;
/// A 64-bit shift's count bits (a shift takes its count modulo the width).
const SHIFT_64: u64 = (u64::BITS - 1) as u64;
/// A 32-bit shift's count bits.
const SHIFT_32: u32 = u32::BITS - 1;
/// The sign bit of an int32 in the low half.
const SIGN_32: u64 = 1 << SHIFT_32;

/// An abstract 64-bit word: every concrete word `w` with `w & !mask == value` and `low <= w <= high`.
/// Bottom (no word) is `low > high`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AbstractWord {
    value: u64,
    mask: u64,
    low: u64,
    high: u64,
}

/// An abstract condition: what the build knows of a test's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AbstractCond {
    /// Holds on every member.
    True,
    /// Holds on none.
    False,
    /// Holds on some members and not on others, or the build cannot tell.
    Unknown,
}

impl AbstractCond {
    /// The condition of a known outcome.
    pub const fn of(known: bool) -> Self {
        if known { Self::True } else { Self::False }
    }

    /// The outcome, where it is known.
    /// The condition an answer that may be unknown decides.
    pub const fn of_option(known: Option<bool>) -> Self {
        match known {
            Some(known) => Self::of(known),
            None => Self::Unknown,
        }
    }

    pub const fn known(self) -> Option<bool> {
        match self {
            Self::True => Some(true),
            Self::False => Some(false),
            Self::Unknown => None,
        }
    }

    pub const fn not(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Unknown => Self::Unknown,
        }
    }

    /// The disjunction: true where either holds.
    pub const fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::True, _) | (_, Self::True) => Self::True,
            (Self::False, Self::False) => Self::False,
            _ => Self::Unknown,
        }
    }

    /// The conjunction: true where both hold.
    pub const fn and(self, other: Self) -> Self {
        self.not().or(other.not()).not()
    }

    /// The condition that holds where `always` does and fails where `never` does, else unknown.
    pub const fn decided(always: bool, never: bool) -> Self {
        match (always, never) {
            (true, _) => Self::True,
            (_, true) => Self::False,
            _ => Self::Unknown,
        }
    }

    /// The condition either of two paths reaches.
    pub const fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::True, Self::True) => Self::True,
            (Self::False, Self::False) => Self::False,
            _ => Self::Unknown,
        }
    }

    /// `then` where `self` holds, else `otherwise`.
    pub const fn pick(self, then: Self, otherwise: Self) -> Self {
        match self {
            Self::True => then,
            Self::False => otherwise,
            Self::Unknown => then.join(otherwise),
        }
    }
}

impl AbstractWord {
    /// Every word.
    pub const TOP: Self = Self {
        value: 0,
        mask: u64::MAX,
        low: 0,
        high: u64::MAX,
    };

    /// No word: what an unreached path defines.
    pub const BOTTOM: Self = Self {
        value: 0,
        mask: 0,
        low: 1,
        high: 0,
    };

    /// The one word `bits`.
    pub const fn constant(bits: u64) -> Self {
        Self {
            value: bits,
            mask: 0,
            low: bits,
            high: bits,
        }
    }

    /// The words in `low..=high`.
    pub fn interval(low: u64, high: u64) -> Self {
        Self::from_parts(0, u64::MAX, low, high)
    }

    /// The words whose bits outside `mask` are `value`'s.
    pub fn bits(value: u64, mask: u64) -> Self {
        Self::from_parts(value, mask, 0, u64::MAX)
    }

    /// The low `bits` bits unknown, the rest zero: a zero-extended load of that width.
    pub fn width(bits: u32) -> Self {
        let mask = if bits >= u64::BITS {
            u64::MAX
        } else {
            (1u64 << bits) - 1
        };
        Self::from_parts(0, mask, 0, mask)
    }

    /// The reduced word of both descriptions: the interval clipped to the bits' extremes, and the bits
    /// the interval fixes (the common prefix of its ends) made known.
    fn from_parts(value: u64, mask: u64, low: u64, high: u64) -> Self {
        let value = value & !mask;
        let (low, high) = (low.max(value), high.min(value | mask));
        if low > high {
            return Self::BOTTOM;
        }
        // The interval's ends agree on every bit above their highest difference: those bits are known.
        let differ = low ^ high;
        let prefix = match differ {
            0 => u64::MAX,
            _ => !(u64::MAX >> differ.leading_zeros()),
        };
        if (low ^ value) & prefix & !mask != 0 {
            return Self::BOTTOM;
        }
        let mask = mask & !prefix;
        let value = ((value & !prefix) | (low & prefix)) & !mask;
        let (low, high) = (low.max(value), high.min(value | mask));
        if low > high {
            return Self::BOTTOM;
        }
        Self {
            value,
            mask,
            low,
            high,
        }
    }

    pub const fn is_bottom(self) -> bool {
        self.low > self.high
    }

    /// The one word this is, where it is one.
    pub const fn as_constant(self) -> Option<u64> {
        if !self.is_bottom() && self.low == self.high {
            Some(self.low)
        } else {
            None
        }
    }

    pub const fn low(self) -> u64 {
        self.low
    }

    pub const fn high(self) -> u64 {
        self.high
    }

    /// The bits known: (`value`, `mask`), a bit of `mask` unknown.
    pub const fn known_bits(self) -> (u64, u64) {
        (self.value, self.mask)
    }

    /// Whether `bits` is a member.
    pub const fn contains(self, bits: u64) -> bool {
        bits & !self.mask == self.value && self.low <= bits && bits <= self.high
    }

    /// The words either of two paths reaches.
    pub fn join(self, other: Self) -> Self {
        if self.is_bottom() {
            return other;
        }
        if other.is_bottom() {
            return self;
        }
        let mask = self.mask | other.mask | (self.value ^ other.value);
        Self::from_parts(
            self.value & !mask,
            mask,
            self.low.min(other.low),
            self.high.max(other.high),
        )
    }

    /// The words both describe.
    pub fn meet(self, other: Self) -> Self {
        if self.is_bottom() || other.is_bottom() {
            return Self::BOTTOM;
        }
        let both_known = !self.mask & !other.mask;
        if (self.value ^ other.value) & both_known != 0 {
            return Self::BOTTOM;
        }
        Self::from_parts(
            self.value | other.value,
            self.mask & other.mask,
            self.low.max(other.low),
            self.high.min(other.high),
        )
    }

    /// Whether every member of `self` is one of `other`'s.
    pub fn within(self, other: Self) -> bool {
        self.is_bottom() || self.meet(other) == self
    }

    /// `operation` of each pair of constants, or the bits' and interval's own transfer.
    fn lift(
        self,
        other: Self,
        concrete: impl Fn(u64, u64) -> u64,
        abstract_: impl Fn(Self, Self) -> Self,
    ) -> Self {
        if self.is_bottom() || other.is_bottom() {
            return Self::BOTTOM;
        }
        match (self.as_constant(), other.as_constant()) {
            (Some(a), Some(b)) => Self::constant(concrete(a, b)),
            _ => abstract_(self, other),
        }
    }

    /// The wrapping sum.
    pub fn add(self, other: Self) -> Self {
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

    /// The wrapping difference.
    pub fn sub(self, other: Self) -> Self {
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

    /// The wrapping product: exact of constants, else the trailing zeros both factors' known low
    /// bits fix.
    pub fn mul(self, other: Self) -> Self {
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

    pub fn and(self, other: Self) -> Self {
        self.lift(
            other,
            |a, b| a & b,
            |a, b| {
                let value = a.value & b.value;
                let mask = (a.value | a.mask) & (b.value | b.mask) & !value;
                Self::from_parts(value, mask, 0, a.high.min(b.high))
            },
        )
    }

    pub fn or(self, other: Self) -> Self {
        self.lift(
            other,
            |a, b| a | b,
            |a, b| {
                let value = a.value | b.value;
                let mask = (a.mask | b.mask) & !value;
                Self::from_parts(value, mask, a.low.max(b.low), u64::MAX)
            },
        )
    }

    pub fn xor(self, other: Self) -> Self {
        self.lift(
            other,
            |a, b| a ^ b,
            |a, b| {
                let mask = a.mask | b.mask;
                Self::from_parts((a.value ^ b.value) & !mask, mask, 0, u64::MAX)
            },
        )
    }

    /// The logical right shift by a count below 64; an unknown count shifts by any of its members.
    pub fn shr(self, count: Self) -> Self {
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

    /// The left shift by a constant count below 64.
    pub fn shl(self, shift: u32) -> Self {
        let shift = shift & SHIFT_64 as u32;
        if self.is_bottom() {
            return Self::BOTTOM;
        }
        let interval = match self.high.checked_shl(shift) {
            Some(high) if high >> shift == self.high => (self.low << shift, high),
            _ => (0, u64::MAX),
        };
        Self::from_parts(
            self.value << shift,
            self.mask << shift,
            interval.0,
            interval.1,
        )
    }

    /// The low 32 bits, zero-extended.
    pub fn low32(self) -> Self {
        if self.is_bottom() {
            return Self::BOTTOM;
        }
        let interval = if self.high <= LOW_32 {
            (self.low, self.high)
        } else if self.low >> u32::BITS == self.high >> u32::BITS {
            (self.low & LOW_32, self.high & LOW_32)
        } else {
            (0, LOW_32)
        };
        Self::from_parts(
            self.value & LOW_32,
            self.mask & LOW_32,
            interval.0,
            interval.1,
        )
    }

    /// The low 32 bits shifted right arithmetically by `shift`, zero-extended.
    pub fn sar32(self, shift: u32) -> Self {
        let low = self.low32();
        if let Some(bits) = low.as_constant() {
            return Self::constant(u64::from(
                ((bits as u32 as i32) >> (shift & SHIFT_32)) as u32,
            ));
        }
        let shift = shift & SHIFT_32;
        if low.high < SIGN_32 {
            return low.shr(Self::constant(u64::from(shift)));
        }
        // Negative int32s stay negative and keep their order.
        let shifted = |bits: u64| u64::from(((bits as u32 as i32) >> shift) as u32);
        match low.low >= SIGN_32 {
            true => Self::interval(shifted(low.low), shifted(low.high)),
            false => Self::width(u32::BITS),
        }
    }

    /// Whether `self` is below `other`, unsigned.
    pub fn ult(self, other: Self) -> AbstractCond {
        if self.is_bottom() || other.is_bottom() {
            return AbstractCond::Unknown;
        }
        if self.high < other.low {
            AbstractCond::True
        } else if self.low >= other.high {
            AbstractCond::False
        } else {
            AbstractCond::Unknown
        }
    }

    /// Whether the two are the same word.
    pub fn eq(self, other: Self) -> AbstractCond {
        if self.is_bottom() || other.is_bottom() {
            return AbstractCond::Unknown;
        }
        if let (Some(a), Some(b)) = (self.as_constant(), other.as_constant()) {
            return AbstractCond::of(a == b);
        }
        if self.meet(other).is_bottom() {
            AbstractCond::False
        } else {
            AbstractCond::Unknown
        }
    }

    /// The members `cond` keeps of `then` and `otherwise`.
    pub fn select(cond: AbstractCond, then: Self, otherwise: Self) -> Self {
        match cond {
            AbstractCond::True => then,
            AbstractCond::False => otherwise,
            AbstractCond::Unknown => then.join(otherwise),
        }
    }

    /// The members below `bound` (`ult`'s true edge).
    pub fn below(self, bound: Self) -> Self {
        match bound.high.checked_sub(1) {
            Some(high) => self.meet(Self::interval(0, high)),
            None => Self::BOTTOM,
        }
    }

    /// The members at least `bound` (`ult`'s false edge).
    pub fn at_least(self, bound: Self) -> Self {
        self.meet(Self::interval(bound.low, u64::MAX))
    }
}

#[cfg(test)]
mod tests;
