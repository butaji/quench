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

/// What a call may do to the state a caller's proofs hold, as data: whether it may change an object's shape, form or
/// prototype link (`reshapes`), and whether it may write a property or environment slot (`writes_slots`). Derived from the
/// callee body's effect summary; an unknown callee is `UNKNOWN`, all true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallEffects {
    pub reshapes: bool,
    pub writes_slots: bool,
}

impl CallEffects {
    /// A callee whose body is not known: it may do anything the proofs hold against.
    pub const UNKNOWN: Self = Self {
        reshapes: true,
        writes_slots: true,
    };
    /// A callee that changes none of the state the proofs hold.
    pub const NONE: Self = Self {
        reshapes: false,
        writes_slots: false,
    };

    pub const fn union(self, other: Self) -> Self {
        Self {
            reshapes: self.reshapes | other.reshapes,
            writes_slots: self.writes_slots | other.writes_slots,
        }
    }

    /// Whether the call changes nothing the proofs hold, so a fact held across it stays held.
    pub const fn is_none(self) -> bool {
        !self.reshapes && !self.writes_slots
    }
}

#[cfg(test)]
mod call_effects_tests {
    use super::CallEffects;

    #[test]
    fn unions_keep_the_wider_effect() {
        let slots = CallEffects {
            reshapes: false,
            writes_slots: true,
        };
        assert!(CallEffects::NONE.is_none());
        assert!(!slots.is_none());
        assert_eq!(slots.union(CallEffects::NONE), slots);
        assert_eq!(slots.union(CallEffects::UNKNOWN), CallEffects::UNKNOWN);
    }
}
