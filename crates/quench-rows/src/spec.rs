//! Specializers as arrows. Code and the facts it is specialized on are one value, `Staged<C, F>`; a specializer is an
//! arrow `Staged<C, F> -> Staged<C', F'>` whose output facts extend its input facts (`F' : Extends<F>`: facts are
//! never lost, `forget` is the only loss). Every tier, analysis and meta level is such an arrow:
//!
//! - a projection (interpreter quickening, b-jit stitching, u-jit and AOT `Emit`) maps code to a residual and keeps
//!   its facts;
//! - an analysis (`Learn`) keeps its code and raises its facts;
//! - a meta level is a composition: `Then(learn closed-world facts, u-jit)` is AOT, not a second compiler.
//!
//! `Id` and `Then` make specializers a category: `Then(Id, s) = s = Then(s, Id)` and `Then` is associative
//! (`assert_arrow_laws`). A fixpoint is the fold of an endo-arrow (`fix`): apply it until its facts stop moving.

use rustc_hash::FxHashMap as HashMap;
use std::hash::Hash;

/// Code with the facts it is specialized on: one object of the specialization category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged<C, F> {
    pub code: C,
    pub facts: F,
}

impl<C, F> Staged<C, F> {
    pub const fn new(code: C, facts: F) -> Self {
        Self { code, facts }
    }
}

/// `Self` holds every fact `F` does, and maybe more: `F <= Self`. `forget(embed(f)) == f`; `forget` is the only way a
/// fact is dropped, so a boundary that loses facts says so in its type.
pub trait Extends<F>: Sized {
    fn embed(facts: F) -> Self;
    fn forget(self) -> F;
}

/// Every fact set extends itself.
impl<F> Extends<F> for F {
    fn embed(facts: F) -> Self {
        facts
    }

    fn forget(self) -> F {
        self
    }
}

/// A specializer: `(Code<C>, Facts<F>) -> (Code<Self::Code>, Facts<Self::Facts>)` with `F <= Self::Facts`.
pub trait Spec<C, F> {
    /// The code it makes.
    type Code;
    /// The facts its code is specialized on: at least the input's.
    type Facts: Extends<F>;
    /// Why it makes no code for this input: data, never a fallback path.
    type Refusal;

    fn spec(
        &mut self,
        input: Staged<C, F>,
    ) -> Result<Staged<Self::Code, Self::Facts>, Self::Refusal>;
}

/// An analysis: an arrow that keeps its code and only raises its facts.
pub trait Learn<C, F> {
    type Facts: Extends<F>;
    type Refusal;

    fn learn(&mut self, code: &C, facts: F) -> Result<Self::Facts, Self::Refusal>;
}

/// The identity arrow: the unit of `Then`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Id;

impl<C, F> Spec<C, F> for Id {
    type Code = C;
    type Facts = F;
    type Refusal = core::convert::Infallible;

    fn spec(&mut self, input: Staged<C, F>) -> Result<Staged<C, F>, Self::Refusal> {
        Ok(input)
    }
}

/// An analysis as an arrow: its code passes through, its facts are what it learns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Analysis<A>(pub A);

impl<C, F, A: Learn<C, F>> Spec<C, F> for Analysis<A> {
    type Code = C;
    type Facts = A::Facts;
    type Refusal = A::Refusal;

    fn spec(&mut self, input: Staged<C, F>) -> Result<Staged<C, A::Facts>, A::Refusal> {
        let facts = self.0.learn(&input.code, input.facts)?;
        Ok(Staged::new(input.code, facts))
    }
}

/// Which arrow of a composition refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused<A, B> {
    First(A),
    Second(B),
}

/// `first`, then `then`: the composite arrow. A meta level is this, never a second specializer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Then<A, B>(pub A, pub B);

impl<C, F, A, B> Spec<C, F> for Then<A, B>
where
    A: Spec<C, F>,
    B: Spec<A::Code, A::Facts>,
    B::Facts: Extends<F>,
{
    type Code = B::Code;
    type Facts = B::Facts;
    type Refusal = Refused<A::Refusal, B::Refusal>;

    fn spec(&mut self, input: Staged<C, F>) -> Result<Staged<B::Code, B::Facts>, Self::Refusal> {
        let middle = self.0.spec(input).map_err(Refused::First)?;
        self.1.spec(middle).map_err(Refused::Second)
    }
}

/// The fixpoint of an endo-arrow, as its fold: apply `step` until its facts stop moving. Terminates where `step` is
/// monotone over a lattice of finite height, or widens (the instance's law, `WIDENING_ROUNDS` of this module).
pub fn fix<C, F, S>(step: &mut S, mut staged: Staged<C, F>) -> Result<Staged<C, F>, S::Refusal>
where
    F: Clone + PartialEq,
    S: Spec<C, F, Code = C, Facts = F>,
{
    loop {
        let before = staged.facts.clone();
        staged = step.spec(staged)?;
        if staged.facts == before {
            return Ok(staged);
        }
    }
}

/// The growths past which a node's value widens: the one limit every fixpoint widens at.
pub const WIDENING_ROUNDS: u32 = 6;

/// Whether the growth that takes a node to `count` growths widens: a growth past
/// `WIDENING_ROUNDS`. Each site says what widening does to its value; this says when.
pub const fn widens_at(count: u32) -> bool {
    count > WIDENING_ROUNDS
}

/// The growth counts of a fixpoint's nodes (blocks, cells, functions) under the one widening
/// policy: a node whose value keeps growing widens once its count is past `WIDENING_ROUNDS`.
pub struct Widening<K> {
    counts: HashMap<K, u32>,
}

impl<K> Default for Widening<K> {
    fn default() -> Self {
        Self {
            counts: HashMap::default(),
        }
    }
}

impl<K: Hash + Eq> Widening<K> {
    /// Counts one growth of `node`; true when that growth widens the node's value.
    pub fn visit(&mut self, node: K) -> bool {
        let count = self.counts.entry(node).or_default();
        *count += 1;
        widens_at(*count)
    }

    /// Whether the next growth of `node` widens, without counting it: what `visit` will say.
    pub fn widens_next(&self, node: &K) -> bool {
        widens_at(self.counts.get(node).copied().unwrap_or(0) + 1)
    }
}

/// Checks the category laws of `s` on `inputs`: `Then(Id, s) = s = Then(s, Id)`, and its output facts extend its
/// input's (`forget(spec(x).facts)` is at least `x.facts`, by `leq`).
#[cfg(test)]
pub fn assert_arrow_laws<C, F, S>(s: &mut S, inputs: &[Staged<C, F>], leq: impl Fn(&F, &F) -> bool)
where
    C: Clone,
    F: Clone,
    S: Spec<C, F>,
    S::Code: PartialEq + core::fmt::Debug,
    S::Facts: Clone + PartialEq + core::fmt::Debug,
    S::Refusal: PartialEq + core::fmt::Debug,
{
    for input in inputs {
        let alone = s.spec(input.clone());
        let left = Spec::<C, F>::spec(&mut Then(Id, &mut *s), input.clone())
            .map_err(|refused| match refused {
                Refused::First(never) => match never {},
                Refused::Second(refusal) => refusal,
            });
        assert_eq!(left, alone, "Then(Id, s) = s");
        let right = Spec::<C, F>::spec(&mut Then(&mut *s, Id), input.clone())
            .map_err(|refused| match refused {
                Refused::First(refusal) => refusal,
                Refused::Second(never) => match never {},
            });
        assert_eq!(right, alone, "Then(s, Id) = s");
        if let Ok(out) = alone {
            assert!(
                leq(&input.facts, &out.facts.forget()),
                "facts are never lost"
            );
        }
    }
}

/// A borrowed arrow is the arrow.
impl<C, F, S: Spec<C, F> + ?Sized> Spec<C, F> for &mut S {
    type Code = S::Code;
    type Facts = S::Facts;
    type Refusal = S::Refusal;

    fn spec(&mut self, input: Staged<C, F>) -> Result<Staged<S::Code, S::Facts>, S::Refusal> {
        (**self).spec(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Learns that a counter reached `limit`: facts rise by one per step, up to the limit.
    struct Count(u32);

    impl Learn<(), u32> for Count {
        type Facts = u32;
        type Refusal = core::convert::Infallible;

        fn learn(&mut self, _code: &(), facts: u32) -> Result<u32, Self::Refusal> {
            Ok(facts + u32::from(facts < self.0))
        }
    }

    /// Projects code on its facts: the residual is the code tagged with what it trusted.
    struct Tag;

    impl Spec<&'static str, u32> for Tag {
        type Code = (&'static str, u32);
        type Facts = u32;
        type Refusal = ();

        fn spec(
            &mut self,
            input: Staged<&'static str, u32>,
        ) -> Result<Staged<(&'static str, u32), u32>, ()> {
            match input.facts {
                0 => Err(()),
                facts => Ok(Staged::new((input.code, facts), facts)),
            }
        }
    }

    #[test]
    fn arrows_keep_the_category_laws() {
        let inputs = [Staged::new((), 0), Staged::new((), 3), Staged::new((), 7)];
        assert_arrow_laws(&mut Analysis(Count(5)), &inputs, |a, b| a <= b);
        let tagged = [Staged::new("f", 0), Staged::new("f", 2)];
        assert_arrow_laws(&mut Tag, &tagged, |a, b| a <= b);
    }

    #[test]
    fn regrouping_steps_preserves_the_result_and_the_refusing_step() {
        // The nesting of Refused follows the syntax tree. Compare by step.
        use Refused::{First, Second};
        struct Increment;
        impl Learn<(), u32> for Increment {
            type Facts = u32;
            type Refusal = ();
            fn learn(&mut self, _: &(), facts: u32) -> Result<u32, ()> {
                facts.checked_add(1).ok_or(())
            }
        }
        for facts in [0, u32::MAX - 3, u32::MAX - 2, u32::MAX - 1, u32::MAX] {
            let input = Staged::new((), facts);
            let step = || Analysis(Increment);
            let left = Then(Then(step(), step()), step())
                .spec(input.clone())
                .map_err(|e| match e {
                    First(First(e)) => First(e),
                    First(Second(e)) => Second(First(e)),
                    Second(e) => Second(Second(e)),
                });
            let right = Then(step(), Then(step(), step())).spec(input);
            assert_eq!(left, right);
        }
    }

    #[test]
    fn a_fixpoint_is_the_fold_of_its_step() {
        let settled = fix(&mut Analysis(Count(4)), Staged::new((), 0)).unwrap();
        assert_eq!(settled.facts, 4);
    }

    #[test]
    fn a_meta_level_is_a_composition() {
        // Learn first, then project: the projection never sees the unlearned code.
        struct Raise;
        impl Learn<&'static str, u32> for Raise {
            type Facts = u32;
            type Refusal = ();
            fn learn(&mut self, _code: &&'static str, facts: u32) -> Result<u32, ()> {
                Ok(facts + 2)
            }
        }
        assert!(Tag.spec(Staged::new("f", 0)).is_err());
        let meta = Then(Analysis(Raise), Tag)
            .spec(Staged::new("f", 0))
            .unwrap();
        assert_eq!(meta.code, ("f", 2));
    }
}
