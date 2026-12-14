//! Effects as data: what a row may do besides computing its result. Each step of a trace carries one `Effects` set
//! (`trace` module); their union is a derived summary. Order is what a trace keeps, and what `commutes_with` asks about.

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

    /// Whether running `self` and `other` in either order is unobservable: neither writes the heap where the other
    /// reads or writes it, and neither allocates, throws, or leaves the straight line (those never commute).
    pub fn commutes_with(self, other: Effects) -> bool {
        let heap = Self::READS_HEAP.0 | Self::WRITES_HEAP.0;
        let never = Self::ALLOCATES.0 | Self::MAY_THROW.0 | Self::CONTROL.0 | Self::MAY_EXIT.0;
        let writes_into = |writer: u16, touched: u16| writer & Self::WRITES_HEAP.0 != 0 && touched & heap != 0;
        (self.0 | other.0) & never == 0 && !writes_into(self.0, other.0) && !writes_into(other.0, self.0)
    }
}

impl BitOr for Effects {
    type Output = Effects;
    fn bitor(self, other: Effects) -> Effects {
        self.union(other)
    }
}
