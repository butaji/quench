//! The number views of a value: constructing a Number, its integer and double forms, and
//! the operand classification arithmetic reads.

use super::*;

impl Value {
    /// A Number: integral values in `i32` range other than -0 are stored as integers, NaN
    /// canonically. A value is integral exactly when its truncation converts back to the
    /// same bits, which also excludes -0 (+0's bits differ) and NaN.
    #[inline]
    pub fn number(value: f64) -> Self {
        Self::number_inline(value)
    }

    /// `number`, inlined where it is the hot path's own boxing (a typed or double element read). Its int32
    /// rule is `exact_int32`'s (truncation that converts back to the same bits), ordered for the boxing's
    /// branches: a fraction leaves first, then NaN, then `-0`.
    #[inline(always)]
    pub(crate) fn number_inline(value: f64) -> Self {
        let integer = truncate_to_i32(value);
        let back = f64::from(integer);
        // Ordered and unequal (`fcmp one`): a non-integral double, never NaN, stored as its bits
        // with no further test. Equal or unordered is left. `!=` would be unordered-or-unequal
        // (`fcmp une`) and store a NaN's own bits, which may be a tagged word.
        if back < value || back > value {
            return Self(value.to_bits());
        }
        if value.is_nan() {
            std::hint::cold_path();
            return Self(CANONICAL_NAN);
        }
        // Integral; -0 (which equals +0) keeps its sign as a double.
        if integer != 0 || value.to_bits() == 0 {
            return Self::integer(integer);
        }
        Self(value.to_bits())
    }

    /// `number` without branches, for loops over many values: the same encoding, chosen by
    /// selects so that a column of mixed integral and fractional doubles costs the same per value.
    #[inline(always)]
    pub fn number_unpredictable(value: f64) -> Self {
        let integer = truncate_to_i32(value);
        // `&` and `|`, not `&&` and `||`: no branch between the tests.
        let integral = (f64::from(integer) == value) & ((integer != 0) | (value.to_bits() == 0));
        let double =
            std::hint::select_unpredictable(value.is_nan(), CANONICAL_NAN, value.to_bits());
        Self(std::hint::select_unpredictable(
            integral,
            Self::integer(integer).0,
            double,
        ))
    }

    /// `number` of a value an `i32` operation overflowed to: outside the `i32` integers and
    /// never NaN, so `number` stores its bits as they are; inline, where `number` is a call.
    #[inline(always)]
    pub(crate) fn overflowed_integer(value: f64) -> Self {
        debug_assert_eq!(Self::number(value).0, value.to_bits());
        Self(value.to_bits())
    }

    #[inline(always)]
    pub fn integer(value: i32) -> Self {
        IntegerEncoding::TAG.encode(value)
    }

    /// A count or index as a Number, as `number` stores it: an integer within `i32`, without
    /// the float round trip `number` makes to find that out.
    #[inline(always)]
    pub fn length(value: usize) -> Self {
        match i32::try_from(value) {
            Ok(value) => Self::integer(value),
            Err(_) => Self::long_length(value),
        }
    }

    /// `length` of a count past the `i32` integers, out of line so that `length` stays a
    /// tag `or` wherever it is mapped over an option.
    #[cold]
    #[inline(never)]
    fn long_length(value: usize) -> Self {
        Self::number(value as f64)
    }

    /// A 64-bit Wasm payload held in place. Every payload outside the tag
    /// space already reads as an untagged value, so only tag-space payloads
    /// need a heap box (`Cell::WasmBits64`); a static Wasm type tells the
    /// two encodings of a slot apart from its 32-bit integer encoding.
    #[inline(always)]
    pub fn from_bits64(bits: u64) -> Option<Self> {
        let value = Self(bits);
        (!value.is_tagged()).then_some(value)
    }

    /// The value's encoding, which a snapshot writes as is: it restores every heap index the
    /// value names at the same index (`crate::snapshot`).
    #[inline]
    pub const fn to_bits(self) -> u64 {
        self.0
    }

    /// A value `to_bits` gave, read back from a snapshot of the same heap layout.
    #[inline]
    pub fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// The 64-bit Wasm payload a value holds in place.
    #[inline(always)]
    pub fn bits64(self) -> Option<u64> {
        (!self.is_tagged()).then_some(self.0)
    }

    /// Whether the value is a Number stored as a double: no tag claims its bits.
    #[inline(always)]
    pub fn is_double(self) -> bool {
        !self.is_tagged()
    }

    #[inline(always)]
    pub fn as_int(self) -> Option<i32> {
        ((self.0 & TAG_MASK) == TAG_INT).then_some(self.0 as u32 as i32)
    }

    /// The int32 a Number value denotes, other than -0: `exact_int32` of its number. It reads a double-encoded
    /// integral value too (a `Float64` constant's, which the loader keeps as a double), where `as_int` reads only
    /// the int32 encoding. The one classification every tier's constant word asks.
    #[inline(always)]
    pub fn number_int32(self) -> Option<i32> {
        exact_int32(self.as_number()?)
    }

    /// The bits of a slot whose Wasm type is statically f64, for an operator
    /// whose result depends on a NaN operand only through being a NaN (float
    /// arithmetic and comparison). A boxed payload's bits are a quiet NaN, so
    /// such an operator sees a NaN exactly where the payload is one.
    #[inline]
    pub const fn float_bits64(self) -> u64 {
        self.0
    }

    /// A float arithmetic result held in place. A NaN whose bits fall in the
    /// tag space becomes the canonical NaN: arithmetic may produce any
    /// arithmetic NaN, and the canonical one is.
    #[inline(always)]
    pub fn from_float_bits64(bits: u64) -> Self {
        let value = Self(bits);
        if value.is_tagged() {
            // Only a NaN whose payload collides with a tag: a predicted
            // branch keeps the check off the result's dependency chain,
            // where a conditional move would lengthen every float chain.
            std::hint::cold_path();
            Self(CANONICAL_NAN)
        } else {
            value
        }
    }

    /// The 32-bit payload of a slot whose Wasm type is statically i32 or f32.
    #[inline]
    pub const fn wasm_bits32(self) -> u32 {
        self.0 as u32
    }

    /// The word's distance above the int32 tag, as an index: an int32 `k >= 0` gives `k`; a
    /// negative int32 gives at least 2^31; any other value gives at least 2^32 or wraps past
    /// 2^48, since no double's bits fall in the int32 tag's range (NaN is canonical). So one
    /// unsigned compare against a bound below 2^31 is the tag test, the sign test and the
    /// bounds test together.
    #[inline(always)]
    pub(crate) fn int_key_offset(self) -> usize {
        self.0.wrapping_sub(TAG_INT) as usize
    }

    #[inline(always)]
    pub fn int_pair(left: Self, right: Self) -> Option<(i32, i32)> {
        let tags = (left.0 ^ TAG_INT) | (right.0 ^ TAG_INT);
        (tags & TAG_MASK == 0).then_some((left.0 as u32 as i32, right.0 as u32 as i32))
    }

    /// Whether the value is an int32, tested on the shifted tag field as `as_number` tests
    /// it, so that after an `as_number` of the same value LLVM reuses that test (a double's
    /// field already failed it) instead of masking the word again.
    #[inline(always)]
    pub(crate) fn has_int_tag_field(self) -> bool {
        (self.0 >> TAG_SHIFT) as u32 == (TAG_INT >> TAG_SHIFT) as u32
    }

    /// The Number this value holds. Doubles are tested first: arithmetic that reaches this
    /// conversion has already handled the integer pair.
    #[inline(always)]
    pub fn as_number(self) -> Option<f64> {
        // One shifted tag field for both tests: a mask-and-compare integer test beside the
        // range test let LLVM evaluate both with flag materializations and a select (14
        // instructions per operand) where a double needs four.
        let field = (self.0 >> TAG_SHIFT) as u32;
        if !self.is_tagged() {
            Some(f64::from_bits(self.0))
        } else if field == (TAG_INT >> TAG_SHIFT) as u32 {
            Some(f64::from(self.0 as u32 as i32))
        } else {
            None
        }
    }

    /// `as_number` without branches, for loops over many values: whether the value is a
    /// Number, whether it is an int32 (whose payload is its low 32 bits), and its bits as a
    /// double (the Number itself when it is a double).
    #[inline(always)]
    pub fn number_parts(self) -> (bool, bool, f64) {
        let int = self.has_int_tag_field();
        (int || !self.is_tagged(), int, f64::from_bits(self.0))
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    /// Both operands as Numbers.
    #[inline(always)]
    pub(crate) fn number_pair(left: Self, right: Self) -> Option<(f64, f64)> {
        Some((left.as_number()?, right.as_number()?))
    }

    /// The operands' classification as `int_pair` and then `number_pair` would give it, with
    /// one tag test per operand: the combined int32 test first (`int_pair`), and only when
    /// it fails, each operand classified once by `number_parts`. An int32 operand's double
    /// is its integer value, the same `as_number` makes of it, so `Numbers` carries the
    /// bits `number_pair` returns.
    #[inline(always)]
    pub fn numeric_pair(left: Self, right: Self) -> NumericPair {
        if let Some((a, b)) = Self::int_pair(left, right) {
            return NumericPair::Ints(a, b);
        }
        let (left_number, left_int, left_bits) = left.number_parts();
        let (right_number, right_int, right_bits) = right.number_parts();
        if !(left_number && right_number) {
            return NumericPair::Other;
        }
        NumericPair::Numbers(
            if left_int {
                f64::from(left.0 as u32 as i32)
            } else {
                left_bits
            },
            if right_int {
                f64::from(right.0 as u32 as i32)
            } else {
                right_bits
            },
        )
    }

    #[inline]
    pub fn as_bool(self) -> Option<bool> {
        ((self.0 & TAG_MASK) == TAG_BOOL).then_some(self.0 & 1 != 0)
    }
}
