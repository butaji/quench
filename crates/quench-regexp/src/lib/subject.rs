//! The subject text a match reads: its units, inline or shared, and the units of a string.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Unit {
    pub(super) value: u32,
    pub(super) offset_start: usize,
    pub(super) offset_end: usize,
}

/// The most ASCII bytes a subject holds inline (`Subject::short_ascii`): the `Wide`
/// variant's four words, less the length byte.
pub const INLINE_SUBJECT_BYTES: usize = 4 * size_of::<usize>() - 1;

/// Shared ASCII storage for [`SubjectText::Ascii`]: a direct string (`Rc<str>`) or an indirect
/// leaf box (`Rc<Box<str>>`) whose heap payload drops as soon as strong references hit zero.
pub(super) enum AsciiStorage {
    Str(std::rc::Rc<str>),
    Leaf(std::rc::Rc<Box<str>>),
}

impl AsciiStorage {
    fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Str(text) => text.as_bytes(),
            Self::Leaf(text) => text.as_bytes(),
        }
    }
}

/// The text a subject matches: a string's own one-byte ASCII storage, a short ASCII copy,
/// Latin-1 storage, or its UTF-16 units.
pub(super) enum SubjectText {
    /// The bytes `range` of shared ASCII storage: a whole string, or a slice of one.
    Ascii {
        text: AsciiStorage,
        range: std::ops::Range<usize>,
    },
    Inline {
        length: u8,
        bytes: [u8; INLINE_SUBJECT_BYTES],
    },
    /// The units `range` of shared UTF-16 storage: a whole string, or a slice of one.
    Wide {
        units: std::rc::Rc<[u16]>,
        range: std::ops::Range<usize>,
        /// One byte per unit of `range`, present only when every such unit is ASCII.
        ascii: Option<Box<[u8]>>,
    },
    /// The units `range` of shared Latin-1 storage: one byte per unit, each the unit's value.
    Latin1 {
        bytes: std::rc::Rc<[u8]>,
        range: std::ops::Range<usize>,
    },
}

/// Text prepared once for repeated matching. The shared storage is retained, so a caller
/// can recognize the same string again by allocation identity.
pub struct Subject {
    text: SubjectText,
    /// The units decoded for the backtracking matcher, by code unit and by code point
    /// (`unicode`), each decoded on first use.
    decoded: [Lazy<DecodedUnits>; 2],
}

impl Subject {
    pub fn new(units: std::rc::Rc<[u16]>) -> Self {
        let length = units.len();
        Self::wide_range(units, 0..length)
    }

    /// A subject over the units `range` of UTF-16 storage, matched in place without a copy.
    pub fn wide_range(units: std::rc::Rc<[u16]>, range: std::ops::Range<usize>) -> Self {
        // One branch-free pass classifies the text (vectorizable); a second narrows ASCII
        // text to bytes. Early-exit scans would stop the compiler from vectorizing either.
        let window = &units[range.clone()];
        let all_bits = window.iter().fold(0, |bits, unit| bits | *unit);
        let ascii = (all_bits <= ASCII_MAX).then(|| window.iter().map(|unit| *unit as u8).collect());
        Self {
            text: SubjectText::Wide {
                units,
                range,
                ascii,
            },
            decoded: Default::default(),
        }
    }

    /// A subject over UTF-16 text known to hold a non-ASCII unit, as a string's wide
    /// storage always does: the ASCII narrowing `new` tries cannot pay off, so preparing the
    /// subject touches no unit.
    pub fn from_non_ascii(units: std::rc::Rc<[u16]>) -> Self {
        debug_assert!(units.iter().any(|unit| *unit > ASCII_MAX));
        Self {
            text: SubjectText::Wide {
                range: 0..units.len(),
                units,
                ascii: None,
            },
            decoded: Default::default(),
        }
    }

    /// A subject over the bytes `range` of ASCII text, matched in place without a copy.
    pub fn from_ascii(text: std::rc::Rc<str>, range: std::ops::Range<usize>) -> Self {
        debug_assert!(text.is_ascii() && range.end <= text.len());
        Self {
            text: SubjectText::Ascii {
                text: AsciiStorage::Str(text),
                range,
            },
            decoded: Default::default(),
        }
    }

    /// A subject over the bytes `range` of a shared ASCII leaf, matched in place without a copy.
    pub fn from_ascii_leaf(text: std::rc::Rc<Box<str>>, range: std::ops::Range<usize>) -> Self {
        debug_assert!(text.is_ascii() && range.end <= text.len());
        Self {
            text: SubjectText::Ascii {
                text: AsciiStorage::Leaf(text),
                range,
            },
            decoded: Default::default(),
        }
    }

    /// A subject over the units `range` of Latin-1 storage, matched in place without a copy.
    pub fn latin1(bytes: std::rc::Rc<[u8]>, range: std::ops::Range<usize>) -> Self {
        debug_assert!(range.end <= bytes.len());
        Self {
            text: SubjectText::Latin1 { bytes, range },
            decoded: Default::default(),
        }
    }

    /// A subject over ASCII text of at most `INLINE_SUBJECT_BYTES`, copied inline, so a
    /// short string's subject needs no storage of its own.
    pub fn short_ascii(text: &str) -> Self {
        debug_assert!(text.is_ascii());
        let mut bytes = [0; INLINE_SUBJECT_BYTES];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Self {
            text: SubjectText::Inline {
                length: u8::try_from(text.len()).expect("short text fits its length byte"),
                bytes,
            },
            decoded: Default::default(),
        }
    }

    pub(super) fn len(&self) -> usize {
        match &self.text {
            SubjectText::Ascii { range, .. } => range.len(),
            SubjectText::Inline { length, .. } => usize::from(*length),
            SubjectText::Wide { range, .. } => range.len(),
            SubjectText::Latin1 { range, .. } => range.len(),
        }
    }

    pub(super) fn ascii(&self) -> Option<&[u8]> {
        match &self.text {
            SubjectText::Ascii { text, range } => Some(&text.as_bytes()[range.clone()]),
            SubjectText::Inline { length, bytes } => Some(&bytes[..usize::from(*length)]),
            SubjectText::Wide { ascii, .. } => ascii.as_deref(),
            SubjectText::Latin1 { .. } => None,
        }
    }

    /// The bytes of a Latin-1 subject, one per unit: the units are their values.
    pub(super) fn latin1_bytes(&self) -> Option<&[u8]> {
        match &self.text {
            SubjectText::Latin1 { bytes, range } => Some(&bytes[range.clone()]),
            _ => None,
        }
    }

    pub(super) fn decoded(&self, unicode: bool) -> &[Unit] {
        self.decoded[usize::from(unicode)].get((self, unicode))
    }

    /// The UTF-16 units of a subject that is not all ASCII.
    pub(super) fn wide(&self) -> Option<&[u16]> {
        match &self.text {
            SubjectText::Wide {
                units,
                range,
                ascii: None,
            } => Some(&units[range.clone()]),
            _ => None,
        }
    }

    /// Whether this subject is the whole of the UTF-16 storage `units`.
    pub fn is_text_of(&self, units: &std::rc::Rc<[u16]>) -> bool {
        matches!(&self.text, SubjectText::Wide { units: own, range, .. }
            if std::rc::Rc::ptr_eq(own, units) && *range == (0..units.len()))
    }

    /// Whether this subject is the bytes `range` of the same ASCII storage as `text`.
    pub fn is_ascii_text_of(
        &self,
        text: &std::rc::Rc<str>,
        range: &std::ops::Range<usize>,
    ) -> bool {
        matches!(
            &self.text,
            SubjectText::Ascii {
                text: AsciiStorage::Str(own),
                range: own_range,
            } if std::rc::Rc::ptr_eq(own, text) && own_range == range
        )
    }

    /// Whether this subject is the bytes `range` of the same ASCII leaf as `text`.
    pub fn is_ascii_leaf_of(
        &self,
        text: &std::rc::Rc<Box<str>>,
        range: &std::ops::Range<usize>,
    ) -> bool {
        matches!(
            &self.text,
            SubjectText::Ascii {
                text: AsciiStorage::Leaf(own),
                range: own_range,
            } if std::rc::Rc::ptr_eq(own, text) && own_range == range
        )
    }
}

pub(super) fn units_from_str(text: &str, unicode: bool) -> Vec<Unit> {
    if unicode {
        return text
            .char_indices()
            .map(|(offset_start, character)| Unit {
                value: u32::from(character),
                offset_start,
                offset_end: offset_start + character.len_utf8(),
            })
            .collect();
    }
    text.char_indices()
        .flat_map(|(offset_start, character)| {
            let offset_end = offset_start + character.len_utf8();
            let mut buffer = [0; MAX_UTF16_UNITS];
            character
                .encode_utf16(&mut buffer)
                .iter()
                .map(move |value| Unit {
                    value: u32::from(*value),
                    offset_start,
                    offset_end,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The most UTF-16 units a character takes: a surrogate pair.
pub(crate) const MAX_UTF16_UNITS: usize = char::MAX.len_utf16();
const HIGH_SURROGATE_FIRST: u16 = 0xD800;
const HIGH_SURROGATE_LAST: u16 = 0xDBFF;
const LOW_SURROGATE_FIRST: u16 = 0xDC00;
const LOW_SURROGATE_LAST: u16 = 0xDFFF;
/// The code point of the first character past the BMP, and the bits a high surrogate's offset
/// takes above it.
const SUPPLEMENTARY_BASE: u32 = 0x1_0000;
const SURROGATE_BITS: u32 = (LOW_SURROGATE_LAST - LOW_SURROGATE_FIRST + 1).trailing_zeros();

/// The code point of the surrogate pair starting at `index`, if there is one.
fn surrogate_pair(input: &[u16], index: usize) -> Option<u32> {
    let high = input[index];
    let low = input.get(index + 1).copied()?;
    if (HIGH_SURROGATE_FIRST..=HIGH_SURROGATE_LAST).contains(&high)
        && (LOW_SURROGATE_FIRST..=LOW_SURROGATE_LAST).contains(&low)
    {
        Some(
            SUPPLEMENTARY_BASE
                + ((u32::from(high) - u32::from(HIGH_SURROGATE_FIRST)) << SURROGATE_BITS)
                + u32::from(low)
                - u32::from(LOW_SURROGATE_FIRST),
        )
    } else {
        None
    }
}

struct DecodedUnits;

impl Block for DecodedUnits {
    type Source = ();
    type Ready = Vec<Unit>;
    type Ctx<'c> = (&'c Subject, bool);
    type Error = std::convert::Infallible;

    fn materialize(
        (): &(),
        (subject, unicode): (&Subject, bool),
    ) -> Result<Vec<Unit>, Self::Error> {
        Ok(match &subject.text {
            SubjectText::Ascii { .. } | SubjectText::Inline { .. } => {
                let ascii = subject.ascii().expect("ASCII text has bytes");
                let units = ascii.iter().copied().map(u16::from).collect::<Vec<_>>();
                units_from_utf16(&units, unicode)
            }
            SubjectText::Wide { units, range, .. } => {
                units_from_utf16(&units[range.clone()], unicode)
            }
            // A Latin-1 unit is its own value, with no surrogate pair in either mode.
            SubjectText::Latin1 { bytes, range } => bytes[range.clone()]
                .iter()
                .enumerate()
                .map(|(index, byte)| Unit {
                    value: u32::from(*byte),
                    offset_start: index,
                    offset_end: index + 1,
                })
                .collect(),
        })
    }
}

pub(super) fn units_from_utf16(input: &[u16], unicode: bool) -> Vec<Unit> {
    let mut units = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        let pair = if unicode {
            surrogate_pair(input, index)
        } else {
            None
        };
        let (value, width) = match pair {
            Some(value) => (value, MAX_UTF16_UNITS),
            None => (u32::from(input[index]), 1),
        };
        units.push(Unit {
            value,
            offset_start: index,
            offset_end: index + width,
        });
        index += width;
    }
    units
}
