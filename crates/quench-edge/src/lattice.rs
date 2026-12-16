//! The one lattice trait every fact lattice implements. A fact is a value of a bounded lattice: `join` is the fact both
//! operands hold, widened (the least upper bound); `meet` is the fact both hold, narrowed (the greatest lower bound).
//! `TOP` is the fact nothing is known beyond, `BOTTOM` the fact of no value.
//!
//! This file has no dependency, so the b-jit stencil crate mounts it by `#[path]` beside the runtime's `Type`, the same
//! way it mounts the value encoding. `quench-rows` re-exports the trait and checks its laws (`lattice::assert_laws`).

/// A bounded lattice. `leq` is the order: `a` is at most `b` where `b` already holds everything `a` does.
pub trait Lattice: Clone + Eq {
    /// The top: the fact nothing is known beyond. The unit of `meet`, absorbing for `join`.
    const TOP: Self;
    /// The bottom: the fact of no value. The unit of `join`, absorbing for `meet`.
    const BOTTOM: Self;

    /// The least upper bound: the fact both `self` and `other` hold, widened.
    fn join(self, other: Self) -> Self;

    /// The greatest lower bound: the fact both `self` and `other` hold, narrowed.
    fn meet(self, other: Self) -> Self;

    /// Whether `self` is at most `other`: joining it into `other` changes nothing.
    fn leq(self, other: Self) -> bool {
        self.join(other.clone()) == other
    }
}

/// A join that may refuse: the least upper bound of two values where one holds both, and a refusal where no one value
/// does. Every `Lattice` joins totally, so the blanket impl refuses nothing.
pub trait TryJoin: Clone + PartialEq {
    /// Why two values name no one value.
    type Refusal;

    /// The join of `self` and `other`, or the refusal where no one value holds both.
    fn try_join(self, other: Self) -> Result<Self, Self::Refusal>;
}

impl<T: Lattice> TryJoin for T {
    type Refusal = core::convert::Infallible;

    fn try_join(self, other: Self) -> Result<Self, core::convert::Infallible> {
        Ok(self.join(other))
    }
}

/// Generates the bit-set methods of a newtype `$Ty` over its bit word: `union` and `BitOr` (the bits of both), and the
/// lattice where `join` is the union and `meet` the intersection, with `$top` and `$bottom` the bounds.
#[macro_export]
macro_rules! bit_lattice {
    ($Ty:ident, top = $top:expr, bottom = $bottom:expr) => {
        impl $Ty {
            /// The bits of `self` and `other` together.
            #[inline]
            pub const fn union(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl core::ops::BitOr for $Ty {
            type Output = Self;

            fn bitor(self, other: Self) -> Self {
                self.union(other)
            }
        }

        impl $crate::lattice::Lattice for $Ty {
            const TOP: Self = $top;
            const BOTTOM: Self = $bottom;

            fn join(self, other: Self) -> Self {
                self.union(other)
            }

            fn meet(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }
    };
}
