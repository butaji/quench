//! Binding times as types. A value known when the code is built is `Static`; one known while a dependency holds is
//! `Stable`; anything else is `Dyn`. Lifting goes down freely (`Static` to `Stable` to `Dyn`). Promotion goes up only
//! through a `Proven` fact, which only an edge makes: there is no `From<Dyn<T>>` for `Static<T>` or `Stable<T, D>`.

use core::marker::PhantomData;

/// A value fixed when the code is built: a specializer folds it into the residual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Static<T>(T);

impl<T> Static<T> {
    /// A build-time value (a const parameter, a catalog entry, a literal of the program).
    pub const fn new(value: T) -> Self {
        Self(value)
    }
    pub const fn get(&self) -> &T {
        &self.0
    }
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// What a `Stable` value depends on: invalidating it retires every residual that assumed the value.
pub trait Dependency: Copy {
    /// The dependency's identity in the registry that invalidates it.
    fn id(self) -> u32;
}

/// A value fixed while `D` holds: a residual may fold it, recorded against `D`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stable<T, D: Dependency> {
    value: T,
    dependency: D,
}

impl<T, D: Dependency> Stable<T, D> {
    /// `value` under `dependency`, promoted by the fact an edge proved of it.
    pub fn promote<F: Fact<Subject = T>>(proof: Proven<'_, F>, dependency: D) -> Self {
        Self { value: proof.subject.0, dependency }
    }
    /// A static value is stable under any dependency.
    pub fn lift(value: Static<T>, dependency: D) -> Self {
        Self { value: value.0, dependency }
    }
    pub fn get(&self) -> &T {
        &self.value
    }
    pub fn dependency(&self) -> D {
        self.dependency
    }
}

/// A value known only when the code runs: a residual computes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dyn<T>(T);

impl<T> Dyn<T> {
    pub const fn new(value: T) -> Self {
        Self(value)
    }
    /// Any static value can be used where a dynamic one is.
    pub fn lift(value: Static<T>) -> Self {
        Self(value.0)
    }
    pub fn get(&self) -> &T {
        &self.0
    }
}

/// A fact about a subject: a type, a shape, a range. Checking it is the edge's job, once.
pub trait Fact: Copy {
    type Subject;
    /// Whether `subject` has this fact; run only by `Edge::check`.
    fn holds(self, subject: &Self::Subject) -> bool;
}

/// The point where a fact is checked: an entry, a mutation, a call boundary. Facts proven here travel with values.
pub struct Edge<'edge> {
    _scope: PhantomData<&'edge mut ()>,
}

impl<'edge> Edge<'edge> {
    /// Runs `body` with an edge: the proofs it makes cannot leave it (`'edge`).
    pub fn scope<R>(body: impl for<'e> FnOnce(&Edge<'e>) -> R) -> R {
        body(&Edge { _scope: PhantomData })
    }
    /// Checks `fact` of `subject` here, once: the proof is the only way to promote the subject's binding time.
    pub fn check<F: Fact>(&self, fact: F, subject: Dyn<F::Subject>) -> Option<Proven<'edge, F>> {
        fact.holds(subject.get()).then_some(Proven { fact, subject, _edge: PhantomData })
    }
}

/// Own the checked input so promotion cannot substitute a different value of the same type.
pub struct Proven<'edge, F: Fact> {
    fact: F,
    subject: Dyn<F::Subject>,
    _edge: PhantomData<&'edge ()>,
}

impl<F: Fact> Proven<'_, F> {
    pub fn fact(&self) -> F {
        self.fact
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Int32;
    impl Fact for Int32 {
        type Subject = f64;
        fn holds(self, subject: &f64) -> bool {
            f64::from(*subject as i32) == *subject
        }
    }
    #[derive(Clone, Copy)]
    struct Shape(u32);
    impl Dependency for Shape {
        fn id(self) -> u32 {
            self.0
        }
    }

    #[test]
    fn promotion_needs_an_edge_proof() {
        Edge::scope(|edge| {
            let value = Dyn::new(3.0);
            let proof = edge.check(Int32, value).expect("3 is an int32");
            let stable = Stable::promote(proof, Shape(7));
            assert_eq!(*stable.get(), 3.0);
            assert_eq!(stable.dependency().id(), 7);
            assert!(edge.check(Int32, Dyn::new(0.5)).is_none());
        });
    }
}
