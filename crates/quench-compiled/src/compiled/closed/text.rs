//! A closed text word is either an address or an absence sentinel.
//! The address names the bytes, and does not identify their value.

use super::frame::ClosedFrame;
use super::*;

pub use staged::abstract_frame::text_word;

impl<H: Homes> ClosedFrame<'_, H> {
    fn word_type(&self, operand: Operand) -> Option<Type> {
        if let Some(register) = operand.register_index() {
            return self.homes.proven_type(register);
        }
        let index = usize::from(operand.constant_index()?);
        Some(staged::abstract_frame::constant_word((self.context.constant_at?)(index)?).1)
    }

    pub(super) fn pointer_pair(&self, operands: [Operand; 2]) -> bool {
        let types = operands.map(|operand| self.word_type(operand));
        types
            .iter()
            .any(|ty| ty.is_some_and(|ty| ty != Type::NEVER && ty.is_subtype(Type::NULLISH)))
            || types.iter().all(|ty| ty.is_some_and(text_word))
    }

    pub(super) fn compare_pointer(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operands: [Operand; 2],
        strict: bool,
    ) -> Option<ir::Value> {
        let [left, right] = operands;
        let words = [self.operand(stage, left)?.0, self.operand(stage, right)?.0];
        let mut equal = stage.eq(words[0], words[1]);
        if !strict {
            let [a, b] = words.map(|word| absent(stage, word));
            let both = stage.all(a, b);
            equal = stage.any(equal, both);
        }
        if operands.iter().any(|&op| {
            self.word_type(op)
                .is_some_and(|ty| ty.is_subtype(Type::NULLISH))
        }) {
            return Some(equal);
        }
        let contents = self.homes.text_contents_equal(stage.builder, words)?;
        Some(stage.any(equal, contents))
    }
}

fn absent(stage: &mut Emit<'_, '_>, word: ir::Value) -> ir::Value {
    let normalized = closed_code::absent_as_null(stage.builder, word);
    stage.eq_imm(normalized, 0u64)
}

/// Only a coercive text test reads the length. Neither absent word may be dereferenced.
pub(super) fn word_truth(
    stage: &mut Emit<'_, '_>,
    word: ir::Value,
    check_length: bool,
) -> ir::Value {
    let missing = absent(stage, word);
    if !check_length {
        return stage.not(missing);
    }
    let length = stage.choose(
        missing,
        |s| s.constant(0),
        |s| {
            staged::sealed::read(
                s,
                word,
                staged::sealed::Place::word(0, staged::sealed::Held::Word),
            )
        },
    );
    stage.ne_imm(length, 0u64)
}
