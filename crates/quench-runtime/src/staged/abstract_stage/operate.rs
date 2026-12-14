//! `Machine` of the abstract stage: the integer and conversion operators it tracks as facts. A
//! 64-bit operator the stage has no rule for answers `TOP`, so `Stage`'s defaults route through here.

use super::{Abstract, numeric};
use super::{AbstractValue, Points};
use crate::staged::abstract_word::AbstractWord;
use crate::staged::machine::Machine;
use crate::staged::wasm::Width;
use crate::typed_ir::{IntRange, Reals};
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;

impl Abstract {
    /// The word and points of a binary operator, each computed by its own rule.
    fn word_op(
        &mut self,
        a: AbstractValue,
        b: AbstractValue,
        op: impl Fn(AbstractWord, AbstractWord) -> AbstractWord,
        points: impl Fn(Points, Points, AbstractWord, AbstractWord) -> Points,
    ) -> AbstractValue {
        AbstractValue {
            word: op(a.word, b.word),
            points: points(a.points, b.points, a.word, b.word),
            reals: Reals::ANY,
            ints: IntRange::FULL,
        }
    }
}

impl Machine for Abstract {
    type Word = AbstractValue;

    /// The 64-bit operators with a fact rule; an operator or width without one answers `TOP`.
    fn operate(
        &mut self,
        operator: IntegerBinary,
        width: Width,
        a: AbstractValue,
        b: AbstractValue,
    ) -> AbstractValue {
        match (width, operator) {
            (Width::I64, IntegerBinary::Add) => self.word_op(a, b, |x, y| x + y, Points::add),
            (Width::I64, IntegerBinary::Subtract) => {
                self.word_op(a, b, |x, y| x - y, |a, _, _, b| a.offset_by(b, -1))
            }
            (Width::I64, IntegerBinary::Or) => self.word_op(a, b, AbstractWord::or, Points::retag),
            (Width::I64, IntegerBinary::And) => self.word_op(a, b, AbstractWord::and, Points::untag),
            (Width::I64, IntegerBinary::ShiftRightUnsigned) => {
                self.word_op(a, b, |x, y| x >> y, |_, _, _, _| Points::NONE)
            }
            _ => AbstractValue::TOP,
        }
    }

    /// The float conversions the stage tracks by their constant bits; any other answers `TOP`.
    fn convert(&mut self, operator: ScalarConversionOperator, value: AbstractValue) -> AbstractValue {
        match operator {
            ScalarConversionOperator::PromoteF32 => numeric::float_unary_word(value, |bits| {
                f64::from(f32::from_bits(bits as u32)).to_bits()
            }),
            ScalarConversionOperator::DemoteF64 => numeric::float_unary_word(value, |bits| {
                u64::from((f64::from_bits(bits) as f32).to_bits())
            }),
            _ => AbstractValue::TOP,
        }
    }
}
