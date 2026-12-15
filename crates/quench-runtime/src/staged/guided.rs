//! The product of a stage with the abstract stage: every row runs once, each operation on both
//! halves, and a condition the abstract half decides drives the other half. A guard it proves
//! holds emits nothing, and a choice it decides runs one arm. The residual is the rows on
//! `Guided<Emit>`: the Emit projection of the solve's facts, in one run of the one row (Jones,
//! Gomard and Sestoft, "Partial Evaluation and Automatic Program Generation", ch. 4: an online
//! specializer computes the static half and emits the dynamic half together). Both halves see the
//! same calls in the same order by construction, so no decision is replayed.

use super::Stage;
use super::machine::Machine;
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::closed_world::Facts;
use std::cell::RefCell;
use std::ptr::NonNull;

/// A stage `S` guided by the abstract stage's facts. It exists only inside `Guided::run`, which
/// lends it the two halves for one row: an arm of the inner stage's control re-lends the inner
/// stage that control hands the arm, so each half has one live borrow at a time.
pub struct Guided<S> {
    inner: NonNull<S>,
    facts: NonNull<Facts>,
}

crate::projection!([S: Stage] Guided<S> => as S);

impl<S: Stage> Guided<S> {
    /// Runs `body` on the product of `inner` and `facts`.
    pub fn run<T>(
        inner: &mut S,
        facts: &Facts,
        body: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let mut guided = Self {
            inner: NonNull::from(inner),
            facts: NonNull::from(facts),
        };
        body(&mut guided)
    }

    /// The inner half.
    pub(super) fn inner(&mut self) -> &mut S {
        // SAFETY: `run` lent `inner` for the life of `self`, and `self` is borrowed mutably.
        unsafe { self.inner.as_mut() }
    }

    /// The inner half, read.
    pub(super) fn inner_ref(&self) -> &S {
        // SAFETY: `run` lent `inner` for the life of `self`.
        unsafe { self.inner.as_ref() }
    }

    /// The abstract half.
    pub(super) fn facts(&self) -> &RefCell<Abstract> {
        // SAFETY: `run` lent `facts` for the life of `self`.
        unsafe { self.facts.as_ref() }.cell()
    }

    /// Both halves at once, for an inner control that re-lends the inner half to its arms: the
    /// returned borrows end before `self` is used again.
    pub(super) fn halves<'b>(&mut self) -> (&'b Facts, &'b mut S) {
        let (facts, mut inner) = (self.facts, self.inner);
        // SAFETY: `run` lent both halves for the life of `self`; the caller uses `self` only once
        // these borrows end (each inner control returns before the product goes on).
        unsafe { (facts.as_ref(), inner.as_mut()) }
    }

    /// Runs `operation` on the abstract half.
    pub(super) fn abstract_op<T>(&self, operation: impl FnOnce(&mut Abstract) -> T) -> T {
        operation(&mut self.facts().borrow_mut())
    }

    /// Runs `arm` on the product over the inner stage an inner control hands it, as an arm the
    /// abstract half did not decide: its writes are weak (`Abstract::undecided`).
    pub(super) fn arm<T>(
        inner: &mut S,
        facts: &Facts,
        arm: impl FnOnce(&mut Self) -> T,
    ) -> T {
        facts.cell().borrow_mut().enter_undecided();
        let result = Self::run(inner, facts, arm);
        facts.cell().borrow_mut().leave_undecided();
        result
    }
}

/// A per-site operand of both halves: the inner stage's, and its bits as the abstract stage reads
/// them.
#[derive(Clone, Copy, Debug)]
pub struct GuidedImm<I> {
    pub inner: I,
    pub bits: u64,
}

impl<I: From<u64>> From<u64> for GuidedImm<I> {
    fn from(bits: u64) -> Self {
        Self {
            inner: I::from(bits),
            bits,
        }
    }
}

impl<I: From<u32>> From<u32> for GuidedImm<I> {
    fn from(bits: u32) -> Self {
        Self {
            inner: I::from(bits),
            bits: u64::from(bits),
        }
    }
}

/// A word of both halves.
pub type GuidedWord<S> = (<S as Machine>::Word, AbstractValue);

/// A condition of both halves.
pub type GuidedCond<S> = (<S as Stage>::Cond, AbstractCond);

/// One call on both halves: `$method` on the inner stage with the arguments `$i`, and on the
/// abstract stage with `$a`, the two results paired. A word argument `w` is written `(w.0, w.1)`
/// or, for the common case of only words, `w` alone (the halves of each word).
macro_rules! paired {
    ($self:ident, $method:ident, ($($i:expr),*), ($($a:expr),*)) => {
        ($self.inner().$method($($i),*), $self.abstract_op(|f| f.$method($($a),*)))
    };
    ($self:ident, $method:ident, $($word:ident),+) => {
        paired!($self, $method, ($($word.0),+), ($($word.1),+))
    };
}

#[path = "guided/control.rs"]
mod control;
#[path = "guided/frame.rs"]
mod frame;
pub use frame::GuidedFrame;
#[path = "guided/flow.rs"]
mod flow;
#[path = "guided/numeric.rs"]
mod numeric;
#[path = "guided/spans.rs"]
mod spans;
#[path = "guided/stage.rs"]
mod stage;
