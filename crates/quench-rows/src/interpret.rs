//! Interpretation: the meaning of an event is a step with explicit effects. `Semantics::step` returns `M<State>`, the
//! next state together with the ordered `Trace` of the steps that produced it, so effects are data, not side
//! channels. Sequencing two steps is Kleisli composition (`kleisli`): traces concatenate in order through `then`.
//! `fold` is the one interpreter: `state = fold(step, initial, events)`.

use crate::RowRef;
use crate::trace::{Step, Trace};

/// A value with the ordered trace of the steps that produced it: the writer monad over `Trace`.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct M<T> {
    value: T,
    trace: Trace,
}

impl<T> M<T> {
    /// A value with no step: the unit of `bind`.
    pub fn pure(value: T) -> Self {
        Self {
            value,
            trace: Trace::pure(),
        }
    }
    /// A value produced by one step.
    pub fn emit(step: Step, value: T) -> Self {
        Self {
            value,
            trace: Trace::of(step),
        }
    }
    /// `f` applied to the value; `f`'s trace runs after this one's.
    pub fn bind<U>(self, f: impl FnOnce(T) -> M<U>) -> M<U> {
        let next = f(self.value);
        M {
            value: next.value,
            trace: self.trace.then(next.trace),
        }
    }
    pub fn value(&self) -> &T {
        &self.value
    }
    pub fn trace(&self) -> &Trace {
        &self.trace
    }
    pub fn into_parts(self) -> (T, Trace) {
        (self.value, self.trace)
    }
}

/// The Kleisli composition of two steps: `f`, then `g` on its value. Traces concatenate in order.
pub fn kleisli<A, B, C>(
    f: impl FnOnce(A) -> M<B>,
    g: impl FnOnce(B) -> M<C>,
) -> impl FnOnce(A) -> M<C> {
    move |a| f(a).bind(g)
}

/// The identity step of `kleisli`: no effects, the value unchanged.
pub fn identity<A>() -> impl FnOnce(A) -> M<A> {
    M::pure
}

/// The meaning of a program's events: one effectful step per event.
pub trait Semantics {
    type State;
    type Event;
    /// The state after `event` at `row`, with the effects of getting there, in order.
    fn step(&self, row: RowRef, state: Self::State, event: Self::Event) -> M<Self::State>;
}

/// `state = fold(step, initial, events)`, as one effectful value: the trace is every event's, in event order.
pub fn interpret<S: Semantics>(
    semantics: &S,
    row: RowRef,
    initial: S::State,
    events: impl IntoIterator<Item = S::Event>,
) -> M<S::State> {
    events.into_iter().fold(M::pure(initial), |acc, event| {
        acc.bind(|state| semantics.step(row, state, event))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Effects;

    /// Writes the heap on `Write`, reads it on `Read`, and counts nothing: its state is the last event's index.
    struct Heap;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Event {
        Write,
        Read,
    }

    impl Semantics for Heap {
        type State = u64;
        type Event = Event;
        fn step(&self, _: RowRef, state: u64, event: Event) -> M<u64> {
            let effects = match event {
                Event::Write => Effects::WRITES_HEAP,
                Event::Read => Effects::READS_HEAP,
            };
            M::emit(Step::Atom(effects), state + 1)
        }
    }

    const ROW: RowRef = RowRef::new(1, 0);

    fn step_with(event: Event) -> impl FnOnce(u64) -> M<u64> {
        move |state| Heap.step(ROW, state, event)
    }

    #[test]
    fn interpret_is_a_fold_whose_trace_is_in_event_order() {
        let folded = interpret(&Heap, ROW, 0, [Event::Write, Event::Read, Event::Write]);
        assert_eq!(*folded.value(), 3);
        assert_eq!(
            folded.trace().steps(),
            &[
                Step::Atom(Effects::WRITES_HEAP),
                Step::Atom(Effects::READS_HEAP),
                Step::Atom(Effects::WRITES_HEAP),
            ]
        );
    }

    #[test]
    fn kleisli_of_two_steps_concatenates_their_traces_in_order() {
        let both = kleisli(step_with(Event::Write), step_with(Event::Read));
        let (state, trace) = both(0).into_parts();
        assert_eq!(state, 2);
        assert_eq!(
            trace.steps(),
            &[
                Step::Atom(Effects::WRITES_HEAP),
                Step::Atom(Effects::READS_HEAP)
            ]
        );
    }

    #[test]
    fn kleisli_is_associative_and_the_identity_step_is_its_unit() {
        let left = kleisli(
            kleisli(step_with(Event::Write), step_with(Event::Read)),
            step_with(Event::Write),
        );
        let right = kleisli(
            step_with(Event::Write),
            kleisli(step_with(Event::Read), step_with(Event::Write)),
        );
        assert_eq!(left(0), right(0));
        let with_identity = kleisli(identity(), kleisli(step_with(Event::Read), identity()));
        assert_eq!(with_identity(0), step_with(Event::Read)(0));
        let unit_left = kleisli(identity::<u64>(), step_with(Event::Read));
        assert_eq!(unit_left(0), step_with(Event::Read)(0));
    }

    #[test]
    fn pure_has_the_empty_trace() {
        let (value, trace) = M::pure(7).into_parts();
        assert_eq!(value, 7);
        assert_eq!(trace, Trace::pure());
    }
}
