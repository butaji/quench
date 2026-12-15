//! What a value may be, in lifetimes, and the proofs a field store takes of its value and home. The data and the
//! rules that need no runtime type live here, so a row names the proof a store carries; the solve mints them
//! (`StoreProof::new`, `StoredProof::new`) and the runtime reads them.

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

impl HeldLifetime {
    /// The least lifetime holding both `self` and `other`.
    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unallocated, held) | (held, Self::Unallocated) => held,
            (a, b) if a == b => a,
            (Self::Static, Self::Heap) | (Self::Heap, Self::Static) => Self::Heap,
            _ => Self::Mixed,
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

/// The proof that a value may be stored into a home: `value.may_hold(home)`, the runtime form of `Holds<D>`. Linear: a
/// plan names it by ticket (`ProofTable`), and a query mints it fresh.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct StoreProof {
    value: HeldLifetime,
    home: HeldLifetime,
}

impl StoreProof {
    /// The proof of a store of a value of lifetime `value` into a home of lifetime `home`, where the rule allows it.
    /// Built only by the solve's `Proofs::store_proof`.
    pub fn new(value: HeldLifetime, home: HeldLifetime) -> Option<Self> {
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
    pub fn new(value: HeldLifetime, home: HeldLifetime) -> Option<Self> {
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

/// A value a sealed field store writes, with the proof a record's word needs. Only `StoredValue::with` builds one, from
/// a word and its `StoredProof`, so a record word is never written without its proof. Linear: the store spends it.
#[must_use]
#[derive(Debug)]
pub enum StoredValue<W> {
    Scalar(W),
    Record(W, StoreProof),
}

impl<W: Copy> StoredValue<W> {
    /// The value `word` takes under `proof`: a record's word carries the proof, a scalar's needs none.
    pub fn with(word: W, proof: StoredProof) -> Self {
        match proof {
            StoredProof::Scalar => Self::Scalar(word),
            StoredProof::Record(proof) => Self::Record(word, proof),
        }
    }

    /// The word the value stores. A read: the store that takes the value spends its proof (`optic::PlaceLens::put`).
    pub fn word(&self) -> W {
        match self {
            Self::Scalar(word) | Self::Record(word, _) => *word,
        }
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

/// A proof a table holds: it mints a fresh copy of the same fact for each query (`ProofTable::mint`).
pub trait Minted: Sized {
    /// A fresh proof of the fact `self` proves.
    fn fresh(&self) -> Self;
}
