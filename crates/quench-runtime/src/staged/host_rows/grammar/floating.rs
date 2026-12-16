//! A validated fractional token. Its radix point moves in digit space
//! before any arithmetic, so large cancelling exponents stay exact.
use super::{Stage, TRAILING};
use crate::staged::{region::Region, value_encoding::ValueLayout};
mod binary;

const SPAN_WORDS: usize = super::SCAN_WORDS + 6;
const EXP_LIMIT: u64 = 1 << 40;
const HEX_BITS: u64 = super::integer::HEX_RADIX.ilog2() as u64;
const HEX_SHIFT: u32 = HEX_BITS.ilog2();
use crate::staged::host_rows::SIGN;

#[derive(Debug)]
pub(super) struct Scale {
    pub prefix: u64,
    pub exponent: [u64; 3],
}

pub(super) struct Token<W> {
    pub bytes: W,
    pub length: W,
    pub negative: W,
}

struct Span<W> {
    bytes: W,
    first: W,
    last: W,
    point: W,
    hex: W,
    power: W,
    remainder: W,
}

impl<W: Copy> Token<W> {
    pub(super) fn from_record<S: Stage<Word = W>>(
        s: &mut S,
        text: W,
        length: W,
        negative: W,
    ) -> Self {
        let bytes = s.add_imm(text, ValueLayout::STRING_LENGTH_BYTES as u64);
        Self {
            bytes,
            length,
            negative,
        }
    }

    pub(super) fn bits<S: crate::staged::NumericStage<Word = W>>(
        self,
        s: &mut S,
        grammar: &super::NumberGrammar,
    ) -> W {
        let scale = &grammar.scale;
        let words = grammar.syntax.consume_bytes::<_, SPAN_WORDS>(
            s,
            self.bytes,
            self.length,
            |s, state, byte, words| scale.observe(s, state, byte, words),
        );
        let [_, _, first, last, point, hex, power, minus] = words;
        let power = super::integer::signed(s, power, minus);
        let end = s.add_imm(self.length, 1u64);
        let open = s.eq_imm(point, 0u64);
        let point = s.select(open, end, point);
        let span = Span::new(s, self.bytes, first, last, point, hex, power);
        let sign = s.mul_imm(self.negative, SIGN);
        let nonzero = s.ne_imm(first, 0u64);
        let bits = s.choose(nonzero, |s| span.magnitude(s), |s| s.constant(0));
        s.or(sign, bits)
    }
}

impl Scale {
    // Positions are one-based. A zero position means no such byte.
    fn observe<S: Stage>(
        &self,
        s: &mut S,
        state: S::Word,
        byte: S::Word,
        words: &mut [S::Word; SPAN_WORDS],
    ) {
        let [index, _, first, last, point, hex, power, minus] = words;
        let position = s.add_imm(*index, 1u64);
        let one = s.constant(1);
        let prefix = s.eq_imm(state, self.prefix);
        *hex = s.select(prefix, one, *hex);
        let [marker, sign, digit] = self.exponent;
        let exp = s.eq_imm(state, marker);
        let dot = s.eq_imm(byte, u64::from(b'.'));
        let space = s.eq_imm(state, TRAILING);
        let stop = s.any(exp, dot);
        let stop = s.any(stop, space);
        let open = s.eq_imm(*point, 0u64);
        let boundary = s.all(open, stop);
        *point = s.select(boundary, position, *point);
        let signed = s.eq_imm(state, sign);
        let negative = s.eq_imm(byte, u64::from(b'-'));
        let negate = s.all(signed, negative);
        *minus = s.select(negate, one, *minus);
        let exponent = s.eq_imm(state, digit);
        advance_power(s, exponent, byte, power);
        let letter = s.ugt_imm(byte, u64::from(b'0'));
        let ignored = s.any(exp, exponent);
        let ignored = s.any(ignored, prefix);
        let accepted = s.not(ignored);
        let significant = s.all(letter, accepted);
        let leading = s.eq_imm(*first, 0u64);
        let start = s.all(significant, leading);
        *first = s.select(start, position, *first);
        *last = s.select(significant, position, *last);
    }
}

fn advance_power<S: Stage>(s: &mut S, exponent: S::Cond, byte: S::Word, power: &mut S::Word) {
    // Even the longest string's point cannot cancel a larger exponent.
    let saturated = s.ugt_imm(*power, EXP_LIMIT);
    let within = s.not(saturated);
    let advance = s.all(exponent, within);
    let next = s.mul_imm(*power, super::integer::DECIMAL_RADIX);
    let digit = s.add_imm(byte, u64::from(b'0').wrapping_neg());
    let next = s.add(next, digit);
    *power = s.select(advance, next, *power);
}

impl<W: Copy> Span<W> {
    fn new<S: Stage<Word = W>>(
        s: &mut S,
        bytes: W,
        first: W,
        last: W,
        point: W,
        hex: W,
        power: W,
    ) -> Self {
        // Split a binary exponent into whole hex digits and 0..3 bits.
        let radix = s.ne_imm(hex, 0u64);
        let biased = s.add_imm(power, SIGN);
        let digits = s.shr_imm(biased, u64::from(HEX_SHIFT));
        let digits = s.add_imm(digits, (SIGN >> HEX_SHIFT).wrapping_neg());
        let shift = s.select(radix, digits, power);
        let low = s.and_imm(power, HEX_BITS - 1);
        let zero = s.constant(0);
        let remainder = s.select(radix, low, zero);
        let after = s.ult(point, first);
        let offset = s.sub(point, first);
        let adjusted = s.add_imm(offset, 1u64);
        let before = s.select(after, adjusted, offset);
        let power = s.add(before, shift);
        Self {
            bytes,
            first,
            last,
            point,
            hex,
            power,
            remainder,
        }
    }

    fn digit<S: Stage<Word = W>>(&self, s: &mut S, index: W) -> W {
        let pos = s.add(self.first, index);
        let left = s.ult(pos, self.point);
        let right = s.ult(self.point, self.first);
        let same_side = s.any(left, right);
        let skipped = s.add_imm(pos, 1u64);
        let pos = s.select(same_side, pos, skipped);
        let relative = s.sub(pos, self.first);
        let width = s.sub(self.last, self.first);
        let outside = s.ult(width, relative);
        let inside = s.not(outside);
        s.choose(
            inside,
            |s| {
                let at = s.add(self.bytes, pos);
                let byte = s.load_u8(Region::HeapMeta.readonly(), at, -1);
                super::integer::nibble(s, byte)
            },
            |s| s.constant(0),
        )
    }
}
