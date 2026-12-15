//! A summary instance of `Stage`: a row run over `Summarized<S>` runs every operation on the abstract stage
//! (`inner`, so the row's words and conditions are the analysis's) and adds each primitive it runs to the summary `S`,
//! what `S` says of that primitive. The two summaries are the effects (`sem_effects`) and the cost (`sem_cost`), so
//! each row's declaration (its loads, stores, calls, allocations, guards) is read by both from one run. A condition's
//! arms join (`Summary::either`); the statements around them follow (`Summary::then`).

mod numeric;
mod stage;

use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::machine::Machine;
use super::region::Region;
use super::wasm::Width;
use super::{AllocKind, CallKind};
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;

/// One primitive a row runs. A summary says what it does: `sem_effects::Primitive::effects`, `sem_cost`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    /// Arithmetic, a comparison, a bit operation or a select: computes a word or condition, no memory.
    Alu,
    /// A word loaded from memory in `Region`.
    Load(Region),
    /// A word stored to memory in `Region`.
    Store(Region),
    /// The row reads the heap (`Stage::heap_read`).
    HeapRead,
    /// The row writes the heap (`Stage::heap_write`).
    HeapWrite,
    /// A guard that may leave the row at its miss.
    Guard,
    /// A loop: the row leaves the straight line.
    Loop,
    Call(CallKind),
    Allocate(AllocKind),
}

/// A summary of a row's primitives: one value per primitive, combined along the row and across the arms of a
/// condition.
pub trait Summary: Copy + Default {
    /// The summary of one primitive.
    fn of(primitive: Primitive) -> Self;
    /// Two primitives run one after the other.
    fn then(self, next: Self) -> Self;
    /// Two arms of a condition, one of which runs.
    fn either(self, other: Self) -> Self;
    /// The summary of a row nothing is known about: the top of the summary's order, which admits every row.
    fn unknown() -> Self;
}

/// The product projects one traversal onto both summaries. Each component
/// keeps its own laws for sequencing, branching and unknown operations.
impl<A: Summary, B: Summary> Summary for (A, B) {
    fn of(primitive: Primitive) -> Self {
        (A::of(primitive), B::of(primitive))
    }

    fn then(self, next: Self) -> Self {
        (self.0.then(next.0), self.1.then(next.1))
    }

    fn either(self, other: Self) -> Self {
        (self.0.either(other.0), self.1.either(other.1))
    }

    fn unknown() -> Self {
        (A::unknown(), B::unknown())
    }
}

/// The stage that sums a summary over a row: the abstract stage every operation runs on, and the summary of the
/// primitives the row has run.
#[derive(Default)]
pub struct Summarized<S: Summary> {
    inner: Abstract,
    summary: S,
}

crate::projection!([S: Summary] Summarized<S> => as Abstract);

impl<S: Summary> Summarized<S> {
    /// The summary of everything the row has run.
    pub fn summary(&self) -> S {
        self.summary
    }

    /// The abstract stage the summary runs its operations on, which the abstract frame's impls run on.
    pub(in crate::staged) fn inner_mut(&mut self) -> &mut Abstract {
        &mut self.inner
    }

    fn note(&mut self, primitive: Primitive) {
        self.summary = self.summary.then(S::of(primitive));
    }

    /// Runs `run` as one arm of a condition: its summary alone, and its writes weak, since the arm may not run.
    fn arm<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> (T, S) {
        let outer = std::mem::take(&mut self.summary);
        self.inner.enter_undecided();
        let word = run(self);
        self.inner.leave_undecided();
        (word, std::mem::replace(&mut self.summary, outer))
    }
}

impl<S: Summary> Machine for Summarized<S> {
    type Word = AbstractValue;

    fn operate(
        &mut self,
        operator: IntegerBinary,
        width: Width,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.operate(operator, width, left, right)
    }

    fn convert(&mut self, operator: ScalarConversionOperator, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.convert(operator, value)
    }
}

impl<S: Summary> Summarized<S> {
    /// Both arms run, each summarized alone; the word is the arm the condition picks, or their join where it is undecided.
    fn choose_of(
        &mut self,
        cond: AbstractCond,
        then: impl FnOnce(&mut Self) -> AbstractValue,
        otherwise: impl FnOnce(&mut Self) -> AbstractValue,
    ) -> AbstractValue {
        let (taken, taken_summary) = self.arm(then);
        let (other, other_summary) = self.arm(otherwise);
        self.summary = self.summary.then(taken_summary.either(other_summary));
        match cond.known() {
            Some(true) => taken,
            Some(false) => other,
            None => self.inner.join(taken, other),
        }
    }

    /// The body runs once for its summary, its writes weak; the state it leaves joins the entry state.
    fn loop_words_of<const N: usize>(
        &mut self,
        init: [AbstractValue; N],
        mut body: impl FnMut(&mut Self, [AbstractValue; N]) -> (AbstractCond, [AbstractValue; N]),
    ) -> [AbstractValue; N] {
        self.note(Primitive::Loop);
        let ((_, next), summary) = self.arm(|stage| body(stage, init));
        self.summary = self.summary.then(summary);
        std::array::from_fn(|index| self.inner.join(init[index], next[index]))
    }
}
