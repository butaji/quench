//! Register effects on a control edge. All fallible reads finish before
//! construction. A row owns the writes until its one projection consumes it.
use super::{Frame, Register, Stage, Step};
use core::marker::PhantomData;

/// A row's effects as data: a write, or two effects in sequence (the free monoid over writes). Each projection
/// runs the composed value through `run`, which inlines into the row's code, so no effect is a call.
pub(crate) trait Effects<S: Stage, F: Frame<S>> {
    fn run(self, stage: &mut S, frame: &mut F);
}

/// Defines `register` with `word`, carrying `fact`.
pub(crate) struct Write<W, A> {
    register: Register,
    word: W,
    fact: A,
}

impl<S: Stage, F: Frame<S>> Effects<S, F> for Write<S::Word, F::Fact> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn run(self, stage: &mut S, frame: &mut F) {
        frame.write(stage, self.register, self.word, self.fact);
    }
}

/// The first effect, then the second.
pub(crate) struct Seq<A, B>(A, B);

impl<S: Stage, F: Frame<S>, A: Effects<S, F>, B: Effects<S, F>> Effects<S, F> for Seq<A, B> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn run(self, stage: &mut S, frame: &mut F) {
        self.0.run(stage, frame);
        self.1.run(stage, frame);
    }
}

/// The stage and frame are fixed by projection. E is the concrete effect
/// (including its captured words), with no dynamic dispatch or effect list.
#[must_use]
pub(crate) struct Row<S: Stage, F: Frame<S>, E> {
    effects: E,
    projection: PhantomData<fn(&mut S, &mut F)>,
}

impl<S: Stage, F: Frame<S>> Row<S, F, ()> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn write(
        register: Register,
        word: S::Word,
        fact: F::Fact,
    ) -> Row<S, F, Write<S::Word, F::Fact>> {
        Row {
            effects: Write { register, word, fact },
            projection: PhantomData,
        }
    }
}

impl<S: Stage, F: Frame<S>, E: Effects<S, F>> Row<S, F, E> {
    /// Sequence in source order, including when destinations alias.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn seq<G: Effects<S, F>>(self, next: Row<S, F, G>) -> Row<S, F, Seq<E, G>> {
        Row {
            effects: Seq(self.effects, next.effects),
            projection: PhantomData,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn commit(self, stage: &mut S, frame: &mut F) {
        self.effects.run(stage, frame);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn branch(
        self,
        stage: &mut S,
        frame: &mut F,
        condition: S::Cond,
    ) -> Step<S::Word, F::Control> {
        self.commit(stage, frame);
        Step::Control(frame.branch(stage, condition))
    }
}
