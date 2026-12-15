//! Effects as data: what a row may do besides computing its result. Each step of a trace carries one `Effects` set
//! (`trace` module); their union is a derived summary. Order is what a trace keeps, and what `commutes_with` asks about.
//!
//! One `Effects` is a `u64` with this layout: bit `r` says the row reads alias region `r`, bit `REGIONS + r` says it
//! writes region `r` (`r < REGIONS`), and the flags follow from bit `2 * REGIONS`, one bit each. Region `FRAME` is the
//! frame's slots and call records; every other region is heap memory.

use core::ops::BitOr;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(u64);

impl Effects {
    /// The alias regions a row can name.
    pub const REGIONS: u32 = 16;
    /// The region that is the frame, not heap memory.
    pub const FRAME: u32 = 0;
    const FLAGS: u32 = 2 * Self::REGIONS;
    const FLAG_COUNT: u32 = 6;
    const REGION_MASK: u64 = (1 << Self::REGIONS) - 1;
    const HEAP_MASK: u64 = Self::REGION_MASK & !(1 << Self::FRAME);

    pub const PURE: Effects = Effects(0);
    /// Reads every heap region.
    pub const READS_HEAP: Effects = Effects(Self::HEAP_MASK);
    /// Writes every heap region.
    pub const WRITES_HEAP: Effects = Effects(Self::HEAP_MASK << Self::REGIONS);
    /// Allocates a heap value: a collection may come due after it.
    pub const ALLOCATES: Effects = Self::flag(0);
    /// A safepoint: a due collection runs there.
    pub const MAY_COLLECT: Effects = Self::flag(1);
    /// May run guest code (a call, a getter, a conversion, a resumption).
    pub const CALLS_JS: Effects = Self::flag(2);
    pub const MAY_THROW: Effects = Self::flag(3);
    /// Leaves the straight line: a jump, a call, a return.
    pub const CONTROL: Effects = Self::flag(4);
    /// May leave the residual for the interpreter (a miss): the one exit every projection shares.
    pub const MAY_EXIT: Effects = Self::flag(5);
    /// Every region and every flag: what an operation that may do anything has.
    pub const ANY: Effects = Effects((1 << (Self::FLAGS + Self::FLAG_COUNT)) - 1);

    const fn flag(bit: u32) -> Effects {
        Effects(1 << (Self::FLAGS + bit))
    }

    /// The effect of reading alias region `region`.
    pub const fn read_region(region: u32) -> Effects {
        assert!(region < Self::REGIONS, "a region is numbered below Effects::REGIONS");
        Effects(1 << region)
    }

    /// The effect of writing alias region `region`.
    pub const fn write_region(region: u32) -> Effects {
        assert!(region < Self::REGIONS, "a region is numbered below Effects::REGIONS");
        Effects(1 << (Self::REGIONS + region))
    }

    pub const fn union(self, other: Effects) -> Effects {
        Effects(self.0 | other.0)
    }
    /// Whether `self` allows everything `other` may do.
    pub const fn contains(self, other: Effects) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn is_pure(self) -> bool {
        self.0 == 0
    }
    pub const fn reads_region(self, region: u32) -> bool {
        self.0 & (1 << region) != 0
    }
    pub const fn writes_region(self, region: u32) -> bool {
        self.0 & (1 << (Self::REGIONS + region)) != 0
    }
    /// Whether the row writes heap memory (any region but the frame).
    pub const fn writes_heap(self) -> bool {
        self.0 & Self::WRITES_HEAP.0 != 0
    }

    const fn region_reads(self) -> u64 {
        self.0 & Self::REGION_MASK
    }

    const fn region_writes(self) -> u64 {
        (self.0 >> Self::REGIONS) & Self::REGION_MASK
    }

    /// Whether running `self` and `other` in either order is unobservable: neither writes a region the other reads or
    /// writes, and neither allocates, throws, collects, runs guest code or leaves the straight line (those never commute).
    pub const fn commutes_with(self, other: Effects) -> bool {
        let never = Self::ALLOCATES.0
            | Self::MAY_COLLECT.0
            | Self::CALLS_JS.0
            | Self::MAY_THROW.0
            | Self::CONTROL.0
            | Self::MAY_EXIT.0;
        (self.0 | other.0) & never == 0
            && self.region_writes() & (other.region_reads() | other.region_writes()) == 0
            && other.region_writes() & self.region_reads() == 0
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_bits_are_disjoint_from_each_other_and_from_the_flags() {
        let reads = Effects::read_region(3);
        assert!(reads.reads_region(3) && !reads.writes_region(3) && !reads.reads_region(4));
        let writes = Effects::write_region(3);
        assert!(writes.writes_region(3) && !writes.reads_region(3));
        assert!(!reads.contains(Effects::ALLOCATES) && !writes.contains(Effects::MAY_EXIT));
        assert!(Effects::ANY.contains(Effects::MAY_EXIT.union(Effects::CALLS_JS)));
    }

    #[test]
    fn the_frame_is_not_heap() {
        assert!(!Effects::read_region(Effects::FRAME).contains(Effects::READS_HEAP));
        assert!(!Effects::write_region(Effects::FRAME).writes_heap());
        assert!(Effects::write_region(5).writes_heap());
        assert!(Effects::READS_HEAP.reads_region(5) && !Effects::READS_HEAP.reads_region(Effects::FRAME));
    }

    #[test]
    fn frame_writes_commute_with_heap_reads_but_not_with_frame_reads() {
        let frame_write = Effects::write_region(Effects::FRAME);
        assert!(frame_write.commutes_with(Effects::READS_HEAP));
        assert!(!frame_write.commutes_with(Effects::read_region(Effects::FRAME)));
        assert!(Effects::write_region(7).commutes_with(Effects::read_region(8)));
        assert!(!Effects::write_region(7).commutes_with(Effects::read_region(7)));
    }
}
