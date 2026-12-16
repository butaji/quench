//! The language-type sets: a `Languages` is a bit map of language types, the one owner of the bit
//! map that `Type::language`, `Type::languages` and declared TypeScript types share.

use super::super::ValueType;

/// Every language type: the set `Type::ANY` holds, and the declared set of a type with no
/// closed set of language types.
pub const ANY_LANGUAGES: u16 = u16::MAX;

/// A set of language types as a bit map: bit `kind as u16` names `kind`. The one owner of the
/// bit map that `Type::language`, `Type::languages` and declared TypeScript types share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(transparent)]
pub struct Languages(pub u16);

impl Languages {
    pub const EMPTY: Self = Self(0);

    /// The set holding only `kind`.
    #[inline]
    pub const fn of(kind: ValueType) -> Self {
        Self(1 << kind as u16)
    }

    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    #[inline]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    #[inline(always)]
    pub const fn contains(self, kind: ValueType) -> bool {
        self.0 & Self::of(kind).0 != 0
    }
}

/// A set of language types is a lattice by bit order: `join` is the union, `meet` the intersection.
crate::bit_lattice!(Languages, top = Languages(ANY_LANGUAGES), bottom = Languages::EMPTY);

/// The language bit of `kind` in a language set: `Languages::of(kind).bits()`.
#[inline(always)]
pub const fn language_bit(kind: ValueType) -> u16 {
    Languages::of(kind).bits()
}
