//! Register effects on a control edge. All fallible reads finish before
//! construction. A row owns the writes until its one projection consumes it.
use super::{Frame, Register, Stage, Step};
use core::marker::PhantomData;

/// The stage and frame are fixed by projection. E is the concrete effect
/// (including its captured words), with no dynamic dispatch or effect list.
#[must_use]
pub(crate) struct Row<S: Stage, F: Frame<S>, E> {
    effects: E,
    projection: PhantomData<fn(&mut S, &mut F)>,
}

impl<S: Stage, F: Frame<S>> Row<S, F, ()> {
    #[inline(always)]
    pub(crate) fn write(
        register: Register,
        word: S::Word,
        fact: F::Fact,
    ) -> Row<S, F, impl FnOnce(&mut S, &mut F)> {
        Row {
            effects: move |stage: &mut S, frame: &mut F| frame.write(stage, register, word, fact),
            projection: PhantomData,
        }
    }
}

impl<S: Stage, F: Frame<S>, E: FnOnce(&mut S, &mut F)> Row<S, F, E> {
    /// Sequence in source order, including when destinations alias.
    #[inline(always)]
    pub(crate) fn seq<G: FnOnce(&mut S, &mut F)>(
        self,
        next: Row<S, F, G>,
    ) -> Row<S, F, impl FnOnce(&mut S, &mut F)> {
        Row {
            effects: move |stage: &mut S, frame: &mut F| {
                (self.effects)(stage, frame);
                (next.effects)(stage, frame);
            },
            projection: PhantomData,
        }
    }

    #[inline(always)]
    pub(crate) fn commit(self, stage: &mut S, frame: &mut F) {
        (self.effects)(stage, frame);
    }

    #[inline(always)]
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
