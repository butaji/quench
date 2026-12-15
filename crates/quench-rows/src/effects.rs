//! Effects as data: what a row may do besides computing its result. Each step of a trace carries one `Effects` set
//! (`trace` module); their union is a derived summary. Order is what a trace keeps, and what `commutes_with` asks about.

use core::marker::PhantomData;
use core::ops::BitOr;

use crate::lattice::Lattice;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(u16);

mod sealed {
    pub trait Sealed {}
}

/// A statically known effect signature: a bitset as a type (`Eff`) or the union of two (`Union`). A term's type
/// carries its signature (`typed::Term`), so composition unions signatures in the type; `EFFECTS` is the value.
pub trait EffectSet: sealed::Sealed {
    /// The signature's bits, as `Effects` stores them.
    const BITS: u16;
    const EFFECTS: Effects = Effects(Self::BITS);
}

/// The signature of exactly the effects `E` (an `Effects` bitset).
pub struct Eff<const E: u16>;

impl<const E: u16> sealed::Sealed for Eff<E> {}
impl<const E: u16> EffectSet for Eff<E> {
    const BITS: u16 = E;
}

/// What running `A`, then `B`, may do: the union of their signatures, computed by the type checker's constant folding.
pub struct Union<A, B>(PhantomData<fn() -> (A, B)>);

impl<A: EffectSet, B: EffectSet> sealed::Sealed for Union<A, B> {}
impl<A: EffectSet, B: EffectSet> EffectSet for Union<A, B> {
    const BITS: u16 = A::BITS | B::BITS;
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

    pub const fn bits(self) -> u16 {
        self.0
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

/// The effect lattice is the bitset order: `join` is the union of the effects, `meet` what both may do.
impl Lattice for Effects {
    /// Every effect bit (`MAY_EXIT` is the highest).
    const TOP: Self = Effects(Self::MAY_EXIT.0 | (Self::MAY_EXIT.0 - 1));
    const BOTTOM: Self = Effects::PURE;

    fn join(self, other: Self) -> Self {
        Effects(self.0 | other.0)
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
