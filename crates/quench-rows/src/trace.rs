//! Ordered effects. A `Trace` is the steps a combinator runs, in order: a write followed by a read is not a read
//! followed by a write, and a set-union summary forgets that. A loop is one summary step marked as a loop (its body
//! is never unrolled); a call is one opaque step. Anything that reorders or fuses steps asks `commutes_with`.

use crate::Effects;

/// One step of a trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// One row's effects, or a guard's exit: a step that runs once, in place.
    Atom(Effects),
    /// A loop kernel: the union of its body's effects, marked as a loop. The body is summarized, not unrolled.
    Loop(Effects),
    /// A call: one opaque step, its effects those of a call.
    Opaque(Effects),
    /// A branch whose arms may both run: the union of their effects. Only a branch with no exit arm keeps its order.
    Branch(Effects),
}

impl Step {
    pub const fn effects(self) -> Effects {
        match self {
            Step::Atom(effects) | Step::Loop(effects) | Step::Opaque(effects) | Step::Branch(effects) => effects,
        }
    }
}

/// An ordered sequence of steps. `then` concatenates, so it is associative; `Trace::pure()` is its identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace(Vec<Step>);

impl Trace {
    /// The trace of no step: the identity of `then`.
    pub const fn pure() -> Self {
        Trace(Vec::new())
    }
    /// A trace of one step.
    pub fn of(step: Step) -> Self {
        Trace(vec![step])
    }
    /// `self`, then `other`.
    pub fn then(mut self, other: Trace) -> Trace {
        self.0.extend(other.0);
        self
    }
    pub fn steps(&self) -> &[Step] {
        &self.0
    }
    /// The union of the steps' effects: a derived helper that forgets the order.
    pub fn summary(&self) -> Effects {
        let mut effects = Effects::PURE;
        effects.extend(self.0.iter().copied());
        effects
    }
    /// Whether reordering this trace with `other` is unobservable. Decided on the summaries: a conflict between any
    /// step of one and any step of the other is a conflict of the unions, since the predicate is an existential.
    pub fn commutes_with(&self, other: &Trace) -> bool {
        self.summary().commutes_with(other.summary())
    }
}

impl Extend<Step> for Trace {
    fn extend<I: IntoIterator<Item = Step>>(&mut self, steps: I) {
        self.0.extend(steps);
    }
}

/// Forget order at the consumer. A summary needs no intermediate trace or storage.
impl Extend<Step> for Effects {
    fn extend<I: IntoIterator<Item = Step>>(&mut self, steps: I) {
        *self = steps.into_iter().fold(*self, |all, step| all | step.effects());
    }
}
