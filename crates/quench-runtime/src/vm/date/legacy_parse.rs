//! Node-compatible legacy `Date.parse` fallback, following V8's `DateParser`
//! legacy loop (src/date/dateparser-inl.h): a token stream feeds day, time and
//! time-zone composers, which then validate and write date components.

mod composers;
mod tokenizer;

use super::DATE_COMPONENT_COUNT;
use composers::{DayComposer, TimeComposer, ZoneComposer};
use tokenizer::{Keyword, Token, Tokenizer};

/// Numerals keep only this many significant digits.
const MAX_SIGNIFICANT_DIGITS: usize = 9;
use crate::units::DECIMAL_RADIX;
/// Fractional seconds are read as this many digits of milliseconds.
const MILLISECOND_DIGITS: usize = 3;
/// Two-digit years: 0..=49 map into the 2000s, 50..=99 into the 1900s.
const TWO_DIGIT_YEAR_PIVOT: i64 = 49;
const TWO_DIGIT_YEAR_MAX: i64 = 99;
const TWENTY_FIRST_CENTURY: i64 = 2000;
const TWENTIETH_CENTURY: i64 = 1900;
/// Day and month components default to the first day and month.
const DEFAULT_DAY_COMPONENT: i64 = 1;
const MAX_MONTH: i64 = 12;
const MAX_DAY: i64 = 31;
const MAX_HOUR: i64 = 23;
const MAX_HOUR_12: i64 = 12;
const HOURS_PER_HALF_DAY: i64 = 12;
/// Hour 24 is accepted only as exactly 24:00:00.000.
const END_OF_DAY_HOUR: i64 = 24;
const MAX_MINUTE: i64 = 59;
const MAX_SECOND: i64 = 59;
const MAX_MILLISECOND: i64 = 999;
/// A four-digit zone offset such as `0800` is `hhmm`.
const ZONE_HHMM_DIVISOR: i64 = 100;
const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_HOUR: i64 = 3600;
const MILLISECONDS_PER_SECOND: i64 = 1000;
/// V8 rejects zone offsets beyond its small-integer range.
const MAX_ZONE_OFFSET_SECONDS: i64 = i32::MAX as i64;
/// Offset widths: one or two digits are hours, three or four are `hhmm`.
const ZONE_HOUR_DIGITS: std::ops::RangeInclusive<usize> = 1..=2;
const ZONE_HHMM_DIGITS: std::ops::RangeInclusive<usize> = 3..=4;
const TIME_COMPONENT_COUNT: usize = 4;
const DAY_COMPONENT_COUNT: usize = 3;

/// Scales a fractional-second numeral to its three most significant digits.
fn read_milliseconds(value: i64, length: usize) -> i64 {
    let length = length.min(MAX_SIGNIFICANT_DIGITS);
    let scale = i64::from(DECIMAL_RADIX).pow(MILLISECOND_DIGITS.abs_diff(length) as u32);
    if length < MILLISECOND_DIGITS {
        value * scale
    } else {
        value / scale
    }
}

/// The composers and lexer state of one legacy parse.
struct Scan<'a> {
    tokens: Tokenizer<'a>,
    day: DayComposer,
    time: TimeComposer,
    zone: ZoneComposer,
    has_read_number: bool,
}

impl Scan<'_> {
    fn token(&mut self, token: Token) -> Option<()> {
        match token {
            Token::Number { value, .. } => self.number(value),
            Token::Word { keyword, .. } => self.word(keyword),
            _ if token.is_sign().is_some() && (self.zone.is_utc() || !self.time.is_empty()) => {
                self.zone_sign(token)
            }
            _ if (token.is_sign().is_some() || token == Token::Symbol(')'))
                && self.has_read_number =>
            {
                None
            }
            _ => Some(()),
        }
    }

    fn number(&mut self, value: i64) -> Option<()> {
        self.has_read_number = true;
        if self.tokens.skip_symbol(':') {
            if self.tokens.skip_symbol(':') {
                if !self.time.is_empty() {
                    return None;
                }
                self.time.add(value);
                self.time.add(0);
            } else {
                if !self.time.add(value) {
                    return None;
                }
                self.tokens.skip_symbol('.');
            }
        } else if self.tokens.peek() == Token::Symbol('.') && self.time.is_expecting(value) {
            self.tokens.next();
            self.time.add(value);
            let Token::Number { value, length } = self.tokens.next() else {
                return None;
            };
            self.time.add_final(read_milliseconds(value, length));
        } else {
            // V8 consumes a '.' after a number that is not a time part.
            self.tokens.skip_symbol('.');
            if !add_unattached_number(
                &mut self.tokens,
                &mut self.day,
                &mut self.time,
                &mut self.zone,
                value,
            ) {
                return None;
            }
        }
        Some(())
    }

    fn word(&mut self, keyword: Keyword) -> Option<()> {
        match keyword {
            Keyword::AmPm(offset) if !self.time.is_empty() => self.time.hour_offset = Some(offset),
            Keyword::Month(month) => {
                self.day.named_month = Some(month);
                self.tokens.skip_symbol('-');
            }
            Keyword::Zone(offset) if self.has_read_number => self.zone.set_hours(offset),
            _ => {
                // Garbage words are illegal after a number, and must be
                // separated from a following number.
                if self.has_read_number || matches!(self.tokens.peek(), Token::Number { .. }) {
                    return None;
                }
            }
        }
        Some(())
    }

    /// A signed zone offset: `+hh`, `+hhmm`, or `+h:mm`.
    fn zone_sign(&mut self, sign: Token) -> Option<()> {
        self.zone.sign = sign.is_sign();
        let (value, length) = match self.tokens.peek() {
            Token::Number { value, length } => {
                self.tokens.next();
                (value, length)
            }
            _ => (0, 0),
        };
        self.has_read_number = true;
        if self.tokens.peek() == Token::Symbol(':') {
            self.zone.hour = Some(value);
            self.zone.minute = None;
        } else if ZONE_HOUR_DIGITS.contains(&length) {
            self.zone.hour = Some(value);
            self.zone.minute = Some(0);
        } else if ZONE_HHMM_DIGITS.contains(&length) {
            self.zone.hour = Some(value / ZONE_HHMM_DIVISOR);
            self.zone.minute = Some(value % ZONE_HHMM_DIVISOR);
        } else {
            return None;
        }
        Some(())
    }
}

/// Parses a legacy date string into date components and an optional UTC
/// offset in milliseconds; `None` offset means the components are local time.
pub(super) fn parse_legacy_date(text: &str) -> Option<([f64; DATE_COMPONENT_COUNT], Option<i64>)> {
    let mut scan = Scan {
        tokens: Tokenizer::new(text),
        day: DayComposer::default(),
        time: TimeComposer::default(),
        zone: ZoneComposer::default(),
        has_read_number: false,
    };
    loop {
        match scan.tokens.next() {
            Token::End => break,
            token => scan.token(token)?,
        }
    }
    let mut components = [0.0; DATE_COMPONENT_COUNT];
    if !scan.day.write(&mut components) || !scan.time.write(&mut components) {
        return None;
    }
    Some((components, scan.zone.write()?))
}

/// A number not attached to `:`-separated time syntax: a zone minute, the
/// final time part, or a day component.
fn add_unattached_number(
    scanner: &mut Tokenizer<'_>,
    day: &mut DayComposer,
    time: &mut TimeComposer,
    zone: &mut ZoneComposer,
    value: i64,
) -> bool {
    if zone.is_expecting(value) {
        zone.minute = Some(value);
    } else if time.is_expecting(value) {
        time.add_final(value);
        let follows = scanner.peek();
        let terminated = matches!(follows, Token::End | Token::WhiteSpace)
            || matches!(
                follows,
                Token::Word {
                    keyword: Keyword::Zone(0),
                    length: 1
                }
            )
            || follows.is_sign().is_some();
        if !terminated {
            return false;
        }
    } else {
        if !day.add(value) {
            return false;
        }
        scanner.skip_symbol('-');
    }
    true
}
