//! Effects as data: what a row may do besides computing its result. Effects join (union) along composition.

use core::ops::BitOr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(u16);

impl Effects {
    pub const PURE: Effects = Effects(0);
    pub const READS_HEAP: Effects = Effects(1 << 0);
    pub const WRITES_HEAP: Effects = Effects(1 << 1);
    pub const ALLOCATES: Effects = Effects(1 << 2);
    pub const MAY_THROW: Effects = Effects(1 << 3);
    /// Leaves the straight line: a jump, a call, a return.
    pub const CONTROL: Effects = Effects(1 << 4);
    /// May leave the residual for the interpreter (a miss): the one exit every projection shares.
    pub const MAY_EXIT: Effects = Effects(1 << 5);

    pub const fn union(self, other: Effects) -> Effects {
        Effects(self.0 | other.0)
    }
    pub const fn contains(self, other: Effects) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn is_pure(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for Effects {
    type Output = Effects;
    fn bitor(self, other: Effects) -> Effects {
        self.union(other)
    }
}
