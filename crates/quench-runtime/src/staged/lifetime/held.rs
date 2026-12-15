//! What a register's value may be, in lifetimes, as the solve proves it: the join of the lifetimes of the sites it may
//! name (`Proofs::lifetime_at`). The three sealed tokens built from it are the only way a lowering may let a value
//! leave its activation or enter a home: `Returnable` (a return), `Passable` (a call argument or receiver), and
//! `StoreProof` (a field store, the value's lifetime against its object's home).
//!
//! The lattice is `Unallocated` (no site: a number, a string, a value the build holds whole) below `Static` and
//! `Heap` (with `Static` below `Heap`), and `Region` and `Register` each join only with themselves. Any other join is
//! `Mixed`, which no home or escape accepts.

use quench_facts::held::{HeldLifetime, Minted};
use super::{Evidence, Heap, Lifetime, Placed, Region, Register, Static};


/// The proof that a value may be returned: its record outlives the activation that returns it. Linear: `carry` spends it.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct Returnable(HeldLifetime);

/// The proof that a value may be passed to a callee. A `Region` record is passed only with the evidence that every
/// callee the call may enter confines the parameter it binds (`Passable::confined`); `HeldLifetime::passable` proves the
/// rest. Linear: `carry` spends it.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct Passable(HeldLifetime);

impl Minted for Returnable {
    fn fresh(&self) -> Self {
        Self(self.0)
    }
}

impl Minted for Passable {
    fn fresh(&self) -> Self {
        Self(self.0)
    }
}

/// A word with the sealed proof that its value may cross the boundary it is emitted at. Only `Passable::carry` and
/// `Returnable::carry` build one, so an emitter that takes a `Proven` cannot be handed a word its proof does not cover.
/// `into_word` is the hand-off to the backend, the one place the proof is spent.
#[must_use]
#[derive(Debug)]
pub struct Proven<W, P> {
    word: W,
    proof: P,
}

impl<W, P> Proven<W, P> {
    /// The proof the word carries.
    pub fn proof(&self) -> &P {
        &self.proof
    }

    /// The word, for the backend that emits it. The proof is consumed here.
    pub fn into_word(self) -> W {
        self.word
    }
}

impl Returnable {
    /// The lifetime the returned value holds.
    pub fn held(&self) -> HeldLifetime {
        self.0
    }

    /// The word a return leaves the activation with, under this proof. The proof is spent here.
    pub fn carry<W>(self, word: W) -> Proven<W, Returnable> {
        Proven { word, proof: self }
    }

    /// Spends the proof with no word to carry: the value's record is held by a store or an edge that takes no returned
    /// word, so the check that the record outlives its activation is the whole use.
    pub fn spend(self) {}
}

impl Passable {
    /// The word a call passes its callee, under this proof. The proof is spent here.
    pub fn carry<W>(self, word: W) -> Proven<W, Passable> {
        Proven { word, proof: self }
    }

    /// The argument proof for a region value, given the evidence that every callee the call may enter confines the
    /// parameter the value is bound to (`Confined::evidence`). The region's activation outlives the call, and the
    /// callee keeps no reference past it.
    pub(in crate::staged) fn confined(_evidence: Evidence) -> Self {
        Self(HeldLifetime::Region)
    }

    /// The lifetime the passed value holds.
    pub fn held(&self) -> HeldLifetime {
        self.0
    }
}

/// The lifetime one site's placement proves.
pub fn held_of(placed: &Placed) -> HeldLifetime {
    match placed {
        Placed::Static(_) => Static::HELD,
        Placed::Region(_) => Region::HELD,
        Placed::Register(_) => Register::HELD,
        Placed::Heap(_) => Heap::HELD,
    }
}

/// The return proof: a value whose record outlives its activation. `Region`, `Register` and `Mixed` have none.
pub fn returnable(held: HeldLifetime) -> Option<Returnable> {
    match held {
        HeldLifetime::Unallocated | HeldLifetime::Static | HeldLifetime::Heap => Some(Returnable(held)),
        HeldLifetime::Region | HeldLifetime::Register | HeldLifetime::Mixed => None,
    }
}

/// The argument proof: a value a callee may receive. `Region` is refused here, since only `Passable::confined`
/// proves its callee confines it. `Register` has no word, and `Mixed` may hold one.
pub fn passable(held: HeldLifetime) -> Option<Passable> {
    match held {
        HeldLifetime::Unallocated | HeldLifetime::Static | HeldLifetime::Heap => Some(Passable(held)),
        HeldLifetime::Region | HeldLifetime::Register | HeldLifetime::Mixed => None,
    }
}
