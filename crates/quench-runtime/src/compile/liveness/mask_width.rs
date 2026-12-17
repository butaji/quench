//! The same register lattice at each transfer width.
use super::{Register, RegisterSet};
use quench_rows::Lattice;
use std::ops::Not;

/// A set of registers, one bit each, at a width that holds every register of the function.
pub(crate) trait LiveMask:
    Copy + Lattice + Not<Output = Self> + Into<RegisterSet> + FromIterator<Register>
{
    /// `set` at this width; a function whose registers fit it has no wider register.
    fn narrow(set: RegisterSet) -> Self;

    /// Projection commutes with union. Construct the operands at the solve
    /// width, including operands outside that width (which contribute bottom).
    fn single(register: Register) -> Self;
    fn window(base: Register, count: u16) -> Self;
}

/// A set of registers at the width of one word or two: the low words of a `RegisterSet`, as a
/// lattice of their own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Narrow<T>(T);

macro_rules! narrow_word {
    ($($bits:ty => $bits_from_set:expr),*) => {$(
        impl LiveMask for Narrow<$bits> {
            fn narrow(set: RegisterSet) -> Self {
                Self(($bits_from_set)(set))
            }

            fn single(register: Register) -> Self {
                Self((1 as $bits).checked_shl(u32::from(register.raw())).unwrap_or(0))
            }

            fn window(base: Register, count: u16) -> Self {
                Self(window_bits(base, count, <$bits>::BITS, <$bits>::MAX))
            }
        }

        impl FromIterator<Register> for Narrow<$bits> {
            fn from_iter<I: IntoIterator<Item = Register>>(values: I) -> Self {
                values.into_iter().fold(Self::BOTTOM, |set, r| set.join(Self::single(r)))
            }
        }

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

narrow_word!(
    u64 => |set: RegisterSet| set.word(0),
    u128 => |set: RegisterSet| u128::from(set.word(0)) | (u128::from(set.word(1)) << u64::BITS)
);

impl LiveMask for RegisterSet {
    fn narrow(set: RegisterSet) -> Self {
        set
    }

    fn single(register: Register) -> Self {
        Self::bit(register.index())
    }

    fn window(base: Register, count: u16) -> Self {
        window_bits(base, count, Self::BITS, Self::MAX)
    }
}

/// Clip before shifting so empty windows never shift by the word width.
fn window_bits<T>(base: Register, count: u16, width: u32, all: T) -> T
where
    T: Default + std::ops::Shr<u32, Output = T> + std::ops::Shl<u32, Output = T>,
{
    let start = u32::from(base.raw()).min(width);
    let end = (u32::from(base.raw()) + u32::from(count)).min(width);
    match end - start {
        0 => T::default(),
        span => (all >> (width - span)) << start,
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
            let expected = if index < width {
                bit
            } else {
                RegisterSet::BOTTOM
            };
            assert_eq!(mask.into(), expected);
            let base = Register::from_raw(index as u16);
            assert_eq!(M::single(base).into(), expected);
            for count in [0, 1, 63, 64, 65, 127, 128, 129, u16::MAX] {
                let wide = RegisterSet::window(base, count);
                assert_eq!(M::window(base, count).into(), M::narrow(wide).into());
            }
            let next = RegisterSet::bit((index + 1) % RegisterSet::BITS as usize);
            let narrowed = M::narrow(next);
            assert_eq!(mask.join(narrowed).into(), M::narrow(bit.join(next)).into());
            assert_eq!(
                mask.meet(!narrowed).into(),
                M::narrow(bit.meet(!next)).into()
            );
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
