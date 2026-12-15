//! What a register's value may be, in lifetimes, as the solve proves it: the join of the lifetimes of the sites it may
//! name (`Proofs::lifetime_at`). The three sealed tokens built from it are the only way a lowering may let a value
//! leave its activation or enter a home: `Returnable` (a return), `Passable` (a call argument or receiver), and
//! `StoreProof` (a field store, the value's lifetime against its object's home).
//!
//! The lattice is `Unallocated` (no site: a number, a string, a value the build holds whole) below `Static` and
//! `Heap` (with `Static` below `Heap`), and `Region` and `Register` each join only with themselves. Any other join is
//! `Mixed`, which no home or escape accepts.

use super::ticket::Minted;
use super::{Evidence, Heap, Lifetime, Placed, Region, Register, Static};

/// The lifetime a register's value may have: the join of its sites' lifetimes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldLifetime {
    /// Names no allocation site: a value no record backs.
    Unallocated,
    /// Every site is `Static`.
    Static,
    /// Every site is `Heap`, or `Static` and `Heap` both.
    Heap,
    /// Every site is `Region`: the activation's stack frame.
    Region,
    /// Every site is `Register`: no memory, its fields are variables.
    Register,
    /// A join no single home takes: a region or register record may be among its sites with another lifetime.
    Mixed,
}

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

/// The proof that a value may be stored into a home: `value.may_hold(home)`, the runtime form of `Holds<D>`. Linear: a
/// plan names it by ticket (`ProofTable`), and a query mints it fresh.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct StoreProof {
    value: HeldLifetime,
    home: HeldLifetime,
}

/// What a field store's value carries into the store: a record's word with its `StoreProof`, or a scalar word that
/// names no record and needs none. Built only by `Proofs::store_proof`. Linear, as `StoreProof` is.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub enum StoredProof {
    /// A value no record backs (`HeldLifetime::Unallocated`): a number, a string, a value the build holds whole.
    Scalar,
    /// A record's word, whose lifetime its object's home may hold.
    Record(StoreProof),
}

/// A value a sealed field store writes, with the proof a record's word needs. Only `StoredValue::with` builds one, from
/// a word and its `StoredProof`, so a record word is never written without its proof. Linear: the store spends it.
#[must_use]
#[derive(Debug)]
pub enum StoredValue<W> {
    Scalar(W),
    Record(W, StoreProof),
}

impl HeldLifetime {
    /// The lifetime one site's placement proves.
    pub fn of(placed: &Placed) -> Self {
        match placed {
            Placed::Static(_) => Static::HELD,
            Placed::Region(_) => Region::HELD,
            Placed::Register(_) => Register::HELD,
            Placed::Heap(_) => Heap::HELD,
        }
    }

    /// The least lifetime holding both `self` and `other`.
    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unallocated, held) | (held, Self::Unallocated) => held,
            (a, b) if a == b => a,
            (Self::Static, Self::Heap) | (Self::Heap, Self::Static) => Self::Heap,
            _ => Self::Mixed,
        }
    }

    /// The return proof: a value whose record outlives its activation. `Region`, `Register` and `Mixed` have none.
    pub fn returnable(self) -> Option<Returnable> {
        match self {
            Self::Unallocated | Self::Static | Self::Heap => Some(Returnable(self)),
            Self::Region | Self::Register | Self::Mixed => None,
        }
    }

    /// The argument proof: a value a callee may receive. `Region` is refused here, since only `Passable::confined`
    /// proves its callee confines it. `Register` has no word, and `Mixed` may hold one.
    pub fn passable(self) -> Option<Passable> {
        match self {
            Self::Unallocated | Self::Static | Self::Heap => Some(Passable(self)),
            Self::Region | Self::Register | Self::Mixed => None,
        }
    }

    /// Whether a value of this lifetime may be stored into a home of lifetime `home` (the runtime form of `Holds`).
    fn may_hold(self, home: Self) -> bool {
        match self {
            Self::Unallocated | Self::Static | Self::Heap => home.is_home(),
            Self::Region => matches!(home, Self::Region | Self::Register),
            Self::Register | Self::Mixed => false,
        }
    }

    /// Whether this is a lifetime a home can have: a record's words live there.
    fn is_home(self) -> bool {
        matches!(self, Self::Static | Self::Heap | Self::Region | Self::Register)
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

impl StoreProof {
    /// The proof of a store of a value of lifetime `value` into a home of lifetime `home`, where the rule allows it.
    /// Built only by the solve's `Proofs::store_proof`.
    pub(in crate::staged) fn new(value: HeldLifetime, home: HeldLifetime) -> Option<Self> {
        (home.is_home() && value.may_hold(home)).then_some(Self { value, home })
    }

    /// The lifetime of the stored value.
    pub fn value(&self) -> HeldLifetime {
        self.value
    }

    /// The lifetime of the home the value is stored into.
    pub fn home(&self) -> HeldLifetime {
        self.home
    }
}

/// The kind of a constant word a store writes: a value the build holds whole, which names no allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstantKind {
    /// `undefined`, or its absent word in an optional or binary64 place.
    Undefined,
    /// The empty string a construction without a message holds.
    Text,
    /// A record's class word, an integer the build names.
    Class,
}

impl Minted for StoredProof {
    fn fresh(&self) -> Self {
        match self {
            Self::Scalar => Self::Scalar,
            Self::Record(proof) => Self::Record(StoreProof { value: proof.value, home: proof.home }),
        }
    }
}

impl StoredProof {
    /// The proof of a store of a value of lifetime `value` into a home of lifetime `home`. A value no record backs
    /// needs only a home; any other value takes the `StoreProof` rule. `None` where the rule refuses the store.
    pub(in crate::staged) fn new(value: HeldLifetime, home: HeldLifetime) -> Option<Self> {
        match value {
            HeldLifetime::Unallocated => home.is_home().then_some(Self::Scalar),
            _ => StoreProof::new(value, home).map(Self::Record),
        }
    }

    /// The proof of a store of a constant word. Every `ConstantKind` names no allocation, so its store needs no record
    /// proof: the single constructor of `Scalar` for the build's constants, and the only one outside `new`.
    pub fn of_constant(_kind: ConstantKind) -> Self {
        Self::Scalar
    }
}

impl<W: Copy> StoredValue<W> {
    /// The value `word` takes under `proof`: a record's word carries the proof, a scalar's needs none.
    pub fn with(word: W, proof: StoredProof) -> Self {
        match proof {
            StoredProof::Scalar => Self::Scalar(word),
            StoredProof::Record(proof) => Self::Record(word, proof),
        }
    }

    /// The word the value stores. A read: the store that takes the value spends its proof (`sealed::write`).
    pub fn word(&self) -> W {
        match self {
            Self::Scalar(word) | Self::Record(word, _) => *word,
        }
    }
}
