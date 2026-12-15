//! The product's control: where the abstract half decides a condition, the inner stage takes the
//! decided arm alone (a guard that holds emits nothing); where it does not, the inner stage's own
//! control runs each arm on the product and the abstract half joins their words.

use super::{Guided, GuidedWord};
use crate::staged::Stage;
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;
use crate::staged::stage::choose_decided;
use std::cell::Cell;

impl<S: Stage> Guided<S> {
    /// `choose` of the product.
    pub(super) fn choose_of(
        &mut self,
        (cond, decided): (S::Cond, AbstractCond),
        then: impl FnOnce(&mut Self) -> GuidedWord<S>,
        otherwise: impl FnOnce(&mut Self) -> GuidedWord<S>,
    ) -> GuidedWord<S> {
        choose_decided(
            self,
            decided.known(),
            then,
            otherwise,
            |this, then, otherwise| {
                let (facts, inner) = this.halves();
                let arms = [
                    Cell::new(AbstractValue::BOTTOM),
                    Cell::new(AbstractValue::BOTTOM),
                ];
                let word = inner.choose(
                    cond,
                    |inner| {
                        let (word, value) = Self::arm(inner, facts, then);
                        arms[0].set(value);
                        word
                    },
                    |inner| {
                        let (word, value) = Self::arm(inner, facts, otherwise);
                        arms[1].set(value);
                        word
                    },
                );
                let joined = this.abstract_op(|stage| stage.join(arms[0].get(), arms[1].get()));
                (word, joined)
            },
        )
    }

    /// `effect_if` of the product: the decided arm alone, else the inner stage's layout of both.
    pub(super) fn effect_if_of(
        &mut self,
        (cond, decided): (S::Cond, AbstractCond),
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        match decided.known() {
            Some(true) => return then(self),
            Some(false) => return cold(self),
            None => {}
        }
        let (facts, inner) = self.halves();
        inner.effect_if(
            cond,
            |inner| Self::arm(inner, facts, then),
            |inner| Self::arm(inner, facts, cold),
        );
    }

    /// `effect_if_both` of the product: the second condition is computed past a first the
    /// abstract half proves, and the pair the inner stage cannot fold keeps its one cold block.
    pub(super) fn effect_if_both_of(
        &mut self,
        first: (S::Cond, AbstractCond),
        second: impl FnOnce(&mut Self) -> (S::Cond, AbstractCond),
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        match first.1.known() {
            Some(false) => return cold(self),
            Some(true) => {
                let second = second(self);
                return self.effect_if_of(second, then, cold);
            }
            None => {}
        }
        let (facts, inner) = self.halves();
        inner.effect_if_both(
            first.0,
            |inner| Self::arm(inner, facts, second).0,
            |inner| Self::arm(inner, facts, then),
            |inner| Self::arm(inner, facts, cold),
        );
    }

    /// `guard` of the product: nothing where the abstract half proves the condition holds; the
    /// inner guard where it does not decide it; and where it proves the condition fails, the
    /// inner guard and no way past it.
    pub(super) fn guard_of(
        &mut self,
        (cond, decided): (S::Cond, AbstractCond),
        miss: S::Miss,
    ) -> Option<()> {
        match decided {
            AbstractCond::True => Some(()),
            AbstractCond::Unknown => self.inner().guard(cond, miss),
            AbstractCond::False => {
                self.inner().guard(cond, miss)?;
                None
            }
        }
    }

    /// `loop_words` of the product: the inner stage's loop, each body run on the product; the
    /// abstract half of the loop-carried words is every word of theirs, which every iteration's
    /// state lies in.
    pub(super) fn loop_words_of<const N: usize>(
        &mut self,
        init: [GuidedWord<S>; N],
        mut body: impl FnMut(
            &mut Self,
            [GuidedWord<S>; N],
        ) -> ((S::Cond, AbstractCond), [GuidedWord<S>; N]),
    ) -> [GuidedWord<S>; N] {
        let (facts, inner) = self.halves();
        let words = inner.loop_words(init.map(|word| word.0), |inner, state| {
            let state = state.map(|word| (word, AbstractValue::TOP));
            let ((cond, _), next) = Self::arm(inner, facts, |guided| body(guided, state));
            (cond, next.map(|word| word.0))
        });
        words.map(|word| (word, AbstractValue::TOP))
    }
}
