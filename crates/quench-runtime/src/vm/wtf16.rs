use std::cell::{OnceCell, UnsafeCell};
use std::hash::{Hash, Hasher};
use std::mem::MaybeUninit;
use std::ops::Range;
use std::rc::Rc;

use crate::unicode::{
    HIGH_SURROGATE_END, HIGH_SURROGATE_START, LOW_SURROGATE_END, LOW_SURROGATE_START,
};

mod append_buffer;
mod concat_all;
mod parts;
mod payload;
mod short_ascii;
pub(crate) use parts::{MAX_PARTS, MIN_PARTS, Part, Parts};
mod search;
pub(super) use concat_all::JsStringBuilder;
pub(crate) use search::{find_ascii, scans};
mod conversions;
mod host_text;
pub(crate) mod split;
mod text_hash;
pub(super) use text_hash::HashedUnits;
use append_buffer::{APPEND_BUFFER_MIN_UNITS, AppendBuffer};
use host_text::utf16_lossy;
pub(crate) use text_hash::{TextHash, ascii_text_hash, str_text_hash, table_hash};

mod flat_units;
mod host_string_interop;
mod rope_flattening;
mod string_concat;
mod string_constructors;
mod string_inner;
mod unit_access;
mod units;
pub use units::{Units, UnitsIter};

/// Bytes of text made on demand since the collector last took them. A string is charged its
/// flat bytes when allocated; text made later is charged here, so collections follow the
/// memory programs materialize.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MaterializedText {
    /// A string's own flat units, made by flattening: `JsString::flat_unit_bytes` counts them
    /// from now on, so the sweep that frees the string releases them from the payload ledger.
    pub(crate) units: usize,
    /// Text held beside the units (a wide string's host text, decoded text kept as UTF-8),
    /// which `flat_unit_bytes` never counts.
    pub(crate) beside: usize,
}

thread_local! {
    static MATERIALIZED: std::cell::Cell<MaterializedText> =
        const { std::cell::Cell::new(MaterializedText { units: 0, beside: 0 }) };
}

fn charge_materialized(change: impl FnOnce(&mut MaterializedText)) {
    MATERIALIZED.with(|total| {
        let mut text = total.get();
        change(&mut text);
        total.set(text);
    });
}

pub(crate) fn charge_materialized_units(bytes: usize) {
    charge_materialized(|text| text.units = text.units.saturating_add(bytes));
}

/// Charges `bytes` held beside a string's units, made on demand: as allocation weight only.
pub(crate) fn charge_materialized_beside(bytes: usize) {
    charge_materialized(|text| text.beside = text.beside.saturating_add(bytes));
}

/// Decoded text at least this many bytes long keeps its UTF-8 until its units are read
/// (`JsString::decoded`): file-sized text, which a reader either hands on whole (a source to
/// compile, data kept for later) or reads once to the end. A shorter string is more likely
/// read unit by unit soon, which would keep both forms.
const DEFERRED_DECODE_MIN_BYTES: usize = 64 << 10;

/// The most UTF-16 units one character encodes to.
const MAX_UNITS_PER_CHARACTER: usize = 2;
/// The units of a surrogate pair, which one character takes in UTF-16.
pub(super) const UNITS_PER_PAIR: usize = 2;
/// The first UTF-8 byte that is not a continuation byte, and the first lead byte of a four-byte
/// character.
const UTF8_LEAD_MIN: u8 = 0xC0;
const UTF8_FOUR_BYTE_LEAD_MIN: u8 = 0xF0;
/// The first unit whose UTF-8 encoding takes two bytes, and three bytes.
const TWO_BYTE_UTF8_MIN: u16 = 0x80;
#[cfg(test)]
const THREE_BYTE_UTF8_MIN: u16 = 0x800;
/// The bits that tell a surrogate unit from the other units.
#[cfg(test)]
const SURROGATE_CLASS_MASK: u16 = 0xF800;

/// The `length` UTF-16 units of `text`, written straight into their shared allocation.
fn wide_units(text: &str, length: usize) -> Rc<[u16]> {
    let mut storage = Rc::<[u16]>::new_uninit_slice(length);
    let output = Rc::get_mut(&mut storage).expect("a new allocation is unshared");
    if text.is_ascii() {
        // One byte per unit throughout: a plain widening copy.
        for (slot, &byte) in output.iter_mut().zip(text.as_bytes()) {
            slot.write(u16::from(byte));
        }
        assert_eq!(text.len(), length, "the text has the units counted for it");
        // SAFETY: every unit was written.
        return unsafe { storage.assume_init() };
    }
    let written = write_mixed_units(output, text);
    assert_eq!(written, length, "the text has the units counted for it");
    // SAFETY: every unit was written.
    unsafe { storage.assume_init() }
}

/// Writes the UTF-16 units of non-ASCII `text` into `output`, returning how many it wrote.
/// Source text is mostly ASCII: each ASCII run widens byte by byte, which the compiler
/// vectorizes, and only the other characters go through UTF-16 encoding (a 250 KB bundle's
/// text: 32 Ir per byte through `encode_utf16` alone).
fn write_mixed_units(output: &mut [MaybeUninit<u16>], text: &str) -> usize {
    let mut written = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let ascii = rest
            .bytes()
            .position(|byte| !byte.is_ascii())
            .unwrap_or(rest.len());
        let (run, tail) = rest.split_at(ascii);
        let slots = output
            .get_mut(written..written + run.len())
            .expect("the text has the units counted for it");
        for (slot, &byte) in slots.iter_mut().zip(run.as_bytes()) {
            slot.write(u16::from(byte));
        }
        written += run.len();
        let Some(character) = tail.chars().next() else {
            break;
        };
        let mut units = [0; MAX_UNITS_PER_CHARACTER];
        for &unit in character.encode_utf16(&mut units).iter() {
            output
                .get_mut(written)
                .expect("the text has the units counted for it")
                .write(unit);
            written += 1;
        }
        rest = &tail[character.len_utf8()..];
    }
    written
}

/// The number of UTF-16 units of `text`, counted from its bytes: each character has one
/// leading byte (a continuation byte is not one), and a four-byte character takes two units.
/// The same count as `text.encode_utf16().count()`, without encoding.
fn utf16_len(text: &str) -> usize {
    text.bytes()
        .map(|byte| {
            usize::from(byte.is_ascii() || byte >= UTF8_LEAD_MIN)
                + usize::from(byte >= UTF8_FOUR_BYTE_LEAD_MIN)
        })
        .sum()
}

/// `Units::utf8_len` of UTF-16 units, without decoding them: each unit counts as the bytes
/// of a character of its size (a surrogate as three, which a lone one's replacement character
/// is), and a high surrogate followed by a low one is a four-byte character, not two of three.
/// Both sums vectorize (a bundle's source: 31 Ir per unit through `decode_utf16`).
#[cfg(test)]
fn wide_utf8_len(units: &[u16]) -> usize {
    // Summed per block in 16-bit lanes, which vectorize, with surrogates only noted: the pair
    // scan runs only for text that has any (a 5.6 MB bundle: 99.7M Ir as one scalar pass
    // plus a pair window per unit).
    const BLOCK: usize = 256;
    let mut extra = 0usize;
    let mut surrogates = 0u16;
    for block in units.chunks(BLOCK) {
        let mut sum = 0u16;
        for &unit in block {
            sum += u16::from(unit >= TWO_BYTE_UTF8_MIN) + u16::from(unit >= THREE_BYTE_UTF8_MIN);
            surrogates |= u16::from(unit & SURROGATE_CLASS_MASK == HIGH_SURROGATE_START);
        }
        extra += usize::from(sum);
    }
    let pairs = if surrogates == 0 {
        0
    } else {
        units
            .windows(UNITS_PER_PAIR)
            .filter(|pair| {
                (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&pair[0])
                    && (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&pair[1])
            })
            .count()
    };
    units.len() + extra - UNITS_PER_PAIR * pairs
}

/// Text made on demand and not yet charged, which the caller now charges.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn take_materialized_text() -> MaterializedText {
    // Most allocations made no text: they read the ledger without writing it.
    MATERIALIZED.with(|total| {
        let text = total.get();
        if text != MaterializedText::default() {
            total.set(MaterializedText::default());
        }
        text
    })
}

/// Heap-owned JavaScript string. Its code units are authoritative: one byte each when every
/// unit is ASCII, UTF-16 otherwise. `host` is the explicit lossy Rust-text view used at
/// host/API boundaries; an ASCII string is its own host text.
pub struct JsString {
    repr: Repr,
}

/// Where a string's units live.
enum Repr {
    /// Flat ASCII text (`FlatUnits::Short` or `FlatUnits::Ascii`, never `Wide`) held by the
    /// string value itself: short text inline, longer text in one shared allocation of its
    /// bytes. An ASCII string is its own host text and is never a rope, so it needs nothing
    /// a record holds.
    Flat(FlatUnits),
    /// A rope, or wide units, whose host text is made on demand.
    Shared(Rc<JsStringInner>),
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<JsString>() == size_of::<FlatUnits>());

/// Flat code units. A string whose units are all ASCII is stored `Short` when they fit;
/// longer ASCII text is `Ascii`, or an `AsciiSlice` of another string's `Ascii` storage.
#[derive(Clone)]
#[repr(u8)]
pub enum FlatUnits {
    /// ASCII text held in the string's own allocation: most property names and tokens fit,
    /// and need no second allocation.
    Short(ShortAscii),
    Ascii(Rc<str>),
    /// Shared large ASCII text behind an indirection whose box drops as soon as strong refs hit 0.
    AsciiLeaf(Rc<Box<str>>),
    /// A run of longer ASCII storage, shared instead of copied, as V8's sliced strings are:
    /// taking the rest of a scanned text costs one small record, not a copy of the rest.
    AsciiSlice(Rc<AsciiSlice>),
    /// UTF-16 units, at least one of them non-ASCII: all-ASCII text is always stored narrow
    /// (`flat_units`, `flattened`), which the regexp subject relies on (`regexp_subject`).
    Wide(Rc<[u16]>),
    /// A run of longer `Wide` storage, shared instead of copied as `AsciiSlice` shares ASCII
    /// storage. Its units may all be ASCII (the tail of a text whose only wide units lie
    /// before it), so, like `Wide`, it is never taken to be ASCII.
    WideSlice(Rc<WideSlice>),
    /// The first `length` units of an ASCII append buffer (`AppendBuffer`): text built by
    /// appends, which later appends extend in place past this string's end.
    AsciiPrefix(Rc<AppendBuffer<u8>>, u32),
    /// The first `length` units of a UTF-16 append buffer. As with `WideSlice`, its units
    /// may all be ASCII (a wide slice's text appended to), so it is never taken to be ASCII.
    WidePrefix(Rc<AppendBuffer<u16>>, u32),
    /// Parts not yet written out (`parts`); held by a string record only (`Heap::record_units`).
    Parts(Parts),
    /// Latin-1 units: one byte per unit, each at most U+00FF, with at least one unit at or past
    /// U+0080 (text that is all ASCII is `Short` or `Ascii`). Never held by a string record:
    /// it is shared, so its host text can be cached beside it, as `Wide` is.
    Latin1(Rc<[u8]>),
    /// The first `length` units of a Latin-1 append buffer, as `AsciiPrefix` is for ASCII.
    Latin1Prefix(Rc<AppendBuffer<u8>>, u32),
}

/// The units `range` of shared `Wide` storage; never a slice of a slice.
pub(crate) struct WideSlice {
    units: Rc<[u16]>,
    range: Range<usize>,
}

/// Units below which a run of wide storage is copied into its canonical form instead of
/// shared (`FlatUnits::run`): a short run costs less to copy than a slice record and the
/// storage it would keep alive, and copying narrows it when it is ASCII. V8's sliced
/// strings start at 13 characters; a slice record here is two words past its count header.
const WIDE_SLICE_MIN_UNITS: usize = 32;

/// Owned handle re-exported from `flat_units`.
pub(crate) use flat_units::AsciiText;

/// The bytes `range` of shared ASCII storage; never shorter than `SHORT_ASCII_CAPACITY`
/// allows inline, and never a slice of a slice.
pub(crate) struct AsciiSlice {
    text: AsciiText,
    range: Range<usize>,
}

/// ASCII text of at most `SHORT_ASCII_CAPACITY` bytes, stored inline.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct ShortAscii {
    length: u8,
    bytes: [u8; SHORT_ASCII_CAPACITY],
}

#[quench_macros::test_visible]
/// `FlatUnits` is three words: a shared variant's tag word, then its pointer and length.
/// `Short` fills them, less its own tag and `ShortAscii::length`.
pub(crate) const SHORT_ASCII_CAPACITY: usize = 3 * size_of::<usize>() - 2;
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<FlatUnits>() == 3 * size_of::<usize>());

fn is_ascii_unit(unit: u16) -> bool {
    unit < TWO_BYTE_UTF8_MIN
}

/// The largest unit a one-byte (Latin-1) form holds.
const LATIN1_MAX_UNIT: u16 = 0xFF;

/// `units` in their canonical storage: ASCII, else Latin-1 when every unit is at most U+00FF,
/// else UTF-16.
fn flat_units(units: &[u16]) -> FlatUnits {
    if units.iter().all(|unit| is_ascii_unit(*unit)) {
        FlatUnits::ascii_with(units.len(), |bytes| {
            for (byte, unit) in bytes.iter_mut().zip(units) {
                byte.write(*unit as u8);
            }
        })
    } else if units.iter().all(|unit| *unit <= LATIN1_MAX_UNIT) {
        FlatUnits::Latin1(units.iter().map(|unit| *unit as u8).collect())
    } else {
        FlatUnits::Wide(Rc::from(units))
    }
}

/// `bytes`, one Latin-1 unit each, in canonical storage: ASCII text as ASCII, else Latin-1.
fn latin1_units(bytes: &[u8]) -> FlatUnits {
    if bytes.is_ascii() {
        return FlatUnits::ascii_with(bytes.len(), |output| {
            output.write_copy_of_slice(bytes);
        });
    }
    FlatUnits::Latin1(Rc::from(bytes))
}

/// The canonical storage of non-ASCII `text`: Latin-1 when every character is at most U+00FF
/// (one unit each), else UTF-16.
fn non_ascii_text_units(text: &str) -> FlatUnits {
    if text
        .chars()
        .all(|character| u32::from(character) <= u32::from(LATIN1_MAX_UNIT))
    {
        return FlatUnits::Latin1(
            text.chars()
                .map(|character| character as u32 as u8)
                .collect(),
        );
    }
    FlatUnits::Wide(wide_units(text, text.encode_utf16().count()))
}

/// Latin-1 `bytes` as host text: each unit is the character of its value.
pub(super) fn latin1_text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

/// A string is a rope until its units are first read; flattening then releases the halves, so
/// the text is held once.
struct JsStringInner {
    /// Within `MAX_STRING_UNITS`, so a `u32`; with `ascii` it fills one word.
    length: u32,
    /// Every unit is ASCII; known at construction, before a rope flattens.
    ascii: bool,
    /// Every unit is at most U+00FF, so the flat form is one byte per unit (`Latin1` or ASCII).
    narrow: bool,
    /// The low half of the units' text hash, made nonzero, once an equality compare
    /// computed it; zero before. Two strings whose halves differ have different units, so
    /// a compare of strings compared before decides inequality without reading units. In
    /// the first word's padding beside `length` and `ascii`.
    compare_hash: std::cell::Cell<u16>,
    /// Unit reads a long rope answered by walking its halves (`JsString::unit_at`) before
    /// it is made flat; in the first word's last padding byte.
    rope_reads: std::cell::Cell<u8>,
    flat: OnceCell<FlatUnits>,
    /// What the string holds beside its units, behind one word: see `Aside`. Mutated only
    /// through the methods below, which keep a `Host` in place once made.
    aside: UnsafeCell<Option<Rc<Aside>>>,
}

/// A string's rarely present parts, which never coexist: the concatenated halves, present
/// exactly while a rope's `flat` is unset, and a `Wide` string's host text, made after
/// flattening or, for decoded text (`JsStringInner::decoded`), before it (an ASCII string's
/// units are its host text). Sharing one word keeps a flat string's allocation small.
enum Aside {
    Rope(Rc<JsStringInner>, Rc<JsStringInner>),
    Host(Rc<str>),
}

/// A length in units as stored; every string is within `MAX_STRING_UNITS`.
fn stored_length(length: usize) -> u32 {
    u32::try_from(length).expect("a string's length is within MAX_STRING_UNITS")
}

/// Ropes at least this long answer their first `ROPE_WALK_READS` unit reads by walking
/// their halves (`JsString::unit_at`); a shorter one costs less to copy than to walk.
const ROPE_WALK_MIN_UNITS: usize = 4096;
const ROPE_WALK_READS: u8 = 8;

/// The largest reused buffer `JsString::with_ascii_rope_bytes` keeps between reads.
const ROPE_BYTES_KEPT: usize = 64 << 10;
/// The reads `JsString::with_ascii_rope_bytes` gathers a rope's bytes for before making it flat (TOD-2313).
const ROPE_GATHER_READS: u8 = 32;

/// Concatenation copies a piece at most this long into its flat neighbor instead of making a
/// rope node: a node and the separate halves it keeps alive cost more than copying a short
/// piece, and a rope's leaves then hold at least this many units each.
pub(crate) const ROPE_LEAF_MAX_UNITS: usize = 512;
/// A flat string at most this long prepended to a rope joins the rope's flat left leaf by
/// copy (`JsString::push_js_string`). Each copy takes the whole prefix, so the bound is the
/// most a prepend copies: from 8192,
/// pdfjs 12.67G -> 9.42G instructions with max RSS 84.8 -> 86.8 MB, and web-ssr's built
/// text 89.8 -> 100.9 MB (Bun without its JIT: 88.8 and 124.3 MB; 512 saved 2% more on
/// pdfjs for 3.5 MB more on web-ssr; JetStream, Linux x86_64, 2026-10-19).
const FLAT_PREFIX_MAX_UNITS: usize = 2048;

/// Flat UTF-16 strings retain the existing Node-compatible length policy.
/// V8's public String::kMaxLength on the supported 64-bit host is this limit;
/// Node exposes it as buffer.constants.MAX_STRING_LENGTH.
pub const MAX_STRING_UNITS: usize = 536_870_888;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StringBuildError {
    InvalidLength,
    Allocation,
}

fn checked_string_length(current: usize, additional: usize) -> Result<usize, StringBuildError> {
    current
        .checked_add(additional)
        .filter(|length| *length <= MAX_STRING_UNITS)
        .ok_or(StringBuildError::InvalidLength)
}

impl PartialEq for JsString {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn eq(&self, other: &Self) -> bool {
        if let (Repr::Flat(FlatUnits::Short(left)), Repr::Flat(FlatUnits::Short(right))) =
            (&self.repr, &other.repr)
        {
            // Inline text pads its unused bytes with zero, so whole records compare.
            return left.length == right.length && left.bytes == right.bytes;
        }
        self.equal_units(other)
    }
}

impl JsString {
    /// Keep content comparison out of short inline-string callers. Different lengths
    /// differ without flattening a rope or reading its units.
    #[inline(never)]
    fn equal_units(&self, other: &Self) -> bool {
        if self.len() != other.len() {
            return false;
        }
        // Shared text: one allocation is equal to itself, and ASCII ropes compare across leaf
        // cursors without flattening or reading identical shared leaf slices twice.
        if let (Repr::Shared(left), Repr::Shared(right)) = (&self.repr, &other.repr)
            && Rc::ptr_eq(left, right)
        {
            return true;
        }
        if (self.is_unflattened_ascii_rope() || other.is_unflattened_ascii_rope())
            && let Some(equal) = text_hash::ascii_equal_without_flatten(self, other)
        {
            return equal;
        }
        if let (Repr::Shared(left), Repr::Shared(right)) = (&self.repr, &other.repr)
            && self.compare_hash(left) != other.compare_hash(right)
        {
            return false;
        }
        self.read_units(|left| other.read_units(|right| left == right))
    }

    /// `JsStringInner::compare_hash` of this string's shared text `inner`, made on first use.
    fn compare_hash(&self, inner: &JsStringInner) -> u16 {
        let cached = inner.compare_hash.get();
        if cached != 0 {
            return cached;
        }
        let raw = self
            .ascii_rope_text_hash()
            .unwrap_or_else(|| self.read_units(|units| units.text_hash()));
        let hash = (raw as u16) | 1;
        inner.compare_hash.set(hash);
        hash
    }
}

impl Eq for JsString {}

impl Hash for JsString {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u32(self.units().text_hash());
    }
}

#[cfg(test)]
mod tests;
