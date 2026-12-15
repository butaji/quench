//! The typed view of a combinator: its effect signature and its heap epoch are its type. A `Term<E, Pre, Post>` is a
//! combinator whose effects are within `E`, that runs from heap epoch `Pre` to `Post` (`epoch`). A row that writes the
//! heap or runs guest code moves the epoch; a pure or read row keeps it. `seq` chains epochs, `branch` and `guard`
//! need their arms to agree on them, and `loop_` takes a body that keeps them. Only the edges (`leaf`, `moving_leaf`)
//! read the table, once. The untyped `Combinator` stays the one representation under it.

use core::marker::PhantomData;

use crate::combinator::{Combinator, Test, Trip};
use crate::effects::{CallSig, Control, EffectSet, Effects, MayExit, Union};
use crate::epoch::{Epoch, Next, Start};
use crate::region::FunctionId;
use crate::row::{RowRef, RowTable};

/// Whether a row with `effects` moves the heap epoch: it writes the heap or runs guest code.
fn moves(effects: Effects) -> bool {
    effects.contains(Effects::WRITES_HEAP) || effects.contains(Effects::CALLS_JS)
}

/// A term whose effects are within `E`, from epoch `Pre` to `Post`. Its markers are types only, so it carries no derives.
pub struct Term<E: EffectSet, Pre: Epoch = Start, Post: Epoch = Pre> {
    term: Combinator,
    signature: PhantomData<(E, Pre, Post)>,
}

impl<E: EffectSet, Pre: Epoch, Post: Epoch> Term<E, Pre, Post> {
    fn unchecked(term: Combinator) -> Self {
        Self { term, signature: PhantomData }
    }

    /// `self`, then `then`: the signatures union, and the epochs chain.
    pub fn seq<B: EffectSet, Last: Epoch>(self, then: Term<B, Post, Last>) -> Term<Union<E, B>, Pre, Last> {
        Term::unchecked(Combinator::seq(self.term, then.term))
    }

    /// One of two arms, chosen by a pure test: both arms run from `Pre` to `Post`.
    pub fn branch<B: EffectSet>(taken: Self, other: Term<B, Pre, Post>) -> Term<Union<E, B>, Pre, Post> {
        Term::unchecked(Combinator::branch(Test::Pure, taken.term, other.term))
    }

    /// The same term with each row replaced by `row`. The caller vouches that the new rows have the same effects.
    pub fn relabel(self, row: &impl Fn(RowRef) -> RowRef) -> Self {
        Self::unchecked(relabel_combinator(self.term, row))
    }

    pub fn into_combinator(self) -> Combinator {
        self.term
    }
}

impl<E: EffectSet, S: Epoch> Term<E, S, S> {
    /// The edge of a row that keeps the epoch: admitted at `E` only if the table says it neither writes the heap nor
    /// runs guest code.
    pub fn leaf(row: RowRef, table: &impl RowTable) -> Option<Self> {
        let effects = table.effects(row);
        (E::EFFECTS.contains(effects) && !moves(effects)).then(|| Self::unchecked(Combinator::leaf(row)))
    }

    /// A loop over a body that keeps the epoch: the loop keeps it too.
    pub fn loop_(trip: Trip, body: Self) -> Term<Union<Control, E>, S, S> {
        Term::unchecked(Combinator::loop_(trip, body.term))
    }
}

impl<E: EffectSet, S: Epoch> Term<E, S, Next<S>> {
    /// The edge of a row that moves the epoch: admitted at `E` only if the table says it writes the heap or runs guest code.
    pub fn moving_leaf(row: RowRef, table: &impl RowTable) -> Option<Self> {
        let effects = table.effects(row);
        (E::EFFECTS.contains(effects) && moves(effects)).then(|| Self::unchecked(Combinator::leaf(row)))
    }
}

impl<S: Epoch> Term<CallSig, S, Next<S>> {
    pub fn call(function: FunctionId) -> Self {
        Self::unchecked(Combinator::call(function))
    }
}

/// A guard: `body` runs where `fact` holds, else the residual exits. It is its own type, not a `Term`, so a rewrite can
/// take the body back out (a shape check that holds needs no exit).
pub struct Guarded<E: EffectSet, Pre: Epoch, Post: Epoch> {
    fact: u32,
    body: Term<E, Pre, Post>,
}

impl<E: EffectSet, Pre: Epoch, Post: Epoch> Guarded<E, Pre, Post> {
    pub fn new(fact: u32, body: Term<E, Pre, Post>) -> Self {
        Self { fact, body }
    }

    /// The fact the guard tests (a shape id for a shape guard).
    pub fn fact(&self) -> u32 {
        self.fact
    }

    /// The body, without its exit: the caller holds the proof of the fact the guard tested.
    pub fn into_body(self) -> Term<E, Pre, Post> {
        self.body
    }

    /// The guard as a term: its signature adds the exit.
    pub fn into_term(self) -> Term<Union<MayExit, E>, Pre, Post> {
        Term::unchecked(Combinator::guard(self.fact, self.body.term))
    }
}

/// `term` with each leaf row mapped through `row`, the composition forms kept.
fn relabel_combinator(term: Combinator, row: &impl Fn(RowRef) -> RowRef) -> Combinator {
    match term {
        Combinator::Leaf(leaf) => Combinator::leaf(row(leaf)),
        Combinator::Run(rows) => Combinator::sequence(rows.into_iter().map(row)),
        Combinator::Seq(first, then) => Combinator::seq(relabel_combinator(*first, row), relabel_combinator(*then, row)),
        Combinator::Branch { test, taken, other } => {
            Combinator::branch(test, relabel_combinator(*taken, row), relabel_combinator(*other, row))
        }
        Combinator::Loop { trip, body } => Combinator::loop_(trip, relabel_combinator(*body, row)),
        unit_or_call @ (Combinator::Id | Combinator::Leave | Combinator::Call(_)) => unit_or_call,
    }
}
