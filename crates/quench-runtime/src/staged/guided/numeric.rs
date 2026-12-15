//! `NumericStage` of the product: each Number primitive runs on both halves, and a guard the abstract
//! half decides takes the same shape as the product's `guard`.

use super::{Guided, GuidedCond, GuidedWord};
use crate::staged::abstract_word::AbstractCond;
use crate::staged::math::FloatUnary;
use crate::staged::{Domain, NumericStage};
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

impl<S: NumericStage> NumericStage for Guided<S> {
    const ORDERED_FIRST: bool = S::ORDERED_FIRST;

    /// The inner stage's absent-capable rule on the inner halves of the words (`PairFact::Absent`); the product's
    /// condition pairs the inner one with the unknown abstract condition.
    fn absent_equal_words(
        &mut self,
        words: [GuidedWord<S>; 2],
        maybe: bool,
        strict: bool,
    ) -> Option<GuidedCond<S>> {
        let words = words.map(|(word, _)| word);
        let cond = self.inner().absent_equal_words(words, maybe, strict)?;
        Some((cond, AbstractCond::Unknown))
    }

    /// The inner stage's absent-sentinel rule on the inner halves of the words.
    fn absent_sentinel_words(
        &mut self,
        number: GuidedWord<S>,
        maybe: bool,
        missing: GuidedWord<S>,
        strict: bool,
    ) -> Option<GuidedCond<S>> {
        let (number, missing) = (number.0, missing.0);
        let cond = self.inner().absent_sentinel_words(number, maybe, missing, strict)?;
        Some((cond, AbstractCond::Unknown))
    }

    fn relation(
        &mut self,
        relation: NumberRelation,
        domain: Domain,
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Cond {
        paired!(
            self,
            relation,
            (relation, domain, left.0, right.0),
            (relation, domain, left.1, right.1)
        )
    }
    fn float_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Word {
        paired!(
            self,
            float_arithmetic,
            (operation, left.0, right.0),
            (operation, left.1, right.1)
        )
    }
    fn float_negate(&mut self, value: Self::Word) -> Self::Word {
        paired!(self, float_negate, value)
    }
    fn float_eq(&mut self, left: Self::Word, right: Self::Word) -> Self::Cond {
        paired!(self, float_eq, left, right)
    }
    fn int_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: Self::Word,
        right: Self::Word,
    ) -> (Self::Word, Self::Cond) {
        let (word, cond) = self.inner().int_arithmetic(operation, left.0, right.0);
        let (word_abstract, cond_abstract) =
            self.abstract_op(|f| f.int_arithmetic(operation, left.1, right.1));
        ((word, word_abstract), (cond, cond_abstract))
    }
    fn int_wrapping(
        &mut self,
        operation: NumberArithmetic,
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Word {
        paired!(
            self,
            int_wrapping,
            (operation, left.0, right.0),
            (operation, left.1, right.1)
        )
    }
    fn float_remainder(&mut self, left: Self::Word, right: Self::Word) -> Self::Word {
        paired!(self, float_remainder, left, right)
    }
    fn integral_remainder(
        &mut self,
        left: Self::Word,
        right: Self::Word,
    ) -> (Self::Word, Self::Cond) {
        let (word, cond) = self.inner().integral_remainder(left.0, right.0);
        let (word_abstract, cond_abstract) =
            self.abstract_op(|f| f.integral_remainder(left.1, right.1));
        ((word, word_abstract), (cond, cond_abstract))
    }
    fn int_remainder(&mut self, left: Self::Word, right: Self::Word) -> Self::Word {
        paired!(self, int_remainder, left, right)
    }
    fn float_unary(&mut self, operation: FloatUnary, value: Self::Word) -> Self::Word {
        paired!(
            self,
            float_unary,
            (operation, value.0),
            (operation, value.1)
        )
    }
    fn float_primitive(&mut self, operation: FloatUnary, value: Self::Word) -> Self::Word {
        paired!(
            self,
            float_primitive,
            (operation, value.0),
            (operation, value.1)
        )
    }
    fn float_extreme(&mut self, maximum: bool, left: Self::Word, right: Self::Word) -> Self::Word {
        paired!(
            self,
            float_extreme,
            (maximum, left.0, right.0),
            (maximum, left.1, right.1)
        )
    }
    fn int_multiply(&mut self, left: Self::Word, right: Self::Word) -> Self::Word {
        paired!(self, int_multiply, left, right)
    }
    fn int_leading_zeros(&mut self, value: Self::Word) -> Self::Word {
        paired!(self, int_leading_zeros, value)
    }
    fn i32_constant(&mut self, value: i32) -> Self::Word {
        paired!(self, i32_constant, (value), (value))
    }
    fn f64_constant(&mut self, value: f64) -> Self::Word {
        paired!(self, f64_constant, (value), (value))
    }
    fn narrow(&mut self, value: Self::Word) -> Self::Word {
        paired!(self, narrow, value)
    }
    fn i32_to_f64(&mut self, value: Self::Word) -> Self::Word {
        paired!(self, i32_to_f64, value)
    }
    fn u32_to_f64(&mut self, value: Self::Word) -> Self::Word {
        paired!(self, u32_to_f64, value)
    }
    /// Leaves where either half leaves: the inner stage's miss guard, and the abstract half's own
    /// decision that the number leaves on every run.
    fn to_int32(&mut self, number: Self::Word, miss: Self::Miss) -> Option<Self::Word> {
        let word = self.inner().to_int32(number.0, miss)?;
        let word_abstract = self.abstract_op(|f| f.to_int32(number.1, ()))?;
        Some((word, word_abstract))
    }
    fn int_bitwise(
        &mut self,
        operation: NumberBitwise,
        left: Self::Word,
        right: Self::Word,
    ) -> Self::Word {
        paired!(
            self,
            int_bitwise,
            (operation, left.0, right.0),
            (operation, left.1, right.1)
        )
    }
    fn i32_is_zero(&mut self, value: Self::Word) -> Self::Cond {
        paired!(self, i32_is_zero, value)
    }
    fn i32_is_negative(&mut self, value: Self::Word) -> Self::Cond {
        paired!(self, i32_is_negative, value)
    }
    fn both(&mut self, a: Self::Cond, b: Self::Cond) -> Self::Cond {
        paired!(self, both, a, b)
    }
    fn either(&mut self, a: Self::Cond, b: Self::Cond) -> Self::Cond {
        paired!(self, either, a, b)
    }
    fn cond_word(&mut self, cond: Self::Cond) -> Self::Word {
        paired!(self, cond_word, cond)
    }
    /// The guard of `guard`, for the condition's false edge: nothing where the abstract half proves
    /// the condition false, the inner guard where it is undecided, and the inner guard and no way
    /// past it where the abstract half proves it true.
    fn guard_false(&mut self, cond: Self::Cond, miss: Self::Miss) -> Option<()> {
        match cond.1 {
            AbstractCond::False => Some(()),
            AbstractCond::Unknown => self.inner().guard_false(cond.0, miss),
            AbstractCond::True => {
                self.inner().guard_false(cond.0, miss)?;
                None
            }
        }
    }
}
