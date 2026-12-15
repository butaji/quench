//! Typed rewrites. A rewrite names the facts it assumes as a guard-kind set (`Needs`), and its `apply` takes the
//! `Assumes<Needs>` token. The token exists only where the edge's site proofs discharge the set (`guard::Discharge`), so
//! `run` is the one entry: without the proofs there is no token, and the input comes back unrewritten.

use quench_edge::{Proven, SiteFact};

use crate::effects::EffectSet;
use crate::epoch::Epoch;
use crate::guard::{Assumes, Cons, Discharge, Int32, Nil, Shape};
use crate::row::RowRef;
use crate::typed::{Guarded, Term};

/// A rewrite of a term's input into a term of the same signature and epochs.
pub trait Rewrite {
    /// The facts the rewrite assumes.
    type Needs: Discharge;
    /// What it rewrites, at effect signature `E` and epochs `S`.
    type Input<E: EffectSet, S: Epoch>;

    /// Whether the proofs cover this input's own subject, beyond the set's discharge. A rewrite whose facts name no
    /// subject (an int32 range) is covered by any discharge.
    fn covers<E: EffectSet, S: Epoch>(&self, _input: &Self::Input<E, S>, _proofs: &[Proven<SiteFact>]) -> bool {
        true
    }

    fn apply<E: EffectSet, S: Epoch>(&self, input: Self::Input<E, S>, proof: Assumes<Self::Needs>) -> Term<E, S, S>;
}

/// Applies `rule` to `input` where `proofs` discharge its needs and cover its subject. Otherwise the input comes back
/// as the error.
pub fn run<R: Rewrite, E: EffectSet, S: Epoch>(
    rule: &R,
    input: R::Input<E, S>,
    proofs: &[Proven<SiteFact>],
) -> Result<Term<E, S, S>, R::Input<E, S>> {
    match <R::Needs as Discharge>::discharge(proofs) {
        Some(proof) if rule.covers(&input, proofs) => Ok(rule.apply(input, proof)),
        _ => Err(input),
    }
}

/// An int32 add whose result the site proved int32: the wrapping add (`wrapping`, the same row's wrapping form) computes
/// the same word and skips the overflow check. Its rows keep their effects, which the caller vouches for.
pub struct WrapInt32Add {
    pub wrapping: fn(RowRef) -> RowRef,
}

impl Rewrite for WrapInt32Add {
    type Needs = Cons<Int32, Nil>;
    type Input<E: EffectSet, S: Epoch> = Term<E, S, S>;

    fn apply<E: EffectSet, S: Epoch>(&self, input: Term<E, S, S>, _proof: Assumes<Cons<Int32, Nil>>) -> Term<E, S, S> {
        input.relabel(&self.wrapping)
    }
}

/// A guard whose shape check the site's `Shape` fact already proved: the body runs without its exit.
pub struct ElideShapeCheck;

impl Rewrite for ElideShapeCheck {
    type Needs = Cons<Shape, Nil>;
    type Input<E: EffectSet, S: Epoch> = Guarded<E, S, S>;

    /// The guard tests the shape a proof holds of: its fact is the proven shape.
    fn covers<E: EffectSet, S: Epoch>(&self, input: &Guarded<E, S, S>, proofs: &[Proven<SiteFact>]) -> bool {
        proofs
            .iter()
            .any(|proof| matches!(*proof.fact(), SiteFact::Shape(shape) if shape == input.fact()))
    }

    fn apply<E: EffectSet, S: Epoch>(&self, input: Guarded<E, S, S>, _proof: Assumes<Cons<Shape, Nil>>) -> Term<E, S, S> {
        input.into_body()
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
        prove_site(SiteFact::Shape(7), Observed::Shape(7)).expect("the shape seen")
    }

    fn add() -> Term<Pure, Start, Start> {
        Term::leaf(RowRef::new(1, 0), &Table).expect("a pure row")
    }

    #[test]
    fn a_rewrite_without_its_facts_has_no_token_and_does_not_apply() {
        let rule = WrapInt32Add { wrapping: |row| RowRef::new(row.op + 10, row.form) };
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
    fn a_wrapping_rewrite_keeps_the_pure_signature() {
        let rule = WrapInt32Add { wrapping: |row| RowRef::new(row.op + 10, row.form) };
        let Ok(rewritten) = run(&rule, add(), &[int32_proof()]) else {
            panic!("expected an int32 proof");
        };
        assert_eq!(rewritten.into_combinator().effects(&Table), Effects::PURE);
    }
}
