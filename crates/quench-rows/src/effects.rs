//! Effects as data: what a row may do besides computing its result. Each step of a trace carries one `Effects` set
//! (`trace` module); their union is a derived summary. Order is what a trace keeps, and what `commutes_with` asks about.
//! One bitset serves every tier: the generic flags, and one read and one write bit per memory region (`reads_region`,
//! `writes_region`), so a row names the regions it touches and the flags derive from them by the row's constructor.
//! Region `FRAME` is the frame's slots and call records; every other region is heap memory.

use core::marker::PhantomData;
use core::ops::BitOr;

use crate::lattice::Lattice;

/// The regions an effect holds one read and one write bit for: a region number is below this.
pub const REGION_SLOTS: u32 = 16;

/// The bits of the generic flags, below the region bits.
const FLAG_BITS: u32 = 8;
/// The first read-region bit; write-region bits follow the read ones.
const READ_REGION_BASE: u32 = FLAG_BITS;
const WRITE_REGION_BASE: u32 = READ_REGION_BASE + REGION_SLOTS;
/// Every bit an effect can carry: the top of the lattice.
const ALL_BITS: u64 = (1 << (WRITE_REGION_BASE + REGION_SLOTS)) - 1;
/// The region that is the frame, not heap memory.
const FRAME_REGION: u32 = 0;
/// The region that is the frame, not heap memory.
pub const FRAME: u32 = FRAME_REGION;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(u64);

mod sealed {
    pub trait Sealed {}
}

/// A statically known effect signature: a bitset as a type (`Eff`) or the union of two (`Union`). A term's type
/// carries its signature (`typed::Term`), so composition unions signatures in the type; `EFFECTS` is the value.
pub trait EffectSet: sealed::Sealed {
    /// The signature's bits, as `Effects` stores them.
    const BITS: u64;
    const EFFECTS: Effects = Effects(Self::BITS);
}

/// The signature of exactly the effects `E` (an `Effects` bitset).
pub struct Eff<const E: u64>;

impl<const E: u64> sealed::Sealed for Eff<E> {}
impl<const E: u64> EffectSet for Eff<E> {
    const BITS: u64 = E;
}

/// What running `A`, then `B`, may do: the union of their signatures, computed by the type checker's constant folding.
pub struct Union<A, B>(PhantomData<fn() -> (A, B)>);

impl<A: EffectSet, B: EffectSet> sealed::Sealed for Union<A, B> {}
impl<A: EffectSet, B: EffectSet> EffectSet for Union<A, B> {
    const BITS: u64 = A::BITS | B::BITS;
}

pub type Pure = Eff<0>;
pub type Reads = Eff<{ Effects::READS_HEAP.bits() }>;
pub type Writes = Eff<{ Effects::WRITES_HEAP.bits() }>;
pub type Throws = Eff<{ Effects::MAY_THROW.bits() }>;
pub type Control = Eff<{ Effects::CONTROL.bits() }>;
pub type MayExit = Eff<{ Effects::MAY_EXIT.bits() }>;
/// The effects of a call alone: control, a throw, and any heap access the callee may make.
pub type CallSig = Union<Union<Control, Throws>, Union<Reads, Writes>>;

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
    /// May run guest code: a call, a getter, a setter, a proxy trap or a conversion method.
    pub const CALLS_JS: Effects = Effects(1 << 6);
    /// May make a collection due: a safepoint, or a slow allocation helper.
    pub const MAY_COLLECT: Effects = Effects(1 << 7);
    /// Every effect bit, the flags and every region: what an operation that may do anything has.
    pub const ANY: Effects = Effects(ALL_BITS);

    /// The alias regions a row can name (the same count as `REGION_SLOTS`).
    pub const REGIONS: u32 = REGION_SLOTS;
    /// The region that is the frame, not heap memory.
    pub const FRAME: u32 = FRAME_REGION;

    /// Reads memory region `region` (a region number below `REGION_SLOTS`).
    pub const fn reads_region(region: u32) -> Self {
        Effects(1 << (READ_REGION_BASE + region))
    }

    /// The effect of reading region `region`: `reads_region` under the name the trace layer uses.
    pub const fn read_region(region: u32) -> Self {
        Self::reads_region(region)
    }

    /// The effect of writing region `region`: `writes_region` under the name the trace layer uses.
    pub const fn write_region(region: u32) -> Self {
        Self::writes_region(region)
    }

    /// Writes memory region `region` (a region number below `REGION_SLOTS`).
    pub const fn writes_region(region: u32) -> Self {
        Effects(1 << (WRITE_REGION_BASE + region))
    }

    /// Reads every region of `mask`, one bit each.
    pub const fn reads_regions(mask: u16) -> Self {
        Effects((mask as u64) << READ_REGION_BASE)
    }

    /// Writes every region of `mask`, one bit each.
    pub const fn writes_regions(mask: u16) -> Self {
        Effects((mask as u64) << WRITE_REGION_BASE)
    }

    /// The regions this effect writes, one bit each.
    pub const fn written_regions(self) -> u16 {
        (self.0 >> WRITE_REGION_BASE) as u16
    }

    pub const fn bits(self) -> u64 {
        self.0
    }
    /// Whether the row writes heap memory: the `WRITES_HEAP` flag (any heap region write sets it, see `writes_regions`).
    pub const fn writes_heap(self) -> bool {
        self.0 & Self::WRITES_HEAP.0 != 0
    }
    pub const fn contains(self, other: Effects) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn is_pure(self) -> bool {
        self.0 == 0
    }

    /// The effects of `self` and `other` together.
    pub const fn union(self, other: Effects) -> Self {
        Effects(self.0 | other.0)
    }

    /// The effects of `self` that `other` does not name.
    pub const fn without(self, other: Effects) -> Self {
        Effects(self.0 & !other.0)
    }

    /// Whether running `self` and `other` in either order is unobservable: neither writes the heap where the other
    /// reads or writes it, and neither allocates, throws, or leaves the straight line (those never commute).
    pub fn commutes_with(self, other: Effects) -> bool {
        let heap = Self::READS_HEAP.0 | Self::WRITES_HEAP.0;
        let never = Self::ALLOCATES.0 | Self::MAY_THROW.0 | Self::CONTROL.0 | Self::MAY_EXIT.0 | Self::CALLS_JS.0;
        let writes_into = |writer: Effects, touched: Effects| writer.contains(Self::WRITES_HEAP) && touched.0 & heap != 0;
        let region_reads = |e: Effects| (e.0 >> READ_REGION_BASE) as u16;
        let region_writes = |e: Effects| (e.0 >> WRITE_REGION_BASE) as u16;
        let regions_clash = region_writes(self) & (region_reads(other) | region_writes(other)) != 0
            || region_writes(other) & region_reads(self) != 0;
        (self.0 | other.0) & never == 0 && !writes_into(self, other) && !writes_into(other, self) && !regions_clash
    }
}

/// The effect lattice is the bitset order: `join` is the union of the effects, `meet` what both may do.
impl Lattice for Effects {
    /// Every effect bit, the flags and every region.
    const TOP: Self = Effects(ALL_BITS);
    const BOTTOM: Self = Effects::PURE;

    fn join(self, other: Self) -> Self {
        self.union(other)
    }

    fn meet(self, other: Self) -> Self {
        Effects(self.0 & other.0)
    }
}

impl BitOr for Effects {
    type Output = Effects;
    fn bitor(self, other: Effects) -> Effects {
        self.join(other)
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

    /// Whether the call changes nothing the proofs hold, so a fact held across it stays held.
    pub const fn is_none(self) -> bool {
        !self.reshapes && !self.writes_slots
    }
}

/// Each effect is a flag: `join` keeps the wider of two calls, `meet` the effects both may have.
impl Lattice for CallEffects {
    const TOP: Self = Self::UNKNOWN;
    const BOTTOM: Self = Self::NONE;

    fn join(self, other: Self) -> Self {
        Self {
            reshapes: self.reshapes | other.reshapes,
            writes_slots: self.writes_slots | other.writes_slots,
        }
    }

    fn meet(self, other: Self) -> Self {
        Self {
            reshapes: self.reshapes & other.reshapes,
            writes_slots: self.writes_slots & other.writes_slots,
        }
    }
}

#[cfg(test)]
mod call_effects_tests {
    use super::CallEffects;
    use crate::lattice::{Lattice, assert_laws};

    #[test]
    fn joins_keep_the_wider_effect() {
        let slots = CallEffects {
            reshapes: false,
            writes_slots: true,
        };
        assert!(CallEffects::NONE.is_none());
        assert!(!slots.is_none());
        assert_eq!(slots.join(CallEffects::NONE), slots);
        assert_eq!(slots.join(CallEffects::UNKNOWN), CallEffects::UNKNOWN);
    }

    #[test]
    fn call_effects_are_a_lattice() {
        let reshapes = CallEffects {
            reshapes: true,
            writes_slots: false,
        };
        assert_laws(&[CallEffects::NONE, CallEffects::UNKNOWN, reshapes]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_bits_are_disjoint_from_each_other_and_from_the_flags() {
        let reads = Effects::reads_region(3);
        assert!(reads.contains(Effects::reads_region(3)) && !reads.contains(Effects::writes_region(3)));
        assert!(!reads.contains(Effects::reads_region(4)));
        let writes = Effects::writes_region(3);
        assert!(!writes.contains(Effects::reads_region(3)));
        assert!(!reads.contains(Effects::ALLOCATES) && !writes.contains(Effects::MAY_EXIT));
        assert!(Effects::ANY.contains(Effects::MAY_EXIT.union(Effects::CALLS_JS)));
    }

    #[test]
    fn the_frame_is_not_heap() {
        assert!(!Effects::reads_region(FRAME).contains(Effects::READS_HEAP));
        assert!(Effects::writes_region(5).contains(Effects::writes_regions(1 << 5)));
        assert!(!Effects::writes_region(FRAME).writes_heap());
    }

    #[test]
    fn region_writes_commute_only_with_disjoint_regions() {
        assert!(Effects::writes_region(7).commutes_with(Effects::reads_region(8)));
        assert!(!Effects::writes_region(7).commutes_with(Effects::reads_region(7)));
    }
}
