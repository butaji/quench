//! The UTF-16 view of a residual string past ASCII, read off its UTF-8 bytes without a copy where it can be: its count
//! of units, the byte where a unit starts (`Cursor`), and, for a matcher, its units decoded in one pass that copies
//! the ASCII runs between its other characters a word at a time.

/// The bytes one ASCII test reads at once, and the high bit of each, which no ASCII byte sets.
const ASCII_RUN: usize = core::mem::size_of::<u64>();
const NON_ASCII_BITS: u64 = u64::from_ne_bytes([0x80; ASCII_RUN]);

/// The most UTF-16 units one character encodes to: a surrogate pair.
const MOST_UNITS: usize = 2;

/// The count of UTF-16 units of `text`: one per character, two per character past the Basic Multilingual Plane,
/// whose UTF-8 lead byte is the first of four.
pub(super) fn unit_count(text: &str) -> usize {
    text.bytes()
        .map(|byte| usize::from(!is_continuation(byte)) + usize::from(byte >= FOUR_BYTE_LEAD))
        .sum()
}

/// The first UTF-8 lead byte of a four-byte character, a character of two UTF-16 units.
const FOUR_BYTE_LEAD: u8 = 0xF0;

/// The top two bits of a UTF-8 byte, and their value in a byte that continues a character (`10xxxxxx`).
const CONTINUATION_MASK: u8 = 0xC0;
const CONTINUATION_TAG: u8 = 0x80;

/// Whether `byte` continues a UTF-8 character.
fn is_continuation(byte: u8) -> bool {
    byte & CONTINUATION_MASK == CONTINUATION_TAG
}

/// The UTF-16 units of `text`.
pub(super) fn units(text: &str) -> Vec<u16> {
    let bytes = text.as_bytes();
    let mut units = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let word = bytes
            .get(at..at + ASCII_RUN)
            .map(|word| u64::from_ne_bytes(word.try_into().expect("a word of bytes")));
        if word.is_some_and(|word| word & NON_ASCII_BITS == 0) {
            units.extend(
                bytes[at..at + ASCII_RUN]
                    .iter()
                    .map(|byte| u16::from(*byte)),
            );
            at += ASCII_RUN;
            continue;
        }
        let character = text[at..]
            .chars()
            .next()
            .expect("a character at a boundary");
        units.extend_from_slice(character.encode_utf16(&mut [0; MOST_UNITS]));
        at += character.len_utf8();
    }
    units
}

/// A walk forward over `text`'s characters, from unit `unit` at byte `byte`.
pub(super) struct Cursor<'a> {
    text: &'a str,
    unit: usize,
    byte: usize,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self {
            text,
            unit: 0,
            byte: 0,
        }
    }

    /// The byte of the character holding unit `unit` (at or past the cursor's), and which of its units it is (0, or
    /// 1 for a low surrogate); the text's end for the unit past its last. `None` past that.
    pub(super) fn locate(&mut self, unit: usize) -> Option<(usize, usize)> {
        loop {
            let ascii = self.text.as_bytes()[self.byte..]
                .iter()
                .take(unit - self.unit)
                .take_while(|byte| byte.is_ascii())
                .count();
            self.byte += ascii;
            self.unit += ascii;
            if self.unit == unit {
                return Some((self.byte, 0));
            }
            let character = self.text[self.byte..].chars().next()?;
            if self.unit + character.len_utf16() > unit {
                return Some((self.byte, unit - self.unit));
            }
            self.unit += character.len_utf16();
            self.byte += character.len_utf8();
        }
    }

    /// The byte where unit `unit` starts; `None` past the text's end or inside a surrogate pair, where no UTF-8 text
    /// can be cut.
    pub(super) fn byte(&mut self, unit: usize) -> Option<usize> {
        match self.locate(unit)? {
            (byte, 0) => Some(byte),
            _ => None,
        }
    }

    /// The unit at `unit`, `None` past the text's last.
    pub(super) fn unit(&mut self, unit: usize) -> Option<u16> {
        let (byte, within) = self.locate(unit)?;
        let character = self.text[byte..].chars().next()?;
        Some(character.encode_utf16(&mut [0; MOST_UNITS])[within])
    }

    /// The text of units `range` (in order, at or past the cursor's); `None` where either end is no cut (`byte`).
    pub(super) fn slice(&mut self, range: core::ops::Range<usize>) -> Option<&'a str> {
        let start = self.byte(range.start)?;
        Some(&self.text[start..self.byte(range.end)?])
    }
}
