//! A closed text word is either an address or an absence sentinel.
//! The address names the bytes, and does not identify their value.

use quench_edge::Held;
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
            return Some(number_is_absent(stage, (number, rep), missing, strict));
        }
        let words = pair.map(|(word, _)| word);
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

/// Whether an absent-capable Number (an int32-or-absent word, a Number-or-undefined binary64) is the absent value
/// whose word is `missing`: strictly, the same encoding of it, loosely, any absent value (no Number).
fn number_is_absent(stage: &mut Emit<'_, '_>, (number, rep): (ir::Value, Rep), missing: ir::Value, strict: bool) -> ir::Value {
    let maybe = rep == Rep::MaybeNumber;
    if !strict {
        let present = match maybe {
            true => closed_code::maybe_present(stage.builder, number),
            false => closed_code::optional_present(stage.builder, number),
        };
        return stage.not(present);
    }
    if !maybe {
        let expected = closed_code::optional_of_absent(stage.builder, missing);
        return stage.eq(number, expected);
    }
    let expected = closed_code::maybe_of_absent(stage.builder, missing);
    let bits = [number, expected].map(|number| closed_code::number_bits(stage.builder, number));
    stage.eq(bits[0], bits[1])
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
