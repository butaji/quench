//! How a value is held in machine form at the open depths: the one representation enum, shared by the interpreter's
//! typed IR, the b-jit stencils, the u-jit and the base region. The closed world's extension (the words only a closed
//! build holds) is `staged::proofs::ClosedRep`, which projects onto this enum where it can. This file is path-included
//! by `quench-bjit`, so it imports nothing beyond the `typed_ir` items the stencils provide (`IntRange`, `Type`).

use super::{IntRange, Type};
use crate::lattice::TryJoin;

/// The numeric ranks of `Rep::numeric_rank`, narrowest first.
const RANK_INT32: u8 = 0;
const RANK_INT64: u8 = 1;
const RANK_FLOAT64: u8 = 2;
const RANK_TAGGED: u8 = 3;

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

    /// The rank of a numeric representation, narrowest first: `Int32` 0, `Int64` 1, `Float64` 2, `Tagged` 3.
    pub fn numeric_rank(self) -> u8 {
        match self {
            Self::Int32 => RANK_INT32,
            Self::Int64 => RANK_INT64,
            Self::Float64 => RANK_FLOAT64,
            Self::Tagged => RANK_TAGGED,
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
            }
    }

    /// The one join of two representations: the representation that holds the values of both. Total, since the
    /// numeric words nest: an int32 and an int64 give `Int64`, either and a binary64 give `Float64`, and `Tagged`
    /// absorbs them all. No conversion is invented.
    pub fn join(a: Self, b: Self) -> Self {
        if b.numeric_rank() > a.numeric_rank() { b } else { a }
    }
}

impl TryJoin for Rep {
    type Refusal = core::convert::Infallible;

    /// The one join of two representations, which is total: `Rep::join`.
    fn try_join(self, other: Self) -> Result<Self, core::convert::Infallible> {
        Ok(Rep::join(self, other))
    }
}

#[test]
fn join_is_the_least_representation_that_can_receive_both_inputs() {
    let all = [Rep::Int32, Rep::Int64, Rep::Float64, Rep::Tagged];
    for left in all {
        for right in all {
            let join = Rep::join(left, right);
            for target in all {
                assert_eq!(
                    target.can_receive(join),
                    target.can_receive(left) && target.can_receive(right),
                    "{left:?} joined with {right:?} into {target:?}"
                );
            }
        }
    }
}
