//! The number literals of the JSON parser: the grammar they admit, and the values they read.

use super::*;

/// The radix of a JSON number's decimal digits.
const DECIMAL_BASE: u64 = crate::units::DECIMAL_RADIX as u64;

/// Number literals at most this long parse from a stack buffer.
const JSON_INLINE_NUMBER_LENGTH: usize = 64;
/// Digits a number literal without an exponent holds to be valued in place (`short_number`): at
/// most 15 digits keep the mantissa below 10^15, exact in a double.
const JSON_SHORT_NUMBER_DIGITS: usize = 15;
/// The exact powers of ten a short fraction divides its mantissa by, 10^0 through 10^15.
const JSON_SHORT_POWERS_OF_TEN: [f64; JSON_SHORT_NUMBER_DIGITS + 1] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// A number literal's value: an `i32` when it is one, which needs no float conversion.
pub(super) enum JsonNumber {
    Integer(i32),
    Float(f64),
}

impl<'a, 'b, T: JsonUnit, B: JsonBuilder> JsonParser<'a, 'b, T, B> {
    /// A number, whose first unit, a digit or a minus sign, the caller matched. JSON's grammar
    /// admits the literal (no leading zeros, digits after a point and after an exponent mark),
    /// and `number_value` reads its value.
    pub(super) fn number(&mut self) -> Result<JsonNumber, JsonParseError> {
        let start = self.index;
        let negative = self.take_if(b'-');
        let digits = self.index;
        self.integer_part()?;
        let point = self.take_if(b'.');
        if point {
            if self.digit_value().is_none() {
                return Err(self.error(JsonSyntax::UnterminatedFraction));
            }
            self.skip_digits();
        }
        // A literal without an exponent whose digits are few is valued here, in place: no second
        // scan of the literal (`number_value`). `-0` stays a double.
        if !exponent_mark(self.peek())
            && let Some(value) = self.short_number(negative, digits)
        {
            return Ok(value);
        }
        if exponent_mark(self.peek()) {
            self.index += 1;
            self.exponent()?;
        }
        Ok(self.number_value(start))
    }

    /// The value of the unsigned-digit run from `digits` to the current unit, with its sign and
    /// an optional point, when it has at most `JSON_SHORT_NUMBER_DIGITS` digits and no exponent.
    /// Its mantissa is exact in a `u64` and a double; a fraction is one correctly rounded division
    /// by an exact power of ten, the Clinger fast path. `None` otherwise, and for `-0`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn short_number(&self, negative: bool, digits: usize) -> Option<JsonNumber> {
        let literal = &self.units[digits..self.index];
        let point = literal
            .iter()
            .position(|unit| unit.unit() == u16::from(b'.'));
        let (integer, fraction) = match point {
            Some(point) => (&literal[..point], &literal[point + 1..]),
            None => (literal, &literal[literal.len()..]),
        };
        if integer.len() + fraction.len() > JSON_SHORT_NUMBER_DIGITS {
            return None;
        }
        let mantissa = literal
            .iter()
            .filter_map(|unit| decimal_digit(unit.unit()))
            .fold(0_u64, |value, digit| value * DECIMAL_BASE + digit);
        if point.is_none() {
            if negative && mantissa == 0 {
                return None;
            }
            return Some(match i32::try_from(mantissa) {
                Ok(magnitude) => JsonNumber::Integer(if negative { -magnitude } else { magnitude }),
                Err(_) => {
                    let value = mantissa as f64;
                    JsonNumber::Float(if negative { -value } else { value })
                }
            });
        }
        let power = *JSON_SHORT_POWERS_OF_TEN.get(fraction.len())?;
        let value = mantissa as f64 / power;
        Some(JsonNumber::Float(if negative { -value } else { value }))
    }

    /// The integer part of a number from the current unit, which the parse moves past. A
    /// leading zero ends the part, so a digit after it is an error.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn integer_part(&mut self) -> Result<(), JsonParseError> {
        match self.peek() {
            Some(JSON_DIGIT_START) => {
                self.index += 1;
                if self.digit_value().is_some() {
                    return Err(self.error(JsonSyntax::Unexpected));
                }
            }
            Some(JSON_DIGIT_START..=JSON_DIGIT_END) => self.skip_digits(),
            _ => return Err(self.error(JsonSyntax::NoNumberAfterMinus)),
        }
        Ok(())
    }

    /// The signed exponent's digits after an exponent mark, which the parse moves past.
    fn exponent(&mut self) -> Result<(), JsonParseError> {
        if !self.take_if(b'-') {
            self.take_if(b'+');
        }
        if self.digit_value().is_none() {
            return Err(self.error(JsonSyntax::ExponentMissingNumber));
        }
        self.skip_digits();
        Ok(())
    }

    /// The value of the admitted number literal from unit `start` to the current one, read as
    /// ASCII by `number_parse`: an `i32` when it is an integer that fits one, else a double.
    /// `-0` is a double, since an integer's negative zero is not one.
    fn number_value(&self, start: usize) -> JsonNumber {
        let literal = &self.units[start..self.index];
        let mut inline = [0_u8; JSON_INLINE_NUMBER_LENGTH];
        let long;
        let bytes: &[u8] = if let Some(bytes) = T::ascii_bytes(literal) {
            bytes
        } else if literal.len() <= JSON_INLINE_NUMBER_LENGTH {
            for (byte, unit) in inline.iter_mut().zip(literal) {
                *byte = unit.unit() as u8;
            }
            &inline[..literal.len()]
        } else {
            long = literal
                .iter()
                .map(|unit| unit.unit() as u8)
                .collect::<Vec<_>>();
            &long
        };
        // The grammar admitted at least one digit, which `scan_decimal` reads.
        let decimal = scan_decimal(bytes).expect("the grammar admits only decimal literals");
        if decimal.unsigned.len() == decimal.integer.len()
            && let Some(magnitude) = exact_integer(decimal.integer, DECIMAL_RADIX)
            && let Ok(magnitude) = i32::try_from(magnitude)
            && !(decimal.negative && magnitude == 0)
        {
            return JsonNumber::Integer(if decimal.negative {
                -magnitude
            } else {
                magnitude
            });
        }
        JsonNumber::Float(decimal_value(&decimal))
    }

    /// The decimal digits from the current unit, which the parse moves past.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn skip_digits(&mut self) {
        let units = self.units;
        let mut at = self.index;
        while units
            .get(at)
            .is_some_and(|unit| decimal_digit(unit.unit()).is_some())
        {
            at += 1;
        }
        self.index = at;
    }

    /// The value of the current unit when it is a decimal digit.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn digit_value(&self) -> Option<u64> {
        self.peek().and_then(decimal_digit)
    }
}

/// The value of `unit` when it is a decimal digit.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decimal_digit(unit: u16) -> Option<u64> {
    let digit = unit.wrapping_sub(JSON_DIGIT_START);
    (digit <= JSON_DIGIT_END - JSON_DIGIT_START).then_some(u64::from(digit))
}
