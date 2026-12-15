//! Parametric proof carrier (`Proved`), fact token (`FactToken`), subtyping (`Implies`),
//! and dependency holder (`Held`). One definition backs `Int32`, `Float64`, `Shaped`,
//! `Linked`, `ArrayRecord`, and `TypedView` proofs with zero runtime overhead.

use core::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// Marker trait for proof kinds carried by [`Proved`] and [`FactToken`].
pub trait ProofTag: sealed::Sealed + Copy + core::fmt::Debug + Eq {}

/// Sealed tag types identifying each proof kind.
pub mod tag {
    macro_rules! proof_tags {
        ($($name:ident),+ $(,)?) => {
            $(
                #[derive(Clone, Copy, Debug, PartialEq, Eq)]
                pub struct $name;
                impl super::sealed::Sealed for $name {}
                impl super::ProofTag for $name {}
            )+
        };
    }

    proof_tags!(Int32, Float64, Shaped, Linked, ArrayRecord, TypedView, ImmediateElement);
}

/// Subtyping relation between proof tags: a proof of `Self` implies a proof of `Target`.
pub trait Implies<Target: ProofTag>: ProofTag {}

impl Implies<tag::Shaped> for tag::Linked {}

/// Zero-sized witness that a fact of kind `T` holds without running another check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactToken<T>(PhantomData<T>);

impl<T: ProofTag> FactToken<T> {
    #[inline]
    pub(super) const fn mint() -> Self {
        Self(PhantomData)
    }
}

/// Machine word `W` carrying a static or edge-checked proof of kind `T`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Proved<W, T>(pub(super) W, PhantomData<T>);

impl<W: Copy, T: ProofTag> Proved<W, T> {
    /// Wraps `word` using a previously established fact token; runs no check.
    #[inline]
    pub fn by_token(word: W, _fact: FactToken<T>) -> Self {
        Self(word, PhantomData)
    }

    #[inline]
    pub(super) const fn new_proved(word: W) -> Self {
        Self(word, PhantomData)
    }

    /// The underlying proved word.
    #[inline]
    pub fn word(self) -> W {
        self.0
    }

    /// The fact token witnessed by this proof.
    #[inline]
    pub fn fact(self) -> FactToken<T> {
        FactToken::mint()
    }

    /// Weakens this proof into an implied weaker proof without re-checking.
    #[inline]
    pub fn weaken<U: ProofTag>(self) -> Proved<W, U>
    where
        T: Implies<U>,
    {
        Proved(self.0, PhantomData)
    }
}

/// Backing store for a dependency holder (`Held`).
#[cfg(not(stencil_build))]
pub trait DependencyStore: Default {
    type Item;
    fn insert_dep(&mut self, item: Self::Item);
}

#[cfg(not(stencil_build))]
impl DependencyStore for crate::bitset::BitSet {
    type Item = u32;

    #[inline]
    fn insert_dep(&mut self, shape: u32) {
        self.insert_growing(shape as usize);
    }
}

#[cfg(not(stencil_build))]
impl<T: Ord> DependencyStore for std::collections::BTreeSet<T> {
    type Item = T;

    #[inline]
    fn insert_dep(&mut self, item: T) {
        self.insert(item);
    }
}

#[cfg(not(stencil_build))]
impl DependencyStore for bool {
    type Item = ();

    #[inline]
    fn insert_dep(&mut self, _: ()) {
        *self = true;
    }
}

/// Dependency recorder parametrized by its backing store `S` and proof tag `T`.
#[cfg(not(stencil_build))]
pub struct Held<S, T>(S, PhantomData<T>);

#[cfg(not(stencil_build))]
impl<S: Default, T> Default for Held<S, T> {
    fn default() -> Self {
        Self(S::default(), PhantomData)
    }
}

#[cfg(not(stencil_build))]
impl<S: DependencyStore, T: ProofTag> Held<S, T> {
    /// Records `item` and mints the corresponding fact token.
    #[inline]
    pub fn record(&mut self, item: S::Item) -> FactToken<T> {
        self.0.insert_dep(item);
        FactToken::mint()
    }

    /// Drains the recorded dependencies, resetting the store.
    pub fn take(&mut self) -> S {
        std::mem::take(&mut self.0)
    }
}

const _: () =
    assert!(core::mem::size_of::<Proved<u64, tag::Int32>>() == core::mem::size_of::<u64>());
const _: () = assert!(core::mem::size_of::<FactToken<tag::Shaped>>() == 0);

#[cfg(all(test, not(stencil_build)))]
mod tests {
    use super::*;
    use crate::staged::{HeldShapes, HeldViews, Linked, Shaped};

    const SAMPLE_WORD: u64 = 42;
    const SAMPLE_SHAPE: quench_edge::ShapeId = quench_edge::ShapeId::from_raw(9);

    #[test]
    fn proof_mapping_preserves_identity_composition_and_weakening() {
        let linked = Linked::new_proved(SAMPLE_WORD);
        assert_eq!(linked.map(core::convert::identity), linked);
        let pair = |word| (word, word);
        let project = |(_, right)| right;
        assert_eq!(linked.map(pair).map(project), linked.map(|word| project(pair(word))));
        assert_eq!(linked.map(pair).shaped(), linked.shaped().map(pair));
    }

    #[test]
    fn linked_proof_weakens_to_shaped_without_rechecking() {
        let linked = Linked::new_proved(SAMPLE_WORD);
        let shaped: Shaped<u64> = linked.weaken();
        assert_eq!(shaped.word(), SAMPLE_WORD);
        assert_eq!(linked.shaped().record(), SAMPLE_WORD);
    }

    #[test]
    fn held_stores_record_dependencies_and_mint_tokens() {
        let mut shapes = HeldShapes::default();
        let shape_fact = shapes.hold(SAMPLE_SHAPE);
        let shaped = Shaped::by_token(SAMPLE_WORD, shape_fact);
        assert_eq!(shaped.record(), SAMPLE_WORD);
        assert!(shapes.take().contains(SAMPLE_SHAPE.index()));
        assert!(shapes.take().is_empty());

        let mut names = Held::<std::collections::BTreeSet<&'static str>, tag::Shaped>::default();
        let token = names.record("global");
        assert_eq!(Shaped::by_token(SAMPLE_WORD, token).record(), SAMPLE_WORD);
        assert!(names.take().contains("global"));
        assert!(names.take().is_empty());

        let mut views = HeldViews::default();
        let _ = views.record(());
        assert!(views.take());
        assert!(!views.take());
    }
}
