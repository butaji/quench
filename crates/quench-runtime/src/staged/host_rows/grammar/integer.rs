//! Integer payload for a validated numeral. The grammar decides which
//! bytes are digits. Decimal overflow requires the original floating
//! conversion, while hexadecimal accumulation is modulo 2^64.
use super::super::ParsedNumber;
use super::floating::{Scale, Token};
use super::{Concrete, Grammar, Stage, TRAILING};
use crate::staged::{NumericStage, Row};

// Magnitude, sign and the sticky floating-conversion flag.
const DIGIT_WORDS: usize = 3;
const NUMBER_WORDS: usize = super::SCAN_WORDS + DIGIT_WORDS;
pub(super) const DECIMAL_RADIX: u64 = crate::units::DECIMAL_RADIX as u64;
pub(super) const HEX_RADIX: u64 = crate::units::HEXADECIMAL_RADIX as u64;

#[derive(Debug)]
pub struct NumberGrammar {
    pub syntax: Grammar,
    digits: Digits,
    pub(super) scale: Scale,
}

#[derive(Debug)]
struct Digits {
    sign: u64,
    decimal: u64,
    hex: u64,
    integral: u64,
}

impl NumberGrammar {
    /// State numbers refer to the destination of each transition. A radix
    /// prefix retains the magnitude of its leading zero.
    pub const fn new(
        syntax: Grammar,
        sign: u64,
        decimal: [u64; 2],
        prefix: u64,
        hex: u64,
        exponent: [u64; 3],
    ) -> Self {
        let [zero, integer] = decimal;
        assert!(sign < TRAILING && zero < TRAILING && integer < TRAILING);
        assert!(prefix < TRAILING && hex < TRAILING);
        let decimal = (1 << zero) | (1 << integer);
        let integral = decimal | (1 << sign) | (1 << prefix) | (1 << hex) | 1 | (1 << TRAILING);
        Self {
            syntax,
            scale: Scale { prefix, exponent },
            digits: Digits {
                sign,
                decimal,
                hex,
                integral,
            },
        }
    }

    /// A rejected token has no result. A valid non-integer retains its
    /// entire spelling for correct rounding, including decimal overflow.
    pub fn scan_integer<'a>(
        &self,
        bytes: &'a [u8],
        delimiter: Option<&[u8]>,
    ) -> Option<(&'a [u8], Option<i64>)> {
        let mut s = Concrete::new();
        let mut carry = [0; DIGIT_WORDS];
        let token = self.syntax.scan_with(bytes, delimiter, |state, byte| {
            carry = self
                .digits
                .run(&mut s, (state, u64::from(byte), carry), &mut ());
        })?;
        let [magnitude, negative, float] = carry;
        let value = signed(&mut s, magnitude, negative);
        Some((token, (float == 0).then_some(value as i64)))
    }

    /// Only a validated token can enter the floating conversion.
    pub fn scan_number(
        &self,
        bytes: &[u8],
        delimiter: Option<&[u8]>,
    ) -> Option<(ParsedNumber, usize)> {
        let (raw, integer) = self.scan_integer(bytes, delimiter)?;
        let value = match integer {
            Some(n) => ParsedNumber::Int(n),
            None => {
                let token = Token {
                    bytes: raw.as_ptr() as u64,
                    length: raw.len() as u64,
                    negative: u64::from(raw.first() == Some(&b'-')),
                };
                let bits = token.bits(&mut Concrete::new(), self);
                ParsedNumber::Float(f64::from_bits(bits))
            }
        };
        Some((value, raw.len()))
    }

    /// Deliver a binary64 bit pattern only to a consumer that needs it.
    pub fn with_number<S: NumericStage>(
        &self,
        s: &mut S,
        text: S::Word,
        absent: S::Word,
        floating: impl FnOnce(&mut S, S::Word) -> S::Word,
        integer: impl FnOnce(&mut S, S::Word) -> S::Word,
    ) -> S::Word {
        self.fold(
            s,
            text,
            |_| absent,
            |s, token| {
                let bits = token.bits(s, self);
                floating(s, bits)
            },
            integer,
        )
    }

    /// Eliminate the three cases at the use site. No integer sentinel
    /// can distinguish all 2^64 integers from absence and a float.
    pub fn with_integer<S: Stage>(
        &self,
        s: &mut S,
        text: S::Word,
        absent: S::Word,
        floating: impl FnOnce(&mut S) -> S::Word,
        integer: impl FnOnce(&mut S, S::Word) -> S::Word,
    ) -> S::Word {
        self.fold(s, text, |_| absent, |s, _| floating(s), integer)
    }

    fn payload<S: Stage>(
        &self,
        s: &mut S,
        text: S::Word,
        length: S::Word,
    ) -> [S::Word; NUMBER_WORDS] {
        self.syntax
            .consume::<_, NUMBER_WORDS>(s, text, length, |s, next, byte, words| {
                let [_, _, magnitude, sign, float] = words;
                let carry = [*magnitude, *sign, *float];
                [*magnitude, *sign, *float] = self.digits.run(s, (next, byte, carry), &mut ());
            })
    }

    /// Feed a missing value straight into the consuming row. This also
    /// keeps the default arm lazy when the text is present and valid.
    fn fold<S: Stage>(
        &self,
        s: &mut S,
        text: S::Word,
        absent: impl Fn(&mut S) -> S::Word,
        floating: impl FnOnce(&mut S, Token<S::Word>) -> S::Word,
        integer: impl FnOnce(&mut S, S::Word) -> S::Word,
    ) -> S::Word {
        let length = Grammar::length(s, text);
        let present = s.ne_imm(length, 0u64);
        s.choose(
            present,
            |s| {
                let [_, state, magnitude, negative, float] = self.payload(s, text, length);
                let valid = Grammar::member(s, self.syntax.accepting, state);
                s.choose(
                    valid,
                    |s| {
                        let real = s.ne_imm(float, 0u64);
                        s.choose(
                            real,
                            |s| {
                                let token = Token::from_record(s, text, length, negative);
                                floating(s, token)
                            },
                            |s| {
                                let value = signed(s, magnitude, negative);
                                integer(s, value)
                            },
                        )
                    },
                    &absent,
                )
            },
            &absent,
        )
    }
}

/// A conversion whose absent arm has been discharged at the consumer.
/// It can only deliver a floating numeral or a signed integer.
#[derive(Clone, Copy, Debug)]
pub struct NumberOr {
    grammar: &'static NumberGrammar,
    default: i32,
}

impl NumberOr {
    pub(in crate::staged) fn new(grammar: &'static NumberGrammar, default: i32) -> Self {
        Self { grammar, default }
    }

    /// The integer the absent arm writes.
    pub fn default_value(self) -> i32 {
        self.default
    }

    pub fn fold<S: NumericStage>(
        self,
        s: &mut S,
        text: S::Word,
        floating: impl FnOnce(&mut S, S::Word) -> S::Word,
        integer: impl Fn(&mut S, S::Word) -> S::Word,
    ) -> S::Word {
        self.grammar.fold(
            s,
            text,
            |s| {
                let default = s.constant(i64::from(self.default) as u64);
                integer(s, default)
            },
            |s, token| {
                let bits = token.bits(s, self.grammar);
                floating(s, bits)
            },
            &integer,
        )
    }
}

pub(super) fn signed<S: Stage>(s: &mut S, magnitude: S::Word, negative: S::Word) -> S::Word {
    let minus = s.ne_imm(negative, 0u64);
    let zero = s.constant(0);
    let negated = s.sub(zero, magnitude);
    s.select(minus, negated, magnitude)
}

/// Compare both the prefix and the last digit before a wrapped product
/// could conceal overflow. A minus permits one additional magnitude.
fn decimal_step<S: Stage>(
    s: &mut S,
    magnitude: S::Word,
    digit: S::Word,
    negative: S::Word,
) -> (S::Word, S::Cond) {
    const LAST: u64 = i64::MAX as u64 / DECIMAL_RADIX;
    let beyond = s.ugt_imm(magnitude, LAST);
    let boundary = s.eq_imm(magnitude, LAST);
    let limit = s.add_imm(negative, i64::MAX as u64 % DECIMAL_RADIX);
    let excess = s.ult(limit, digit);
    let final_digit = s.all(boundary, excess);
    let overflow = s.any(beyond, final_digit);
    let scaled = s.mul_imm(magnitude, DECIMAL_RADIX);
    (s.add(scaled, digit), overflow)
}

impl<S: Stage> Row<S> for Digits {
    type Input = (S::Word, S::Word, [S::Word; DIGIT_WORDS]);
    type Output = [S::Word; DIGIT_WORDS];
    type Effects = ();

    #[inline]
    fn run(&self, s: &mut S, input: Self::Input, _: &mut ()) -> Self::Output {
        let (state, byte, [magnitude, negative, float]) = input;
        let one = s.constant(1);
        let sign = s.eq_imm(state, self.sign);
        let minus = s.eq_imm(byte, u64::from(b'-'));
        let negate = s.all(sign, minus);
        let negative = s.select(negate, one, negative);
        let digit = s.add_imm(byte, 0u64.wrapping_sub(u64::from(b'0')));
        let decimal = Grammar::member(s, self.decimal, state);
        let (number, overflow) = decimal_step(s, magnitude, digit, negative);
        let lost = s.all(decimal, overflow);
        let integral = Grammar::member(s, self.integral, state);
        let float = s.select(integral, float, one);
        let float = s.select(lost, one, float);
        let nibble = nibble(s, byte);
        let shifted = s.mul_imm(magnitude, HEX_RADIX);
        let hex = s.add(shifted, nibble);
        let hexadecimal = s.eq_imm(state, self.hex);
        let magnitude = s.select(hexadecimal, hex, magnitude);
        [s.select(decimal, number, magnitude), negative, float]
    }
}

pub(super) fn nibble<S: Stage>(s: &mut S, byte: S::Word) -> S::Word {
    let digit = s.add_imm(byte, 0u64.wrapping_sub(u64::from(b'0')));
    let letter = s.ugt_imm(byte, u64::from(b'9'));
    let low = s.and_imm(byte, HEX_RADIX - 1);
    let alpha = s.add_imm(low, DECIMAL_RADIX - 1);
    s.select(letter, alpha, digit)
}
