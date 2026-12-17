//! The one hash of a string's text: every table keyed by string contents (atoms, Map and
//! Set keys, interned strings) hashes with it, and a heap string record computes it once
//! (`Heap::string_hash`). It reads the UTF-16 units, so every spelling of the same units
//! (narrow or wide, a slice or a copy) hashes alike.

use std::hash::Hasher;

use super::{
    FlatUnits, JsString, JsStringInner, Repr, SHORT_ASCII_CAPACITY, ShortAscii, Units,
    is_ascii_unit,
};
use std::rc::Rc;

/// Inline DFS stack capacity when cursoring through an unflattened ASCII rope's leaves.
const ROPE_CURSOR_STACK: usize = 16;

/// Streams flat ASCII leaf slices from a `JsString` (flat or unflattened ASCII rope) in order.
pub(super) struct AsciiLeafCursor {
    pending: smallvec::SmallVec<[Rc<JsStringInner>; ROPE_CURSOR_STACK]>,
    leaf: Option<JsString>,
    offset: usize,
}

impl AsciiLeafCursor {
    pub(super) fn new(string: &JsString) -> Option<Self> {
        match &string.repr {
            Repr::Flat(units) => {
                units.ascii_str()?;
                Some(Self {
                    pending: smallvec::SmallVec::new(),
                    leaf: Some(string.clone()),
                    offset: 0,
                })
            }
            Repr::Shared(inner) => {
                if !inner.ascii || inner.unflattened_host().is_some() {
                    return None;
                }
                let mut pending = smallvec::SmallVec::new();
                pending.push(Rc::clone(inner));
                Some(Self {
                    pending,
                    leaf: None,
                    offset: 0,
                })
            }
        }
    }

    fn remaining(&self) -> Option<&[u8]> {
        let bytes = self.leaf.as_ref()?.existing_flat()?.ascii_str()?.as_bytes();
        (self.offset < bytes.len()).then(|| &bytes[self.offset..])
    }

    fn ensure_leaf(&mut self) -> Result<bool, ()> {
        if self.remaining().is_some() {
            return Ok(true);
        }
        self.leaf = None;
        self.offset = 0;
        while let Some(node) = self.pending.pop() {
            if let Some(flat) = node.flat.get() {
                let bytes = flat.ascii_str().ok_or(())?.as_bytes();
                if !bytes.is_empty() {
                    self.leaf = Some(JsString::from_node(node));
                    return Ok(true);
                }
            } else if let Some((left, right)) = node.halves() {
                self.pending.push(right);
                self.pending.push(left);
            } else {
                return Err(());
            }
        }
        Ok(false)
    }

    pub(super) fn next_slice(&mut self) -> Result<Option<&[u8]>, ()> {
        if !self.ensure_leaf()? {
            return Ok(None);
        }
        Ok(self.remaining())
    }

    pub(super) fn advance(&mut self, count: usize) {
        self.offset += count;
    }
}

/// Lockstep equality of two ASCII strings without flattening ropes; identical backing slices
/// compare in O(1) via `std::ptr::eq`. Returns `None` if either operand is not plain ASCII.
pub(super) fn ascii_equal_without_flatten(left: &JsString, right: &JsString) -> Option<bool> {
    if left.len() != right.len() {
        return Some(false);
    }
    let mut left_cursor = AsciiLeafCursor::new(left)?;
    let mut right_cursor = AsciiLeafCursor::new(right)?;
    loop {
        match (
            left_cursor.next_slice().ok()?,
            right_cursor.next_slice().ok()?,
        ) {
            (None, None) => return Some(true),
            (None, Some(_)) | (Some(_), None) => return Some(false),
            (Some(sa), Some(sb)) => {
                let step = sa.len().min(sb.len());
                if !std::ptr::eq(sa.as_ptr(), sb.as_ptr()) && sa[..step] != sb[..step] {
                    return Some(false);
                }
                left_cursor.advance(step);
                right_cursor.advance(step);
            }
        }
    }
}

fn feed_ascii_chunk(
    hasher: &mut rustc_hash::FxHasher,
    tail: &mut [u8; ASCII_BYTES_PER_WORD],
    tail_len: &mut usize,
    mut bytes: &[u8],
) {
    if *tail_len > 0 {
        let take = (ASCII_BYTES_PER_WORD - *tail_len).min(bytes.len());
        tail[*tail_len..*tail_len + take].copy_from_slice(&bytes[..take]);
        *tail_len += take;
        bytes = &bytes[take..];
        if *tail_len == ASCII_BYTES_PER_WORD {
            hasher.write_u64(u64::from_le_bytes(*tail));
            *tail_len = 0;
        }
    }
    let (chunks, rest) = bytes.as_chunks::<ASCII_BYTES_PER_WORD>();
    for chunk in chunks {
        hasher.write_u64(u64::from_le_bytes(*chunk));
    }
    if !rest.is_empty() {
        tail[..rest.len()].copy_from_slice(rest);
        *tail_len = rest.len();
    }
}

impl JsString {
    /// Streams an unflattened ASCII rope's leaves through the canonical `Units::Ascii` hash
    /// without flattening it; returns `None` for any non-rope or non-ASCII string.
    pub(crate) fn ascii_rope_text_hash(&self) -> Option<TextHash> {
        if !self.is_unflattened_ascii_rope() {
            return None;
        }
        let mut cursor = AsciiLeafCursor::new(self)?;
        let mut hasher = text_hasher(self.len());
        let mut tail = [0u8; ASCII_BYTES_PER_WORD];
        let mut tail_len = 0usize;
        while let Some(bytes) = cursor.next_slice().ok()? {
            feed_ascii_chunk(&mut hasher, &mut tail, &mut tail_len, bytes);
            let len = bytes.len();
            cursor.advance(len);
        }
        if tail_len > 0 {
            tail[tail_len..].fill(0);
            hasher.write_u64(u64::from_le_bytes(tail));
        }
        Some(fold(hasher.finish()))
    }
}

/// A text hash: 32 bits, never zero, so a record's unset cache entry needs no extra bit.
pub(crate) type TextHash = u32;

/// Bytes of ASCII text the hasher takes as one word.
const ASCII_BYTES_PER_WORD: usize = size_of::<u64>();
/// Wide units the hasher takes as one word, one per 16-bit lane.
const WIDE_UNITS_PER_WORD: usize = size_of::<u64>() / size_of::<u16>();

impl Units<'_> {
    pub(crate) fn text_hash(self) -> TextHash {
        match self {
            Units::Ascii(bytes) => ascii_hash(bytes),
            Units::Latin1(bytes) => hash_ascii_bytes(bytes)
                .unwrap_or_else(|| hash_units::<WIDE_UNITS_PER_WORD, _>(bytes)),
            Units::Wide(units) if units.iter().all(|unit| is_ascii_unit(*unit)) => {
                ascii_hash(units)
            }
            Units::Wide(units) => hash_units::<WIDE_UNITS_PER_WORD, _>(units),
        }
    }
}

impl JsString {
    /// The text hash of inline text, which costs less to make than to look up once made.
    #[inline]
    pub(crate) fn inline_text_hash(&self) -> Option<TextHash> {
        match &self.repr {
            Repr::Flat(FlatUnits::Short(text)) => Some(short_hash(text)),
            _ => None,
        }
    }
}

/// The canonical units and the hash computed from exactly those units.
/// The borrowed run cannot outlive a temporary UTF-16 decoding.
#[derive(Clone, Copy)]
pub(in crate::vm) struct HashedUnits<'a> {
    units: Units<'a>,
    hash: TextHash,
}

impl<'a> HashedUnits<'a> {
    pub(in crate::vm) fn new(units: Units<'a>) -> Self {
        Self { units, hash: units.text_hash() }
    }

    pub(in crate::vm) fn units(self) -> Units<'a> {
        self.units
    }

    pub(in crate::vm) fn hash(self) -> TextHash {
        self.hash
    }

    /// A host byte is its own UTF-16 unit exactly for ASCII. Test the
    /// high bits while feeding the hash, including the zero-padded tail.
    pub(in crate::vm) fn with_text<R>(text: &str, use_key: impl FnOnce(HashedUnits<'_>) -> R) -> R {
        let bytes = text.as_bytes();
        if let Some(hash) = hash_ascii_bytes(bytes) {
            return use_key(HashedUnits { units: Units::Ascii(bytes), hash });
        }
        let wide: Vec<_> = text.encode_utf16().collect();
        let hash = hash_units::<WIDE_UNITS_PER_WORD, _>(&wide);
        use_key(HashedUnits { units: Units::Wide(&wide), hash })
    }
}

pub(crate) fn str_text_hash(text: &str) -> TextHash {
    HashedUnits::with_text(text, |key| key.hash())
}

fn hash_ascii_bytes(bytes: &[u8]) -> Option<TextHash> {
    const HIGH_BITS: u64 = u64::from_le_bytes([0x80; ASCII_BYTES_PER_WORD]);
    hash_words::<ASCII_BYTES_PER_WORD, _>(bytes, |word| word & HIGH_BITS == 0)
}

/// The 64-bit table hash of a text hash: hashbrown picks buckets from the low bits and tags
/// from the high bits, so the 32 bits fill both halves.
pub(crate) fn table_hash(hash: TextHash) -> u64 {
    u64::from(hash) | (u64::from(hash) << u32::BITS)
}

/// Folds a hasher's word to a nonzero `TextHash`. The hasher's multiplies carry a word's
/// bits only upward, so its high half is folded down and the product's high half kept,
/// which every input bit reaches; tables pick buckets and tags from all 32 bits alike.
fn fold(hash: u64) -> TextHash {
    let mixed = (hash ^ (hash >> u32::BITS)).wrapping_mul(crate::fibonacci::MULTIPLIER);
    ((mixed >> u32::BITS) as u32).max(1)
}

/// The hash of ASCII text: its length, then each `ASCII_BYTES_PER_WORD` bytes as one
/// little-endian word, the last one zero-padded. Wide units that are all ASCII hash as
/// their bytes would, so equal texts agree whatever their storage.
fn ascii_hash(bytes: &[impl Copy + Into<u16>]) -> TextHash {
    hash_units::<ASCII_BYTES_PER_WORD, _>(bytes)
}

/// `ascii_hash` of inline text, its words read in place: copying them out first would
/// make each word's load wait on the copy's narrower stores.
fn short_hash(text: &ShortAscii) -> TextHash {
    let length = usize::from(text.length);
    let words =
        (0..length.div_ceil(ASCII_BYTES_PER_WORD)).map(|index| short_word(&text.bytes, index));
    let mut hasher = text_hasher(length);
    words.for_each(|word| hasher.write_u64(word));
    fold(hasher.finish())
}

/// The `index`th hash word of inline text: unused bytes are zero, as the last word's padding
/// is, and a word reaching past the bytes is read ending at their end and shifted down.
fn short_word(bytes: &[u8; SHORT_ASCII_CAPACITY], index: usize) -> u64 {
    let wanted = index * ASCII_BYTES_PER_WORD;
    let start = wanted.min(SHORT_ASCII_CAPACITY - ASCII_BYTES_PER_WORD);
    let word = bytes[start..]
        .first_chunk::<ASCII_BYTES_PER_WORD>()
        .expect("a whole word fits");
    u64::from_le_bytes(*word) >> ((wanted - start) as u32 * u8::BITS)
}

fn text_hasher(len: usize) -> rustc_hash::FxHasher {
    let mut hasher = rustc_hash::FxHasher::default();
    hasher.write_usize(len);
    hasher
}

/// The storage type supplies the units. The proven alphabet chooses the lane
/// width. ASCII pads its last word, Latin-1 and UTF-16 emit each tail unit.
fn hash_units<const LANES: usize, T: Copy + Into<u16>>(units: &[T]) -> TextHash {
    hash_words::<LANES, _>(units, |_| true).expect("all words accepted")
}

fn hash_words<const LANES: usize, T: Copy + Into<u16>>(
    units: &[T],
    accept: impl Fn(u64) -> bool,
) -> Option<TextHash> {
    const { assert!(LANES == ASCII_BYTES_PER_WORD || LANES == WIDE_UNITS_PER_WORD) };
    let bits = const { u64::BITS as usize / LANES };
    let mut hasher = text_hasher(units.len());
    let (words, rest) = units.as_chunks::<LANES>();
    let pack = |part: &[T]| {
        part.iter().rev().fold(0u64, |word, &unit| (word << bits) | u64::from(unit.into()))
    };
    let mut feed = |word| {
        if !accept(word) {
            return None;
        }
        hasher.write_u64(word);
        Some(())
    };
    for word in words {
        feed(pack(word))?;
    }
    if LANES == ASCII_BYTES_PER_WORD {
        if !rest.is_empty() {
            feed(pack(rest))?;
        }
    } else {
        rest.iter().for_each(|unit| hasher.write_u16((*unit).into()));
    }
    Some(fold(hasher.finish()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_key_preserves_units_and_hash_in_every_byte_lane() {
        for prefix in 0..=2 * super::ASCII_BYTES_PER_WORD {
            for suffix in 0..super::ASCII_BYTES_PER_WORD {
                for middle in ["", "\0", "\u{7f}", "\u{80}", "é", "λ", "😀"] {
                    let text = format!("{}{}{}", "a".repeat(prefix), middle, "z".repeat(suffix));
                    let wide: Vec<_> = text.encode_utf16().collect();
                    super::HashedUnits::with_text(&text, |key| {
                        assert!(key.units() == super::Units::Wide(&wide));
                        assert_eq!(key.hash(), super::Units::Wide(&wide).text_hash());
                        assert_eq!(matches!(key.units(), super::Units::Ascii(_)), text.is_ascii());
                    });
                }
            }
        }
    }

    /// ASCII text hashes as its UTF-16 units and its inline form do, at every inline length.
    #[test]
    fn ascii_and_wide_hashes_agree() {
        let text = "abcdefghijklmnopqrstuv";
        for len in 0..=text.len() {
            let ascii = &text.as_bytes()[..len];
            let wide: Vec<u16> = ascii.iter().map(|&byte| u16::from(byte)).collect();
            assert_eq!(
                super::Units::Ascii(ascii).text_hash(),
                super::Units::Wide(&wide).text_hash()
            );
            assert_eq!(
                super::str_text_hash(&text[..len]),
                super::Units::Ascii(ascii).text_hash()
            );
            let inline = super::JsString::from_text(&text[..len]);
            assert_eq!(
                inline.inline_text_hash(),
                Some(super::Units::Ascii(ascii).text_hash())
            );
        }
        let wide = "ключ-значение";
        let units: Vec<u16> = wide.encode_utf16().collect();
        assert_eq!(
            super::str_text_hash(wide),
            super::Units::Wide(&units).text_hash()
        );
    }

    /// Strings agree with their UTF-16 units across word edges, including split surrogate pairs.
    #[test]
    fn text_hash_agrees_across_utf16_word_boundaries() {
        for text in [
            "\0",
            "é",
            "Ā",
            "😀",
            "abc😀x",
            "abcd😀x",
            "abcdefg😀x",
            "abcdefgh😀x",
            "abcdefghijkl😀x",
            "a longer non-ASCII string with a split 😀 and \0",
        ] {
            let units: Vec<u16> = text.encode_utf16().collect();
            let expected = super::str_text_hash(text);
            assert_eq!(expected, super::Units::Wide(&units).text_hash(), "{text:?}");

            let bytes = units.iter().copied().map(u8::try_from).collect::<Result<Vec<_>, _>>();
            if let Ok(latin1) = bytes {
                assert_eq!(
                    expected,
                    super::Units::Latin1(&latin1).text_hash(),
                    "{text:?}"
                );
            }
        }
    }
}
