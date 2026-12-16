//! The code units a JSON parse scans: ASCII bytes, UTF-16 units, UTF-8 bytes and Latin-1 bytes,
//! each read in its own form.

use super::*;

/// A code unit a JSON text is scanned in: a byte of an ASCII string, which is its UTF-16
/// unit, a UTF-16 unit, or a byte of UTF-8 text (`Utf8Byte`).
pub(super) trait JsonUnit: Copy {
    /// The unit the structure reads: JSON's punctuation, literals, numbers and whitespace
    /// are ASCII, which every form spells as its UTF-16 unit.
    fn unit(self) -> u16;
    /// `ends_string_run` of this unit.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ends_string_run(self) -> bool {
        ends_string_run(self.unit())
    }
    /// The units of `units` before the first that `ends_string_run`; `None` when none does. A
    /// length returned is the index of the ending unit, which lies within `units`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn string_run_length(units: &[Self]) -> Option<usize> {
        units.iter().position(|unit| unit.ends_string_run())
    }
    /// The units of `units` at its start that are JSON whitespace.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn whitespace_run_length(units: &[Self]) -> usize {
        units
            .iter()
            .take_while(|unit| byte_class(unit.unit()) == JsonByteClass::Whitespace)
            .count()
    }
    /// Whether `units` start with the ASCII `text`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn starts_with_ascii(units: &[Self], text: &[u8]) -> bool {
        units.len() >= text.len()
            && units
                .iter()
                .zip(text)
                .all(|(unit, &byte)| unit.unit() == u16::from(byte))
    }
    /// Whether `units` start with `key`, an ASCII key whose text needs no escape, and then
    /// the quote that closes it: the source of a string whose units are `key`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn starts_key(units: &[Self], key: &[u8]) -> bool {
        units
            .get(key.len())
            .is_some_and(|unit| unit.unit() == JSON_QUOTE)
            && Self::starts_with_ascii(units, key)
    }
    /// `units` as ASCII bytes borrowed in place, when the form already holds one byte per unit;
    /// `None` where a unit is wider than a byte and the caller narrows it.
    #[inline]
    fn ascii_bytes(_units: &[Self]) -> Option<&[u8]> {
        None
    }
    /// `units` as a run of string units.
    fn run(units: &[Self]) -> JsonStringUnits<'_>;
    /// Appends the string units of `units`, a run no escape, quote or control unit ends.
    fn extend_units(units: &[Self], output: &mut Vec<u16>);
}

impl JsonUnit for u8 {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn unit(self) -> u16 {
        u16::from(self)
    }
    #[inline]
    fn ascii_bytes(units: &[Self]) -> Option<&[u8]> {
        Some(units)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ends_string_run(self) -> bool {
        STRING_RUN_ENDS.contains(usize::from(self))
    }
    /// Sixteen bytes at a time where SSE2 is the baseline (`sse2_run_blocks`), with the tail
    /// as one padded block (`sse2_run_tail`); elsewhere a word at a time (`word_run_length`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn string_run_length(units: &[u8]) -> Option<usize> {
        #[cfg(target_arch = "x86_64")]
        {
            match sse2_run_blocks(units) {
                Ok(length) => Some(length),
                Err(scanned) => sse2_run_tail(&units[scanned..]).map(|length| scanned + length),
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            word_run_length(units)
        }
    }
    /// The whitespace run's first `SIMD_BLOCK_BYTES` bytes by one table load each; from a
    /// whole block of whitespace, the rest in SSE2 blocks (`sse2_whitespace_blocks`), then by
    /// one table load per byte again.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn whitespace_run_length(units: &[u8]) -> usize {
        let head = scalar_whitespace_run(&units[..units.len().min(SIMD_BLOCK_BYTES)]);
        if head < SIMD_BLOCK_BYTES {
            return head;
        }
        #[cfg(target_arch = "x86_64")]
        let blocks = sse2_whitespace_blocks(&units[SIMD_BLOCK_BYTES..]);
        #[cfg(not(target_arch = "x86_64"))]
        let blocks = 0;
        let offset = SIMD_BLOCK_BYTES + blocks;
        offset + scalar_whitespace_run(&units[offset..])
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn starts_with_ascii(units: &[u8], text: &[u8]) -> bool {
        units.get(..text.len()) == Some(text)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn starts_key(units: &[u8], key: &[u8]) -> bool {
        units.get(key.len()) == Some(&b'"') && same_ascii(&units[..key.len()], key)
    }
    #[inline]
    fn run(units: &[u8]) -> JsonStringUnits<'_> {
        JsonStringUnits::Run(Units::Ascii(units))
    }
    fn extend_units(units: &[u8], output: &mut Vec<u16>) {
        output.extend(units.iter().map(|&unit| u16::from(unit)));
    }
}

impl JsonUnit for u16 {
    #[inline]
    fn unit(self) -> u16 {
        self
    }
    /// Eight units at a time where SSE2 is the baseline (`sse2_wide_run_blocks`), with the
    /// tail as one padded block (`sse2_wide_run_tail`); elsewhere one unit at a time.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn string_run_length(units: &[u16]) -> Option<usize> {
        #[cfg(target_arch = "x86_64")]
        {
            match sse2_wide_run_blocks(units) {
                Ok(length) => Some(length),
                Err(scanned) => {
                    sse2_wide_run_tail(&units[scanned..]).map(|length| scanned + length)
                }
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            units.iter().position(|unit| unit.ends_string_run())
        }
    }
    #[inline]
    fn run(units: &[u16]) -> JsonStringUnits<'_> {
        JsonStringUnits::Run(Units::Wide(units))
    }
    fn extend_units(units: &[u16], output: &mut Vec<u16>) {
        output.extend_from_slice(units);
    }
}

/// A form that wraps a byte of text (`Utf8Byte`, `Latin1`): its unit is the byte, and its scans
/// are the `u8` scans over its bytes. `$body` holds what differs between the forms.
macro_rules! byte_unit_form {
    ($form:ident { $($body:item)* }) => {
        impl JsonUnit for $form {
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn unit(self) -> u16 {
                u16::from(self.0)
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn ends_string_run(self) -> bool {
                STRING_RUN_ENDS.contains(usize::from(self.0))
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn string_run_length(units: &[Self]) -> Option<usize> {
                u8::string_run_length(Self::bytes(units))
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn whitespace_run_length(units: &[Self]) -> usize {
                u8::whitespace_run_length(Self::bytes(units))
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn starts_with_ascii(units: &[Self], text: &[u8]) -> bool {
                u8::starts_with_ascii(Self::bytes(units), text)
            }
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn starts_key(units: &[Self], key: &[u8]) -> bool {
                u8::starts_key(Self::bytes(units), key)
            }

            $($body)*
        }
    };
}

/// A byte of UTF-8 text, the host text of decoded text whose units are not made
/// (`JsString::unflattened_host`), which a parse reads without making them. A byte past
/// ASCII is part of a character only a string may hold, and no ASCII terminator falls
/// inside one, so each run a string's terminators bound is whole UTF-8 text.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub(super) struct Utf8Byte(u8);

impl Utf8Byte {
    /// The bytes of `text` as UTF-8 units.
    #[inline]
    pub(super) fn of(text: &str) -> &[Self] {
        // SAFETY: `Utf8Byte` is a transparent `u8`.
        unsafe { std::slice::from_raw_parts(text.as_ptr().cast::<Self>(), text.len()) }
    }

    /// The bytes of `units`, which are a `str`'s.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn bytes(units: &[Self]) -> &[u8] {
        // SAFETY: `Utf8Byte` is a transparent `u8`.
        unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len()) }
    }

    /// The text of a run of whole UTF-8 characters.
    pub(super) fn text(units: &[Self]) -> &str {
        let bytes = Self::bytes(units);
        debug_assert!(
            std::str::from_utf8(bytes).is_ok(),
            "a run bounded by ASCII terminators is whole UTF-8 text"
        );
        // SAFETY: the units are a `str`'s (`Utf8Byte::of`), and a run bounded by ASCII
        // terminators, which no UTF-8 sequence holds, is whole characters of it.
        unsafe { std::str::from_utf8_unchecked(bytes) }
    }
}

byte_unit_form!(Utf8Byte {
    fn run(units: &[Self]) -> JsonStringUnits<'_> {
        let text = Self::text(units);
        if text.is_ascii() {
            JsonStringUnits::Run(Units::Ascii(text.as_bytes()))
        } else {
            JsonStringUnits::Made(text.encode_utf16().collect())
        }
    }
    fn extend_units(units: &[Self], output: &mut Vec<u16>) {
        output.extend(Self::text(units).encode_utf16());
    }
});

/// A byte of Latin-1 text, whose value is its UTF-16 unit (`Units::Latin1`), so a Latin-1
/// source is parsed in place rather than widened. Its bytes past ASCII are units, not
/// UTF-8, so the scans that `Utf8Byte` shares with `u8` apply to them unchanged: a
/// terminator or whitespace unit is the same byte value in both.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub(super) struct Latin1(u8);

impl Latin1 {
    /// The units of `bytes`, which are a Latin-1 source's.
    #[inline]
    pub(super) fn of(bytes: &[u8]) -> &[Self] {
        // SAFETY: `Latin1` is a transparent `u8`.
        unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast::<Self>(), bytes.len()) }
    }

    /// The bytes of `units`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn bytes(units: &[Self]) -> &[u8] {
        // SAFETY: `Latin1` is a transparent `u8`.
        unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len()) }
    }
}

byte_unit_form!(Latin1 {
    /// The bytes themselves when they are ASCII, which a number literal reads as digits;
    /// `None` past ASCII, where the caller narrows each unit.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn ascii_bytes(units: &[Self]) -> Option<&[u8]> {
        let bytes = Self::bytes(units);
        bytes.is_ascii().then_some(bytes)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn run(units: &[Self]) -> JsonStringUnits<'_> {
        JsonStringUnits::Run(Units::Latin1(Self::bytes(units)))
    }
    fn extend_units(units: &[Self], output: &mut Vec<u16>) {
        output.extend(units.iter().map(|unit| unit.unit()));
    }
});

/// A JSON string's units: a run of the text when it has no escapes and needs no decoding,
/// else the units its escapes or its UTF-8 make.
pub(super) enum JsonStringUnits<'a> {
    Run(Units<'a>),
    Made(Vec<u16>),
}

impl JsonStringUnits<'_> {
    #[inline]
    pub(super) fn units(&self) -> Units<'_> {
        match self {
            Self::Run(units) => *units,
            Self::Made(units) => Units::Wide(units),
        }
    }
}
