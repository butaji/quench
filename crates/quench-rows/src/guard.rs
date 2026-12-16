//! The guard kinds as types. A residual's code assumes the facts its edges proved (`binding::Proven`); `Assumes<S>` carries
//! the set of kinds it assumes as a type `S`, built from `Nil` by `Assumes::assume`. A guard of kind `K` is emitted with an
//! `Unassumed<K>` token, which `Assumes::check` mints only where `S: Lacks<K>`: a guard over an assumed fact does not type.
//!
//! `Lacks<K>` holds for `Nil` and for `Cons<H, T>` when `H` differs from `K` and `T` lacks `K`.
//! The guard list gives each marker a distinct tuple depth. Different depths prove distinct kinds.
//!
//! Types only: every marker is a zero-sized type and every token is zero-sized, so the check costs nothing at run time.

use std::marker::PhantomData;

use quench_edge::{Proven, SiteFact};

mod sealed {
    pub trait Sealed {}

    // Peel one layer from both indices until exactly one is empty.
    // Equal indices reach ((), ()), for which there is no proof.
    pub trait Different<Other> {}
    impl<T> Different<(T,)> for () {}
    impl<T> Different<()> for (T,) {}
    impl<A: Different<B>, B> Different<(B,)> for (A,) {}
}

/// A guard kind as a type: the marker of one `GuardKind`.
pub trait Guard: sealed::Sealed {
    type Index;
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

impl<H: Guard, K: Guard, T: Lacks<K>> Lacks<K> for Cons<H, T>
where
    H::Index: sealed::Different<K::Index>,
{}

macro_rules! guard_kinds {
    ($($name:ident),+ $(,)?) => {
        /// The kinds a residual may assume, including an int32 result proved by a range.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum GuardKind { $($name),+ }

        guard_kinds!(@markers (); $($name),+);
    };
    (@markers $index:ty; $head:ident $(, $tail:ident)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct $head;

        impl sealed::Sealed for $head {}

        impl Guard for $head {
            type Index = $index;
            const KIND: GuardKind = GuardKind::$head;
        }

        guard_kinds!(@markers ($index,); $($tail),*);
    };
    (@markers $index:ty;) => {};
}

guard_kinds!(Identity, SameWord, Live, Realm, Declared, Prototype, Shape, Stores, BackEdge, Int32, IntKind, Operands);

/// A kind an edge's site fact establishes: the fact's shape decides it (`admits`), so only a proof of that fact yields
/// the kind.
pub trait Establishes: Guard {
    fn admits(fact: SiteFact) -> bool;
}

/// The kind each guard's establishing fact: a site fact admits the kind when it matches the pattern.
macro_rules! establishes {
    ($($Kind:ty => $fact:pat),* $(,)?) => {
        $(impl Establishes for $Kind {
            fn admits(fact: SiteFact) -> bool {
                matches!(fact, $fact)
            }
        })*
    };
}

establishes! {
    Shape => SiteFact::Shape(_),
    Operands => SiteFact::Operands(_),
    IntKind => SiteFact::IntKinds(_),
    Int32 => SiteFact::Range { signed: true, bits: 32 },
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
///
/// ```compile_fail,E0277
/// use quench_rows::guard::{Assumes, Cons, Nil, Shape};
/// let _: Assumes<Cons<Shape, Nil>> = Default::default();
/// ```
///
/// ```compile_fail,E0277
/// use quench_rows::guard::{Assumes, Cons, Nil, Shape, Int32};
/// fn redundant(proof: Assumes<Cons<Int32, Cons<Shape, Nil>>>) {
///     proof.check::<Shape>();
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
