//! The tagged word shared by the interpreter and stencil compiler. Only the
//! unclassified word can be made from arbitrary bits. Narrowing owns the tag test.
use super::value_encoding::*;
use core::marker::PhantomData;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(stencil_build, derive(Debug))]
#[repr(transparent)]
pub struct Value<F = ()>(pub(super) u64, PhantomData<F>);

struct Int32;
struct Double;

impl Value {
    pub const UNDEFINED: Self = Self::from_bits(TAG_UNDEFINED);
    pub const NULL: Self = Self::from_bits(TAG_NULL);
    pub const FALSE: Self = Self::from_bits(TAG_BOOL);
    pub const TRUE: Self = Self::from_bits(TAG_TRUE);
    pub const DELETED: Self = Self::from_bits(TAG_DELETED);
    pub(crate) const NAN: Self = Self::from_bits(CANONICAL_NAN);

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits, PhantomData)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn to_bits(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn boolean(value: bool) -> Self {
        if value { Self::TRUE } else { Self::FALSE }
    }

    #[inline]
    pub const fn is_deleted(self) -> bool {
        self.0 == TAG_DELETED
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn as_int(self) -> Option<i32> {
        if is_int_bits(self.0) {
            Some(Value::<Int32>(self.0, PhantomData).payload())
        } else {
            None
        }
    }

    /// A combined proof admits both payloads with one branch.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn int_pair(left: Self, right: Self) -> Option<(i32, i32)> {
        let tags = (left.0 ^ TAG_INT) | (right.0 ^ TAG_INT);
        if tags & TAG_MASK != 0 {
            return None;
        }
        let left = Value::<Int32>(left.0, PhantomData);
        let right = Value::<Int32>(right.0, PhantomData);
        Some((left.payload(), right.payload()))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn double(self) -> Option<Value<Double>> {
        is_double_bits(self.0).then_some(Value(self.0, PhantomData))
    }

    /// Arithmetic has usually handled the integer pair before this conversion.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn as_number(self) -> Option<f64> {
        self.double()
            .map(Value::<Double>::payload)
            .or_else(|| self.as_int().map(f64::from))
    }

    /// An integral binary64 can denote an exact int32. Preserve negative zero.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn number_int32(self) -> Option<i32> {
        self.as_int()
            .or_else(|| super::number_conversion::exact_int32(self.double()?.payload()))
    }
}

impl Value<Int32> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn payload(self) -> i32 {
        self.0 as u32 as i32
    }
}

impl Value<Double> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn payload(self) -> f64 {
        f64::from_bits(self.0)
    }
}
