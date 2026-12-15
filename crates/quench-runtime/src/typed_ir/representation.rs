//! How a value is held in machine form: the one representation enum, shared by the interpreter's typed IR, the
//! solver's proofs, the closed lowering and the b-jit stencils. This file is path-included by `quench-bjit`, so it
//! imports nothing beyond the `typed_ir` items the stencils provide (`IntRange`, `Type`).

use crate::typed_ir::{IntRange, Type};

/// How a value is held in machine form. It is also how the word of an arena slot encodes its value: a static
/// projection of the slot owner's type (`SlotType::rep`), not a fact stored apart from it. A specializer that proved
/// the owner's type under a dependency reads and writes the word in this representation with no tag test.
///
/// The word form of each variant is defined once, in `value/rep_words.rs` (`encode` and `decode`). The numeric
/// variants have a `numeric_rank`, and the wider of two is the one that holds both (`widest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rep {
    /// An int32 value. Its machine word holds the low 32 bits of the value; the closed encoding sign-extends them to
    /// 64 bits (`rep_words`).
    Int32,
    /// An integer Number of `IntRange::EXACT` in a signed 64-bit word: the Number's own value, which an index word
    /// and a sum of index words need no binary64 round trip to share.
    Int64,
    /// The Number as its IEEE double, which every Number is stored as (NaN canonical): a raw double is already a
    /// valid `Value` word, so the collector reads it as a non-reference.
    Float64,
    /// Any `Value`, as the NaN-boxed word the interpreter holds.
    Tagged,
    /// An int32 or `undefined` or `null`, as the int32-or-absent word of `ValueLayout`.
    Optional,
    /// A Number or `undefined` or `null`, as the binary64 word, with `ValueLayout`'s absent constants.
    MaybeNumber,
    /// `null` or `undefined` among objects and strings, as their words; a reference's address is the closed world's.
    Word,
    /// A boolean, as 0 or 1.
    Byte,
    /// A value the build holds whole: it has no word of its own and is never written.
    Static,
}

/// Why a reachable slot names no single representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RepRefusal {
    /// A static reference joined with another value, which no one word holds.
    StaticJoin,
    /// A type no one word holds.
    NoWord(Type),
    /// Two representations that no one representation holds together.
    Join(Rep, Rep),
}

impl std::fmt::Display for RepRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaticJoin => f.write_str("a static reference joined with another value"),
            Self::NoWord(ty) => write!(f, "a value of type {ty:?} no one word holds"),
            Self::Join(a, b) => write!(f, "a register holds both {a:?} and {b:?}"),
        }
    }
}

impl Rep {
    /// Implicit views supported by the shared emitter. Narrowing and unboxing
    /// require explicit checked operations, never a register assignment.
    #[cfg(test)]
    pub(crate) fn can_receive(self, source: Self) -> bool {
        self == source
            || self == Self::Tagged
            || (self == Self::Int64 && source == Self::Int32)
            || (self == Self::Float64 && matches!(source, Self::Int32 | Self::Int64))
    }

    /// The rank of a numeric representation, narrowest first: `Int32` 0, `Int64` 1, `Float64` 2, `Tagged` 3. The
    /// other representations have no rank.
    pub fn numeric_rank(self) -> Option<u8> {
        match self {
            Self::Int32 => Some(0),
            Self::Int64 => Some(1),
            Self::Float64 => Some(2),
            Self::Tagged => Some(3),
            Self::Optional | Self::MaybeNumber | Self::Word | Self::Byte | Self::Static => None,
        }
    }

    pub fn accepts(self, ty: Type) -> bool {
        ty != Type::NEVER
            && match self {
                Self::Int32 => ty.is_subtype(Type::INT32),
                Self::Int64 => ty
                    .int_range()
                    .is_some_and(|range| IntRange::EXACT.contains(range)),
                Self::Float64 => ty.is_subtype(Type::NUMBER),
                Self::Tagged => true,
                Self::Optional | Self::MaybeNumber | Self::Word | Self::Byte | Self::Static => false,
            }
    }

    /// The one join of two representations: the representation that holds the values of both, or a refusal where no
    /// one representation does. `Static` is the identity; `Tagged` absorbs the numeric words; the closed words join
    /// as the solver always has (an int32 and an `Optional` give `Optional`, a Number and an absent value give
    /// `MaybeNumber`). No conversion is invented: `Tagged` and `Int64` never join a word that does not hold them.
    pub fn join(a: Self, b: Self) -> Result<Self, RepRefusal> {
        use Rep::{Float64, Int32, Int64, MaybeNumber, Optional, Static, Tagged};
        Ok(match (a, b) {
            (a, b) if a == b => a,
            (Static, other) | (other, Static) => other,
            (Tagged, Int32 | Int64 | Float64) | (Int32 | Int64 | Float64, Tagged) => Tagged,
            (Int32, Int64) | (Int64, Int32) => Int64,
            (Int32 | Int64, Float64) | (Float64, Int32 | Int64) => Float64,
            (Int32, Optional) | (Optional, Int32) => Optional,
            (Int32 | Float64 | Optional | MaybeNumber, Int32 | Float64 | Optional | MaybeNumber) => MaybeNumber,
            _ => return Err(RepRefusal::Join(a, b)),
        })
    }
}

/// Whether `have` holds at least the numeric representation `want`, in the `numeric_rank` order. An unseen
/// representation (`None`) holds nothing.
pub fn at_least(have: Option<Rep>, want: Rep) -> bool {
    match (have.and_then(Rep::numeric_rank), want.numeric_rank()) {
        (Some(have), Some(want)) => have >= want,
        _ => false,
    }
}

/// The wider of two representations in the `numeric_rank` order, where `None` (unseen) is narrower than any. Ties keep
/// `a`.
pub fn widest(a: Option<Rep>, b: Option<Rep>) -> Option<Rep> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => Some(if b.numeric_rank() > a.numeric_rank() { b } else { a }),
    }
}
