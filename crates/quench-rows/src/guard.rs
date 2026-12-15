//! The guard kinds as types. A residual's code assumes the facts its edges proved (`binding::Proven`); `Assumes<S>` carries
//! the set of kinds it assumes as a type `S`, built from `Nil` by `Assumes::assume`. A guard of kind `K` is emitted with an
//! `Unassumed<K>` token, which `Assumes::check` mints only where `S: Lacks<K>`: a guard over an assumed fact does not type.
//!
//! The set is a type-level list, not a `const` bitset: `assume` would have to return `Assumes<{ ASSUMED | K::BIT }>`, an
//! arithmetic over a const parameter that stable Rust rejects without `generic_const_exprs` (the repo pins 1.99.0, which
//! has it only as an incomplete feature). A list needs no feature: `Lacks<K>` holds for `Nil` and for `Cons<H, T>` where
//! `H` is another kind and `T` lacks `K`, and the macro below writes those impls for the nine kinds.
//!
//! Types only: every marker is a zero-sized type and every token is zero-sized, so the check costs nothing at run time.

use std::marker::PhantomData;

use quench_edge::{Proven, SiteFact};

/// The kinds a residual may assume: the guard rows of the staged tier (`quench-runtime`'s `staged/guard.rs`), and `Int32`,
/// the fact that a site's integer result is an int32 (`SiteFact::Range`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardKind {
    Identity,
    SameWord,
    Live,
    Realm,
    Declared,
    Prototype,
    Shape,
    Stores,
    BackEdge,
    Int32,
    IntKind,
    Operands,
}

mod sealed {
    pub trait Sealed {}
}

/// A guard kind as a type: the marker of one `GuardKind`.
pub trait Guard: sealed::Sealed {
    const KIND: GuardKind;
}

/// The empty set of assumed kinds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Nil;

/// The set of kinds whose head is `H` and whose rest is `T`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cons<H, T>(PhantomData<(H, T)>);

/// A set of assumed guard kinds, as a type. Sealed: only `Nil` and `Cons` of guard kinds are sets.
pub trait FactSet: sealed::Sealed {}

impl sealed::Sealed for Nil {}
impl FactSet for Nil {}

impl<H: Guard, T: FactSet> sealed::Sealed for Cons<H, T> {}
impl<H: Guard, T: FactSet> FactSet for Cons<H, T> {}

/// `K` is absent from the set `Self`.
pub trait Lacks<K: Guard>: FactSet {}

impl<K: Guard> Lacks<K> for Nil {}

macro_rules! guard_kinds {
    ($($name:ident),* $(,)?) => {
        $(
            #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
            pub struct $name;

            impl sealed::Sealed for $name {}

            impl Guard for $name {
                const KIND: GuardKind = GuardKind::$name;
            }
        )*
    };
}

guard_kinds!(Identity, SameWord, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);

/// `$k` lacks from every set whose head is one of the other kinds, and whose rest lacks it too.
macro_rules! lacks_past {
    ($k:ident: $($head:ident),*) => {
        $(
            impl<T: Lacks<$k>> Lacks<$k> for Cons<$head, T> {}
        )*
    };
}

lacks_past!(Identity: SameWord, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(SameWord: Identity, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(Live: Identity, SameWord, Realm, Declared, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(Realm: Identity, SameWord, Live, Declared, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(Declared: Identity, SameWord, Live, Realm, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(Prototype: Identity, SameWord, Live, Realm, Declared, Shape, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(Shape: Identity, SameWord, Live, Realm, Declared, Prototype, Stores, BackEdge, Int32, IntKind, Operands);
lacks_past!(Stores: Identity, SameWord, Live, Realm, Declared, Prototype, Shape, BackEdge, Int32, IntKind, Operands);
lacks_past!(BackEdge: Identity, SameWord, Live, Realm, Declared, Prototype, Shape, Stores, Int32, IntKind, Operands);
lacks_past!(Int32: Identity, SameWord, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, IntKind, Operands);
lacks_past!(Operands: Identity, SameWord, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, IntKind, Int32);
lacks_past!(IntKind: Identity, SameWord, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, Int32, Operands);

/// A kind an edge's site fact establishes: the fact's shape decides it (`admits`), so only a proof of that fact yields
/// the kind.
pub trait Establishes: Guard {
    fn admits(fact: SiteFact) -> bool;
}

impl Establishes for Shape {
    fn admits(fact: SiteFact) -> bool {
        matches!(fact, SiteFact::Shape(_))
    }
}

impl Establishes for Operands {
    fn admits(fact: SiteFact) -> bool {
        matches!(fact, SiteFact::Operands(_))
    }
}

impl Establishes for IntKind {
    fn admits(fact: SiteFact) -> bool {
        matches!(fact, SiteFact::IntKinds(_))
    }
}

impl Establishes for Int32 {
    fn admits(fact: SiteFact) -> bool {
        matches!(fact, SiteFact::Range { signed: true, bits: 32 })
    }
}

/// A set of kinds that proofs establish. `discharge` is the only way to an `Assumes<Self>`: each kind needs a proven
/// site fact that admits it, else there is no token and a rewrite needing the set does not run.
pub trait Discharge: FactSet + Sized {
    fn discharge(proofs: &[Proven<SiteFact>]) -> Option<Assumes<Self>>;
}

impl Discharge for Nil {
    fn discharge(_proofs: &[Proven<SiteFact>]) -> Option<Assumes<Nil>> {
        Some(Assumes::NONE)
    }
}

impl<K: Establishes, T: Discharge> Discharge for Cons<K, T> {
    fn discharge(proofs: &[Proven<SiteFact>]) -> Option<Assumes<Self>> {
        let rest = T::discharge(proofs)?;
        proofs.iter().any(|proof| K::admits(*proof.fact())).then(|| rest.assume::<K>())
    }
}

/// The facts a residual assumes, as a type: `S` is the set of guard kinds its code does not check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Assumes<S: FactSet>(PhantomData<S>);

impl Assumes<Nil> {
    /// The residual that assumes nothing: every guard it runs is emitted.
    pub const NONE: Self = Assumes(PhantomData);
}

impl<S: FactSet> Assumes<S> {
    /// The residual that also assumes `K`. Private: only `Discharge` adds a kind, from a proof that admits it.
    fn assume<K: Guard>(self) -> Assumes<Cons<K, S>> {
        Assumes(PhantomData)
    }

    /// The residual that also assumes `K` on a producer's proof: the fact the analysis that produced the value proved at
    /// its edge (an allocation's exact shape). Only a fact `K` admits yields the kind (`Establishes`), as for
    /// `Discharge`.
    pub fn produced<K: Establishes>(self, fact: SiteFact) -> Option<Assumes<Cons<K, S>>> {
        K::admits(fact).then(|| self.assume::<K>())
    }

    /// The token a guard of kind `K` is emitted with. Minted only where the residual does not assume `K`: a guard over an
    /// assumed fact has no token, so it does not type.
    pub fn check<K: Guard>(&self) -> Unassumed<K>
    where
        S: Lacks<K>,
    {
        Unassumed(PhantomData)
    }
}

/// The token a guard of kind `K` is emitted with, which only `Assumes::check` mints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unassumed<K: Guard>(PhantomData<K>);

impl<K: Guard> Unassumed<K> {
    /// The kind of the guard the token is for.
    pub fn kind(&self) -> GuardKind {
        K::KIND
    }
}
