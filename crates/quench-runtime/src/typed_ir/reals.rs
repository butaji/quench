//! Binary64 intervals: the Numbers a value may be, as the closed interval of their magnitudes on
//! the real line with the IEEE members an interval cannot say (`-0`, NaN), and whether every
//! member is integral. Every IEEE `+`, `-`, `*` and `/` rounds monotonically in each operand, so
//! the operation at the box's corners bounds every result with no outward rounding (Miné,
//! "Relational abstract domains for the detection of floating-point run-time errors", ESOP 2004,
//! bounds the real result; a bound of the binary64 result is the rounded corner itself).

use super::IntRange;

/// The Numbers a value may be: those in `low..=high` (`+0` for a zero within it), `-0` where
/// `negative_zero`, NaN where `nan`; `integral` where every non-NaN member is an integer or an
/// infinity. An empty interval has `low > high`. Bounds are never NaN and never `-0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reals {
    pub low: f64,
    pub high: f64,
    pub negative_zero: bool,
    pub nan: bool,
    pub integral: bool,
}

impl Eq for Reals {}

impl std::hash::Hash for Reals {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (self.low.to_bits(), self.high.to_bits()).hash(state);
        (self.negative_zero, self.nan, self.integral).hash(state);
    }
}

/// The open bounds a binary64's truncation is its ToInt32 within (`staged::int32`'s exact range).
const INT32_ABOVE: f64 = i32::MAX as f64 + 1.0;
const INT32_BELOW: f64 = i32::MIN as f64 - 1.0;

impl Reals {
    /// Every Number.
    pub const ANY: Self = Self {
        low: f64::NEG_INFINITY,
        high: f64::INFINITY,
        negative_zero: true,
        nan: true,
        integral: false,
    };

    /// No Number: what no path reaches.
    pub const NEVER: Self = Self {
        low: f64::INFINITY,
        high: f64::NEG_INFINITY,
        negative_zero: false,
        nan: false,
        integral: true,
    };

    /// The Number `value` alone.
    pub fn of(value: f64) -> Self {
        if value.is_nan() {
            return Self {
                nan: true,
                ..Self::NEVER
            };
        }
        let negative_zero = value == 0.0 && value.is_sign_negative();
        Self::span(value, value, negative_zero, value.trunc() == value)
    }

    /// The integers of `range` as Numbers.
    pub fn of_ints(range: IntRange) -> Self {
        Self::span(range.min as f64, range.max as f64, false, true)
    }

    /// `low..=high` with the flags given, its bounds made canonical (`+0`) and no NaN member.
    fn span(low: f64, high: f64, negative_zero: bool, integral: bool) -> Self {
        Self {
            low: low + 0.0,
            high: high + 0.0,
            negative_zero,
            nan: false,
            integral,
        }
    }

    /// Whether no non-NaN Number is a member.
    pub fn is_empty(self) -> bool {
        self.low > self.high && !self.negative_zero
    }

    /// Whether a zero (either sign) may be a member.
    pub fn may_be_zero(self) -> bool {
        self.negative_zero || (self.low <= 0.0 && self.high >= 0.0)
    }

    /// Whether a member's sign bit may be set: a negative Number or `-0`.
    fn may_be_signed(self) -> bool {
        self.negative_zero || self.low < 0.0
    }

    /// Whether an infinity may be a member.
    fn may_be_infinite(self) -> bool {
        self.low == f64::NEG_INFINITY || self.high == f64::INFINITY
    }

    /// The Numbers either of two paths reaches.
    pub fn hull(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
            negative_zero: self.negative_zero || other.negative_zero,
            nan: self.nan || other.nan,
            integral: self.integral && other.integral,
        }
    }

    /// `self` widened from `before`, a loop's earlier round: a bound that moved goes to the next
    /// threshold past it (0, then int32's bound, then its infinity) and a flag that rose stays, so
    /// a growing interval settles in at most three more rounds. A bound that keeps moving past a
    /// threshold moves on at the next round, so the thresholds only keep ranges a fixpoint proves.
    pub fn widen(self, before: Self) -> Self {
        let grown = self.hull(before);
        // A threshold bounds the interval: it lies at or past the bound it replaces (a fraction past int32's last
        // integer goes on to the infinity, or the widened interval would lose it and never settle).
        let below = |low: f64| match low {
            low if low >= 0.0 => 0.0,
            low if low >= f64::from(i32::MIN) => f64::from(i32::MIN),
            _ => f64::NEG_INFINITY,
        };
        let above = |high: f64| match high {
            high if high <= 0.0 => 0.0,
            high if high <= f64::from(i32::MAX) => f64::from(i32::MAX),
            _ => f64::INFINITY,
        };
        Self {
            low: if grown.low < before.low {
                below(grown.low)
            } else {
                grown.low
            },
            high: if grown.high > before.high {
                above(grown.high)
            } else {
                grown.high
            },
            ..grown
        }
    }

    /// The int32 range every member is, where each is an int32 and none is `-0` or NaN.
    pub fn int32(self) -> Option<IntRange> {
        let exact = self.integral && !self.nan && !self.negative_zero && !self.is_empty();
        (exact && self.low > INT32_BELOW && self.high < INT32_ABOVE).then_some(IntRange {
            min: self.low as i64,
            max: self.high as i64,
        })
    }

    /// The int32 range ToInt32 of every member lies in, where each truncates to an int32 with no
    /// wrap (a NaN or `-0` is 0).
    pub fn truncated(self) -> Option<IntRange> {
        (self.low > INT32_BELOW && self.high < INT32_ABOVE).then(|| {
            let zero = IntRange::singleton(0);
            let (min, max) = (self.low.trunc() as i64, self.high.trunc() as i64);
            let range = IntRange { min, max };
            match self.nan || self.is_empty() {
                true => range.join(zero),
                false => range,
            }
        })
    }

    /// The negation of every member: the interval mirrored, `-0` a member where `+0` was.
    pub fn negate(self) -> Self {
        Self {
            low: -self.high + 0.0,
            high: -self.low + 0.0,
            negative_zero: self.low <= 0.0 && self.high >= 0.0,
            ..self
        }
    }

    /// The hull of `results`, the corners of an operation on two boxes, the NaN corners left out.
    fn corners(results: [f64; 4]) -> (f64, f64) {
        let numbers = results.into_iter().filter(|result| !result.is_nan());
        numbers.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), result| {
            (low.min(result), high.max(result))
        })
    }

    /// The results of `operation` at the four corners of the boxes `self` and `other`.
    fn at_corners(self, other: Self, operation: impl Fn(f64, f64) -> f64) -> [f64; 4] {
        [
            operation(self.low, other.low),
            operation(self.low, other.high),
            operation(self.high, other.low),
            operation(self.high, other.high),
        ]
    }

    /// `low..=high` of a result whose zero may be `-0` where `signed`, NaN where `nan`.
    fn result(bounds: (f64, f64), signed: bool, nan: bool, integral: bool) -> Self {
        let mut result = Self::span(bounds.0, bounds.1, false, integral);
        result.negative_zero = signed && result.may_be_zero();
        result.nan = nan;
        result
    }
}

impl std::ops::Add for Reals {
    type Output = Self;

    /// The sum of every pair of members: NaN where an operand may be, or infinities of both signs
    /// may meet; `-0` only from `-0 + -0`.
    fn add(self, other: Self) -> Self {
        if let Some(only) = self.either_empty(other) {
            return only;
        }
        let opposite_infinities = self.reaches_up(other) || other.reaches_up(self);
        let bounds = Self::corners(self.at_corners(other, |x, y| x + y));
        let mut sum = Self::result(bounds, false, false, self.integral && other.integral);
        sum.negative_zero = self.negative_zero && other.negative_zero;
        sum.nan = self.nan || other.nan || opposite_infinities;
        sum
    }
}

impl Reals {
    /// The difference of every pair: the sum with the negation (IEEE `x - y` is `x + -y`).
    pub fn subtract(self, other: Self) -> Self {
        self + other.negate()
    }

    /// The product of every pair: NaN where `0 × ∞` may meet; `-0` where the product may be zero
    /// and a factor's sign may be set (an underflow keeps the sign).
    pub fn multiply(self, other: Self) -> Self {
        if let Some(only) = self.either_empty(other) {
            return only;
        }
        let zero_infinity = self.zero_times_infinity(other) || other.zero_times_infinity(self);
        let bounds = Self::corners(self.at_corners(other, |x, y| x * y));
        let signed = self.may_be_signed() || other.may_be_signed();
        let nan = self.nan || other.nan || zero_infinity;
        Self::result(bounds, signed, nan, self.integral && other.integral)
    }

    /// The quotient of every pair: any Number where the divisor may be zero (NaN where the
    /// dividend may be too), else the corners; NaN where `∞ / ∞` may meet.
    pub fn divide(self, other: Self) -> Self {
        if let Some(only) = self.either_empty(other) {
            return only;
        }
        let signed = self.may_be_signed() || other.may_be_signed();
        let infinities = self.may_be_infinite() && other.may_be_infinite();
        let nan = self.nan || other.nan || infinities;
        if other.may_be_zero() {
            let bounds = (f64::NEG_INFINITY, f64::INFINITY);
            return Self::result(bounds, signed, nan || self.may_be_zero(), false);
        }
        let bounds = Self::corners(self.at_corners(other, |x, y| x / y));
        Self::result(bounds, signed, nan, false)
    }

    /// The remainder of every pair (`%`, the dividend's sign): within the dividend and below the
    /// divisor's magnitude; NaN where the divisor may be zero or the dividend infinite.
    pub fn remainder(self, other: Self) -> Self {
        if let Some(only) = self.either_empty(other) {
            return only;
        }
        let magnitude = other.low.abs().max(other.high.abs());
        let bounds = (self.low.max(-magnitude), self.high.min(magnitude));
        let low = if self.low >= 0.0 { 0.0 } else { bounds.0 };
        let high = if self.high <= 0.0 { 0.0 } else { bounds.1 };
        let nan = self.nan || other.nan || other.may_be_zero() || self.may_be_infinite();
        let integral = self.integral && other.integral;
        Self::result((low, high), self.may_be_signed(), nan, integral)
    }

    /// What an operation with an operand of no non-NaN member makes: NaN where either may be NaN.
    fn either_empty(self, other: Self) -> Option<Self> {
        (self.is_empty() || other.is_empty()).then(|| Self::nan_only(self.nan || other.nan))
    }

    /// Whether `self` may be `+∞` while `other` may be `-∞`: a sum of them may be NaN.
    fn reaches_up(self, other: Self) -> bool {
        self.high == f64::INFINITY && other.low == f64::NEG_INFINITY
    }

    /// Whether `self` may be zero while `other` may be infinite: a product of them may be NaN.
    fn zero_times_infinity(self, other: Self) -> bool {
        self.may_be_zero() && other.may_be_infinite()
    }

    /// NaN alone where `nan`, else nothing.
    fn nan_only(nan: bool) -> Self {
        Self { nan, ..Self::NEVER }
    }

    /// Whether every member of `self` is below every member of `other` (`Some(true)`), none is
    /// (`Some(false)`, a NaN on either side compares false), or the members do not decide it.
    pub fn less_than(self, other: Self) -> Option<bool> {
        if self.is_empty() || other.is_empty() {
            return (self.nan || other.nan).then_some(false);
        }
        let never = self.low >= other.high;
        let always = self.high < other.low && !self.nan && !other.nan;
        match (always, never) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        }
    }

    /// Whether every member of `self` is at most every member of `other`, none is, or neither.
    pub fn less_equal(self, other: Self) -> Option<bool> {
        if self.is_empty() || other.is_empty() {
            return (self.nan || other.nan).then_some(false);
        }
        if self.low > other.high {
            return Some(false);
        }
        (self.high <= other.low && !self.nan && !other.nan).then_some(true)
    }

    /// Whether every pair is equal (`Some(true)`), none is, or the members do not decide it.
    pub fn equal(self, other: Self) -> Option<bool> {
        let disjoint = self.high < other.low || other.high < self.low;
        if disjoint || self.is_empty() || other.is_empty() {
            return Some(false);
        }
        let point = self.low == self.high && other.low == other.high && self.low == other.low;
        (point && !self.nan && !other.nan).then_some(true)
    }
}
