//! The typed view of a combinator: its effect signature is its type. A `Term<E>` is a combinator whose effects are within
//! `E`. `seq`, `branch`, `loop_` and `call` union signatures in the type, and only `leaf` reads the table, once, at the
//! edge. The untyped `Combinator` stays the one representation under it.

use core::marker::PhantomData;

use crate::combinator::{Combinator, Test, Trip};
use crate::effects::{CallSig, Control, EffectSet, MayExit, Union};
use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};

/// A term whose effects are within `E`. Its markers are types only, so it carries no derives (they would bound `E`).
pub struct Term<E: EffectSet> {
    term: Combinator,
    signature: PhantomData<E>,
}

impl<E: EffectSet> Term<E> {
    fn unchecked(term: Combinator) -> Self {
        Self { term, signature: PhantomData }
    }

    /// The edge: a row is admitted at `E` only if the table says it does nothing outside `E`.
    pub fn leaf(row: RowRef, table: &impl RowTable) -> Option<Self> {
        E::EFFECTS.contains(table.effects(row)).then(|| Self::unchecked(Combinator::leaf(row)))
    }

    pub fn seq<B: EffectSet>(self, then: Term<B>) -> Term<Union<E, B>> {
        Term::unchecked(Combinator::seq(self.term, then.term))
    }

    /// `self` where `fact` holds, else a miss: a guard adds the exit's effect to the signature.
    pub fn guard(fact: u32, body: Self) -> Term<Union<MayExit, E>> {
        Term::unchecked(Combinator::guard(fact, body.term))
    }

    /// One of two arms, chosen by a pure test: the signature is both arms'.
    pub fn branch<B: EffectSet>(taken: Self, other: Term<B>) -> Term<Union<E, B>> {
        Term::unchecked(Combinator::branch(Test::Pure, taken.term, other.term))
    }

    pub fn loop_(trip: Trip, body: Self) -> Term<Union<Control, E>> {
        Term::unchecked(Combinator::loop_(trip, body.term))
    }

    pub fn into_combinator(self) -> Combinator {
        self.term
    }
}

impl Term<CallSig> {
    pub fn call(function: FunctionId) -> Self {
        Self::unchecked(Combinator::call(function))
    }
}
