//! A closed text word is either an address or an absence sentinel.
//! The address names the bytes, and does not identify their value.
//! The word rules (identity, absence, truthiness) are the shared `staged::closed_words` rules.

use super::frame::ClosedFrame;
use super::*;

pub use staged::proofs::text_word;

impl<H: Homes> ClosedFrame<'_, '_, H> {
    fn word_type(&self, operand: Operand) -> Option<Type> {
        if let Some(register) = operand.register_index() {
            return self.homes.proven_type(register);
        }
        let index = usize::from(operand.constant_index()?);
        Some(staged::proofs::constant_word((self.context.constant_at?)(index)?).1)
    }

    pub(super) fn pointer_pair(&self, operands: [Operand; 2], reps: [Rep; 2]) -> bool {
        let missing = |operand| self.word_type(operand).is_some_and(|ty| ty != Type::NEVER && ty.is_subtype(Type::NULLISH));
        match reps {
            [Rep::Optional | Rep::MaybeNumber, Rep::Word] => missing(operands[1]),
            [Rep::Word, Rep::Optional | Rep::MaybeNumber] => missing(operands[0]),
            [Rep::Word, Rep::Word] => {
                operands.into_iter().any(missing)
                    || operands.into_iter().all(|op| self.word_type(op).is_some_and(text_word))
            }
            _ => false,
        }
    }

    pub(super) fn compare_pointer(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
        strict: bool,
    ) -> Option<ir::Value> {
        let [left, right] = operands;
        let pair = [self.operand(stage, left)?, self.operand(stage, right)?];
        // The pointer-pair proof allows a numeric word only opposite a
        // nullish operand. Its sentinel is encoded in the numeric domain.
        if let [(number, rep @ (Rep::Optional | Rep::MaybeNumber)), (missing, Rep::Word)]
            | [(missing, Rep::Word), (number, rep @ (Rep::Optional | Rep::MaybeNumber))] = pair
        {
            let maybe = rep == Rep::MaybeNumber;
            return Some(staged::closed_words::number_is_absent(stage, (number, maybe), missing, strict));
        }
        let words = pair.map(|(word, _)| word);
        let nullish = operands.iter().any(|&op| self.word_type(op).is_some_and(|ty| ty.is_subtype(Type::NULLISH)));
        let homes = &self.homes;
        staged::closed_words::pointer_equal(stage, words, (nullish, strict), |s, words| {
            homes.text_contents_equal(s.builder, words)
        })
    }
}

/// The absent-capable Number words of a specializer: the builder's `closed_code` primitives over its words.
impl staged::closed_words::AbsentNumbers for Emit<'_, '_> {
    fn optional_present(&mut self, word: ir::Value) -> ir::Value {
        closed_code::optional_present(self.builder, word)
    }

    fn maybe_present(&mut self, number: ir::Value) -> ir::Value {
        closed_code::maybe_present(self.builder, number)
    }

    fn optional_of_absent(&mut self, word: ir::Value) -> ir::Value {
        closed_code::optional_of_absent(self.builder, word)
    }

    fn maybe_of_absent(&mut self, word: ir::Value) -> ir::Value {
        closed_code::maybe_of_absent(self.builder, word)
    }

    fn number_bits(&mut self, number: ir::Value) -> ir::Value {
        closed_code::number_bits(self.builder, number)
    }
}
