//! Typed rewrites. A rewrite names the facts it assumes as a guard-kind set (`Needs`), and its `apply` takes the
//! `Assumes<Needs>` token. The token exists only where the edge's site proofs discharge the set (`guard::Discharge`), so
//! `run` is the one entry: without the proofs there is no token, and the input comes back unrewritten.

use quench_edge::{Proven, SiteFact};

use crate::effects::EffectSet;
use crate::epoch::Epoch;
use crate::guard::{Assumes, Cons, Discharge, Int32, Nil, Shape};
use crate::row::{RowRef, RowTable};
use crate::typed::{Guarded, Replacement, Term};

/// A rewrite of a term's input into a term of the same signature and epochs.
pub trait Rewrite {
    /// The facts the rewrite assumes.
    type Needs: Discharge;
    /// What it rewrites, at effect signature `E` and epochs `S`.
    type Input<E: EffectSet, S: Epoch>;

    /// The token proves the required kinds. The rule matches the subject
    /// and returns the original input when the proofs do not cover it.
    fn apply<E: EffectSet, S: Epoch>(
        &self,
        input: Self::Input<E, S>,
        proof: Assumes<Self::Needs>,
        proofs: &[Proven<SiteFact>],
    ) -> Result<Term<E, S, S>, Self::Input<E, S>>;
}

/// Applies `rule` to `input` where `proofs` discharge its needs and cover its subject. Otherwise the input comes back
/// as the error.
pub fn run<R: Rewrite, E: EffectSet, S: Epoch>(
    rule: &R,
    input: R::Input<E, S>,
    proofs: &[Proven<SiteFact>],
) -> Result<Term<E, S, S>, R::Input<E, S>> {
    match <R::Needs as Discharge>::discharge(proofs) {
        Some(proof) => rule.apply(input, proof, proofs),
        None => Err(input),
    }
}

/// Two forms of an int32 add with the same effects. Only a proven int32 result
/// permits the wrapping form to skip the overflow check.
pub struct WrapInt32Add(Replacement);

impl WrapInt32Add {
    pub fn new(checked: RowRef, wrapping: RowRef, table: &impl RowTable) -> Option<Self> {
        Replacement::new(checked, wrapping, table).map(Self)
    }
}

impl Rewrite for WrapInt32Add {
    type Needs = Cons<Int32, Nil>;
    type Input<E: EffectSet, S: Epoch> = Term<E, S, S>;

    fn apply<E: EffectSet, S: Epoch>(
        &self,
        input: Term<E, S, S>,
        _: Assumes<Self::Needs>,
        _: &[Proven<SiteFact>],
    ) -> Result<Term<E, S, S>, Term<E, S, S>> {
        input.replace_leaf(&self.0)
    }
}

/// A guard whose shape check the site's `Shape` fact already proved: the body runs without its exit.
pub struct ElideShapeCheck;

impl Rewrite for ElideShapeCheck {
    type Needs = Cons<Shape, Nil>;
    type Input<E: EffectSet, S: Epoch> = Guarded<E, S, S>;

    fn apply<E: EffectSet, S: Epoch>(
        &self,
        input: Guarded<E, S, S>,
        _: Assumes<Self::Needs>,
        proofs: &[Proven<SiteFact>],
    ) -> Result<Term<E, S, S>, Guarded<E, S, S>> {
        if proofs.iter().any(|proof| matches!(*proof.fact(), SiteFact::Shape(shape) if shape.raw() == input.fact())) {
            Ok(input.into_body())
        } else {
            Err(input)
        }
    }
}

#[cfg(test)]
mod tests {
    use quench_edge::{Observed, SiteFact, prove_site};

    use super::*;
    use crate::Effects;
    use crate::effects::{Pure, Reads};
    use crate::epoch::Start;
    use crate::testing::Table;

    fn int32_proof() -> Proven<SiteFact> {
        prove_site(SiteFact::Range { signed: true, bits: 32 }, Observed::Int(5)).expect("an int32 result")
    }

    fn shape_proof() -> Proven<SiteFact> {
        let shape = quench_edge::ShapeId::from_raw(7);
        prove_site(SiteFact::Shape(shape), Observed::Shape(shape)).expect("the shape seen")
    }

    fn wrap() -> WrapInt32Add {
        WrapInt32Add::new(RowRef::new(1, 0), RowRef::new(11, 0), &Table).expect("pure forms")
    }

    #[test]
    fn replacing_a_row_cannot_change_effects() {
        for op in [3, 4] {
            assert!(WrapInt32Add::new(RowRef::new(1, 0), RowRef::new(op, 0), &Table).is_none());
        }
    }

    fn add() -> Term<Pure, Start, Start> {
        Term::leaf(RowRef::new(1, 0), &Table).expect("a pure row")
    }

    #[test]
    fn a_rewrite_without_its_facts_has_no_token_and_does_not_apply() {
        let rule = wrap();
        assert!(run(&rule, add(), &[]).is_err());
        assert!(run(&rule, add(), &[shape_proof()]).is_err());
        assert!(run(&rule, add(), &[int32_proof()]).is_ok());
    }

    #[test]
    fn a_shape_check_elides_only_under_a_shape_proof() {
        let guarded = |fact| Guarded::new(fact, Term::<Reads>::leaf(RowRef::new(4, 0), &Table).expect("a read"));
        assert!(run(&ElideShapeCheck, guarded(7), &[int32_proof()]).is_err());
        assert!(run(&ElideShapeCheck, guarded(9), &[shape_proof()]).is_err());
        let Ok(body) = run(&ElideShapeCheck, guarded(7), &[shape_proof()]) else {
            panic!("expected a shape proof of the guarded shape");
        };
        assert_eq!(body.into_combinator().effects(&Table), Effects::READS_HEAP);
    }

    #[test]
    fn one_site_proof_does_not_rewrite_a_whole_run() {
        let Err(term) = run(&wrap(), add().seq(add()), &[int32_proof()]) else {
            panic!("expected the original run");
        };
        assert_eq!(term.into_combinator(), add().seq(add()).into_combinator());
    }

    #[test]
    fn a_wrapping_rewrite_keeps_the_pure_signature() {
        let rule = wrap();
        let Ok(rewritten) = run(&rule, add(), &[int32_proof()]) else {
            panic!("expected an int32 proof");
        };
        let result = rewritten.into_combinator();
        assert_eq!(result, crate::Combinator::leaf(RowRef::new(11, 0)));
        assert_eq!(result.effects(&Table), Effects::PURE);
    }
}
