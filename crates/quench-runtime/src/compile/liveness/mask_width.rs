//! The same register lattice at each transfer width.
use super::RegisterSet;
use quench_rows::Lattice;
use std::ops::Not;

/// A set of registers, one bit each, at a width that holds every register of the function.
pub(crate) trait LiveMask: Copy + Lattice + Not<Output = Self> + Into<RegisterSet> {
    /// `set` at this width; a function whose registers fit it has no wider register.
    fn narrow(set: RegisterSet) -> Self;
}

/// A set of registers at the width of one word or two: the low words of a `RegisterSet`, as a
/// lattice of their own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Narrow<T>(T);

macro_rules! narrow_word {
    ($($bits:ty),*) => {$(
        impl Lattice for Narrow<$bits> {
            const TOP: Self = Self(<$bits>::MAX);
            const BOTTOM: Self = Self(0);

            fn join(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }

            fn meet(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }

        impl Not for Narrow<$bits> {
            type Output = Self;

            fn not(self) -> Self {
                Self(!self.0)
            }
        }

        impl From<Narrow<$bits>> for RegisterSet {
            fn from(mask: Narrow<$bits>) -> Self {
                RegisterSet::from(mask.0)
            }
        }
    )*};
}

narrow_word!(u64, u128);

impl LiveMask for Narrow<u64> {
    fn narrow(set: RegisterSet) -> Self {
        Self(set.word(0))
    }
}

impl LiveMask for Narrow<u128> {
    fn narrow(set: RegisterSet) -> Self {
        Self(u128::from(set.word(0)) | (u128::from(set.word(1)) << u64::BITS))
    }
}

impl LiveMask for RegisterSet {
    fn narrow(set: RegisterSet) -> Self {
        set
    }
}


impl<T> Narrow<T> {
    pub(super) fn into_word(self) -> T {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_projection<M: LiveMask>(width: usize) {
        for index in 0..RegisterSet::BITS as usize {
            let bit = RegisterSet::bit(index);
            let mask = M::narrow(bit);
            let expected = if index < width { bit } else { RegisterSet::BOTTOM };
            assert_eq!(mask.into(), expected);
            let next = RegisterSet::bit((index + 1) % RegisterSet::BITS as usize);
            let narrowed = M::narrow(next);
            assert_eq!(mask.join(narrowed).into(), M::narrow(bit.join(next)).into());
            assert_eq!(mask.meet(!narrowed).into(), M::narrow(bit.meet(!next)).into());
            assert_eq!((!mask).into(), M::narrow(!bit).into());
        }
    }

    #[test]
    fn transfer_operations_commute_with_width_projection() {
        check_projection::<Narrow<u64>>(64);
        check_projection::<Narrow<u128>>(128);
        check_projection::<RegisterSet>(RegisterSet::BITS as usize);
    }
}
