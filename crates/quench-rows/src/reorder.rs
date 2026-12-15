//! The typed swap: two terms that keep the heap epoch may run in either order where their effect signatures prove it.
//! A store or a call moves the epoch, so it is not a `Term<_, S, S>` and has no swap: reordering it does not type.
//! `Commutes` is the typed form of `Effects::commutes_with`; the laws check that the two agree.

use crate::effects::{EffectSet, Pure, Reads, Union};
use crate::epoch::Epoch;
use crate::typed::Term;

/// `Self` may run in either order with `B`: `Self` is pure, or both are reads.
pub trait Commutes<B: EffectSet>: EffectSet {}

impl<B: EffectSet> Commutes<B> for Pure {}
impl Commutes<Pure> for Reads {}
impl Commutes<Reads> for Reads {}

/// `second` then `first`, as the swap of `first` then `second`. Only epoch-keeping terms with commuting signatures swap.
pub fn swap<A, B, S>(first: Term<A, S, S>, second: Term<B, S, S>) -> Term<Union<B, A>, S, S>
where
    A: Commutes<B>,
    B: EffectSet,
    S: Epoch,
{
    second.seq(first)
}
