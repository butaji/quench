use std::mem::MaybeUninit;
use std::borrow::Cow;
use std::cell::{OnceCell, UnsafeCell};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use crate::unicode::{HIGH_SURROGATE_END, HIGH_SURROGATE_START, LOW_SURROGATE_END, LOW_SURROGATE_START};

mod append_buffer;
mod short_ascii;
pub mod native_string;
mod concat_all;
mod parts;
mod payload;
pub(crate) use parts::{Part, Parts, MAX_PARTS, MIN_PARTS};
mod search;
pub(crate) use search::scans;
pub(super) use concat_all::JsStringBuilder;
pub(crate) mod split;
mod text_hash;
mod conversions;
mod host_text;
use host_text::utf16_lossy;
pub(crate) use text_hash::{str_text_hash, table_hash, TextHash};
use append_buffer::{AppendBuffer, APPEND_BUFFER_MIN_UNITS};

mod rope_flattening;
mod host_string_interop;
mod string_constructors;
mod unit_access;
mod string_concat;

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

fn charge_materialized_units(bytes: usize) {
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
const UNITS_PER_PAIR: usize = 2;
/// The first UTF-8 byte that is not a continuation byte, and the first lead byte of a four-byte
/// character.
const UTF8_LEAD_MIN: u8 = 0xC0;
const UTF8_FOUR_BYTE_LEAD_MIN: u8 = 0xF0;
/// The first unit whose UTF-8 encoding takes two bytes, and three bytes.
const TWO_BYTE_UTF8_MIN: u16 = 0x80;
const THREE_BYTE_UTF8_MIN: u16 = 0x800;
/// The bits that tell a surrogate unit from the other units.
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
    // Source text is mostly ASCII: each ASCII run widens byte by byte, which the compiler
    // vectorizes, and only the other characters go through UTF-16 encoding (a 250 KB bundle's
    // text: 32 Ir per byte through `encode_utf16` alone).
    let mut written = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let ascii = rest.bytes().position(|byte| !byte.is_ascii()).unwrap_or(rest.len());
        let (run, tail) = rest.split_at(ascii);
        let slots = output.get_mut(written..written + run.len()).expect("the text has the units counted for it");
        for (slot, &byte) in slots.iter_mut().zip(run.as_bytes()) {
            slot.write(u16::from(byte));
        }
        written += run.len();
        let Some(character) = tail.chars().next() else { break };
        let mut units = [0; MAX_UNITS_PER_CHARACTER];
        for &unit in character.encode_utf16(&mut units).iter() {
            output.get_mut(written).expect("the text has the units counted for it").write(unit);
            written += 1;
        }
        rest = &tail[character.len_utf8()..];
    }
    assert_eq!(written, length, "the text has the units counted for it");
    // SAFETY: every unit was written.
    unsafe { storage.assume_init() }
}

/// The number of UTF-16 units of `text`, counted from its bytes: each character has one
/// leading byte (a continuation byte is not one), and a four-byte character takes two units.
/// The same count as `text.encode_utf16().count()`, without encoding.
fn utf16_len(text: &str) -> usize {
    text.bytes()
        .map(|byte| usize::from(byte.is_ascii() || byte >= UTF8_LEAD_MIN) + usize::from(byte >= UTF8_FOUR_BYTE_LEAD_MIN))
        .sum()
}

/// `Units::utf8_len` of UTF-16 units, without decoding them: each unit counts as the bytes
/// of a character of its size (a surrogate as three, which a lone one's replacement character
/// is), and a high surrogate followed by a low one is a four-byte character, not two of three.
/// Both sums vectorize (a bundle's source: 31 Ir per unit through `decode_utf16`).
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
        units.windows(UNITS_PER_PAIR)
            .filter(|pair| (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&pair[0]) && (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&pair[1]))
            .count()
    };
    units.len() + extra - UNITS_PER_PAIR * pairs
}

/// Text made on demand and not yet charged, which the caller now charges.
#[inline(always)]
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
    Short(ShortAscii) = native_string::TAG_SHORT,
    Ascii(Rc<str>) = native_string::TAG_ASCII,
    /// A run of longer ASCII storage, shared instead of copied, as V8's sliced strings are:
    /// taking the rest of a scanned text costs one small record, not a copy of the rest.
    AsciiSlice(Rc<AsciiSlice>),
    /// UTF-16 units, at least one of them non-ASCII: all-ASCII text is always stored narrow
    /// (`flat_units`, `flattened`), which the regexp subject relies on (`regexp_subject`).
    Wide(Rc<[u16]>) = native_string::TAG_WIDE,
    /// A run of longer `Wide` storage, shared instead of copied as `AsciiSlice` shares ASCII
    /// storage. Its units may all be ASCII (the tail of a text whose only wide units lie
    /// before it), so, like `Wide`, it is never taken to be ASCII.
    WideSlice(Rc<WideSlice>),
    /// The first `length` units of an ASCII append buffer (`AppendBuffer`): text built by
    /// appends, which later appends extend in place past this string's end.
    AsciiPrefix(Rc<AppendBuffer<u8>>, u32) = native_string::TAG_ASCII_PREFIX,
    /// The first `length` units of a UTF-16 append buffer. As with `WideSlice`, its units
    /// may all be ASCII (a wide slice's text appended to), so it is never taken to be ASCII.
    WidePrefix(Rc<AppendBuffer<u16>>, u32),
    /// Parts not yet written out (`parts`); held by a string record only (`Heap::written_out_string`).
    Parts(Parts),
    /// Latin-1 units: one byte per unit, each at most U+00FF, with at least one unit at or past
    /// U+0080 (text that is all ASCII is `Short` or `Ascii`). Never held by a string record:
    /// it is shared, so its host text can be cached beside it, as `Wide` is.
    Latin1(Rc<[u8]>) = native_string::TAG_LATIN1,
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

/// The bytes `range` of shared ASCII storage; never shorter than `SHORT_ASCII_CAPACITY`
/// allows inline, and never a slice of a slice.
pub(crate) struct AsciiSlice {
    text: Rc<str>,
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

impl FlatUnits {
    /// ASCII `text` in its canonical storage.
    fn ascii(text: &str) -> Self {
        debug_assert!(text.is_ascii());
        Self::ascii_with(text.len(), |bytes| {
            bytes.write_copy_of_slice(text.as_bytes());
        })
    }

    /// The canonical storage of `length` ASCII bytes that `fill` writes in place: short text
    /// inline, longer text straight into its shared allocation, with no staging copy or
    /// zeroing. `fill` must write every byte of the slice it is given.
    fn ascii_with(length: usize, fill: impl FnOnce(&mut [MaybeUninit<u8>])) -> Self {
        if length <= SHORT_ASCII_CAPACITY {
            let mut bytes = [0u8; SHORT_ASCII_CAPACITY];
            // SAFETY: `MaybeUninit<u8>` and `u8` share a layout, every byte starts initialized, and
            // `fill` writes only bytes, so the array stays initialized: no per-byte `assume_init` copy.
            fill(unsafe { &mut *(&raw mut bytes[..length] as *mut [MaybeUninit<u8>]) });
            debug_assert!(bytes.is_ascii());
            return Self::Short(ShortAscii {
                length: length as u8,
                bytes,
            });
        }
        let mut storage = Rc::<[u8]>::new_uninit_slice(length);
        fill(Rc::get_mut(&mut storage).expect("a new allocation is unshared"));
        // SAFETY: `fill` wrote every byte.
        let storage = unsafe { storage.assume_init() };
        debug_assert!(storage.is_ascii());
        // SAFETY: `str` and `[u8]` share a layout, and ASCII bytes are UTF-8.
        Self::Ascii(unsafe { Rc::from_raw(Rc::into_raw(storage) as *const str) })
    }

    /// The storage of `length` Latin-1 units that `fill` writes in place, one allocation with no
    /// staging copy. The caller ensures the text holds a unit past U+007F, so it is canonical
    /// Latin-1; `fill` must write every byte it is given.
    fn latin1_with(length: usize, fill: impl FnOnce(&mut [MaybeUninit<u8>])) -> Self {
        let mut storage = Rc::<[u8]>::new_uninit_slice(length);
        fill(Rc::get_mut(&mut storage).expect("a new allocation is unshared"));
        // SAFETY: `fill` wrote every byte.
        Self::Latin1(unsafe { storage.assume_init() })
    }

    /// The number of units, read from the representation without making a view.
    #[inline]
    fn len(&self) -> usize {
        match self {
            Self::Short(text) => usize::from(text.length),
            Self::Ascii(text) => text.len(),
            Self::AsciiSlice(slice) => slice.range.len(),
            Self::Wide(units) => units.len(),
            Self::WideSlice(slice) => slice.range.len(),
            Self::AsciiPrefix(_, length) | Self::WidePrefix(_, length) | Self::Latin1Prefix(_, length) => *length as usize,
            Self::Latin1(units) => units.len(),
            Self::Parts(_) => parts::not_written_out(),
        }
    }

    /// The unit at `index`, read from the representation without making a view.
    #[inline(always)]
    pub(crate) fn unit(&self, index: usize) -> Option<u16> {
        match self {
            Self::Short(text) => text.as_str().as_bytes().get(index).map(|byte| u16::from(*byte)),
            Self::Ascii(text) => text.as_bytes().get(index).map(|byte| u16::from(*byte)),
            Self::AsciiSlice(slice) => (index < slice.range.len())
                .then(|| u16::from(slice.text.as_bytes()[slice.range.start + index])),
            Self::Wide(units) => units.get(index).copied(),
            Self::WideSlice(slice) => (index < slice.range.len())
                .then(|| slice.units[slice.range.start + index]),
            Self::AsciiPrefix(buffer, length) => buffer.prefix(*length).get(index).map(|byte| u16::from(*byte)),
            Self::WidePrefix(buffer, length) => buffer.prefix(*length).get(index).copied(),
            Self::Latin1(units) => units.get(index).map(|byte| u16::from(*byte)),
            Self::Latin1Prefix(buffer, length) => buffer.prefix(*length).get(index).map(|byte| u16::from(*byte)),
            Self::Parts(_) => parts::not_written_out(),
        }
    }

    #[inline(always)] pub fn view(&self) -> Units<'_> {
        match self {
            Self::Short(text) => Units::Ascii(text.as_str().as_bytes()),
            Self::Ascii(_) | Self::AsciiSlice(_) => {
                let (text, range) = self.shared_ascii().expect("shared ASCII storage");
                Units::Ascii(&text.as_bytes()[range])
            }
            Self::Wide(units) => Units::Wide(units),
            Self::WideSlice(slice) => Units::Wide(&slice.units[slice.range.clone()]),
            Self::AsciiPrefix(buffer, length) => Units::Ascii(buffer.prefix(*length)),
            Self::WidePrefix(buffer, length) => Units::Wide(buffer.prefix(*length)),
            Self::Latin1(units) => Units::Latin1(units),
            Self::Latin1Prefix(buffer, length) => Units::Latin1(buffer.prefix(*length)),
            Self::Parts(_) => parts::not_written_out(),
        }
    }

    /// The number of units of ASCII text read in place, `None` for wide or unwritten text:
    /// one match where `is_ascii` and `len` are two.
    #[inline(always)]
    pub(crate) fn ascii_len(&self) -> Option<usize> {
        match self {
            Self::Short(text) => Some(usize::from(text.length)),
            Self::Ascii(text) => Some(text.len()),
            Self::AsciiSlice(slice) => Some(slice.range.len()),
            Self::AsciiPrefix(_, length) => Some(*length as usize),
            Self::Wide(_) | Self::WideSlice(_) | Self::WidePrefix(..) | Self::Latin1(_) | Self::Latin1Prefix(..) | Self::Parts(_) => None,
        }
    }

    /// Whether the units are known to be ASCII; a wide slice may be, but is not known to be.
    #[inline] pub(crate) fn is_ascii(&self) -> bool {
        !matches!(self, Self::Wide(_) | Self::WideSlice(_) | Self::WidePrefix(..) | Self::Latin1(_) | Self::Latin1Prefix(..))
    }

    /// Whether every unit is at most U+00FF, so the units fit one byte each. Known from the
    /// form: a wide form may hold narrow units too, which it does not claim.
    #[inline] pub(crate) fn is_narrow(&self) -> bool {
        matches!(self, Self::Short(_) | Self::Ascii(_) | Self::AsciiSlice(_) | Self::AsciiPrefix(..) | Self::Latin1(_) | Self::Latin1Prefix(..))
    }

    /// The shared wide storage these units view and the units they cover.
    fn shared_wide(&self) -> Option<(&Rc<[u16]>, Range<usize>)> {
        match self {
            Self::Wide(units) => Some((units, 0..units.len())),
            Self::WideSlice(slice) => Some((&slice.units, slice.range.clone())),
            Self::Short(_) | Self::Ascii(_) | Self::AsciiSlice(_) | Self::AsciiPrefix(..) | Self::WidePrefix(..) | Self::Latin1(_) | Self::Latin1Prefix(..) | Self::Parts(_) => None,
        }
    }

    /// The text of ASCII units read in place; `None` for wide or unwritten text.
    pub(crate) fn ascii_str(&self) -> Option<&str> {
        Some(match self {
            Self::Short(text) => text.as_str(),
            Self::Ascii(text) => text,
            Self::AsciiSlice(slice) => &slice.text[slice.range.clone()],
            // SAFETY: an ASCII buffer holds only ASCII bytes, which are UTF-8.
            Self::AsciiPrefix(buffer, length) => unsafe { std::str::from_utf8_unchecked(buffer.prefix(*length)) },
            Self::Wide(_) | Self::WideSlice(_) | Self::WidePrefix(..) | Self::Latin1(_) | Self::Latin1Prefix(..) | Self::Parts(_) => return None,
        })
    }

    /// The shared ASCII storage these units view and the bytes they cover.
    pub(crate) fn shared_ascii(&self) -> Option<(&Rc<str>, Range<usize>)> {
        match self {
            Self::Ascii(text) => Some((text, 0..text.len())),
            Self::AsciiSlice(slice) => Some((&slice.text, slice.range.clone())),
            Self::Short(_) | Self::Wide(_) | Self::WideSlice(_) | Self::AsciiPrefix(..) | Self::WidePrefix(..) | Self::Latin1(_) | Self::Latin1Prefix(..) | Self::Parts(_) => None,
        }
    }

    /// The string of these units' `range`, as `JsString::substring`.
    pub(crate) fn substring(&self, range: Range<usize>) -> JsString {
        JsString::from_flat(self.run(range))
    }

    /// The units `range` of these, sharing ASCII storage when the run is too long to hold
    /// inline. `range` must lie within the units.
    fn run(&self, range: Range<usize>) -> Self {
        if range.len() > SHORT_ASCII_CAPACITY
            && let Some((text, own)) = self.shared_ascii()
        {
            if range.len() == own.len() {
                return self.clone();
            }
            return Self::AsciiSlice(Rc::new(AsciiSlice {
                text: Rc::clone(text),
                range: own.start + range.start..own.start + range.end,
            }));
        }
        if range.len() >= WIDE_SLICE_MIN_UNITS
            && let Some((units, own)) = self.shared_wide()
        {
            if range.len() == own.len() {
                return self.clone();
            }
            return Self::WideSlice(Rc::new(WideSlice {
                units: Rc::clone(units),
                range: own.start + range.start..own.start + range.end,
            }));
        }
        match self.view().slice(range) {
            // SAFETY: ASCII units are UTF-8.
            Units::Ascii(bytes) => Self::ascii(unsafe { std::str::from_utf8_unchecked(bytes) }),
            Units::Latin1(bytes) => latin1_units(bytes),
            Units::Wide(units) => flat_units(units),
        }
    }

    pub(crate) fn same_storage(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ascii(left), Self::Ascii(right)) => Rc::ptr_eq(left, right),
            (Self::AsciiSlice(left), Self::AsciiSlice(right)) => Rc::ptr_eq(left, right),
            (Self::Wide(left), Self::Wide(right)) => Rc::ptr_eq(left, right),
            (Self::Latin1(left), Self::Latin1(right)) => Rc::ptr_eq(left, right),
            (Self::WideSlice(left), Self::WideSlice(right)) => Rc::ptr_eq(left, right),
            _ => self.same_prefix_storage(other),
        }
    }

    /// Whether two prefixes share their storage and cover the same length.
    fn same_prefix_storage(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Latin1Prefix(left, left_length), Self::Latin1Prefix(right, right_length)) => {
                Rc::ptr_eq(left, right) && left_length == right_length
            }
            (Self::AsciiPrefix(left, left_length), Self::AsciiPrefix(right, right_length)) => {
                Rc::ptr_eq(left, right) && left_length == right_length
            }
            (Self::WidePrefix(left, left_length), Self::WidePrefix(right, right_length)) => {
                Rc::ptr_eq(left, right) && left_length == right_length
            }
            _ => false,
        }
    }
}

/// A borrowed run of a string's code units.
#[derive(Clone, Copy)]
pub enum Units<'a> {
    /// ASCII units: bytes that are UTF-8 as they stand.
    Ascii(&'a [u8]),
    /// Latin-1 units: one byte per unit, which is the unit's value, not UTF-8.
    Latin1(&'a [u8]),
    Wide(&'a [u16]),
}

impl<'a> Units<'a> {
    pub fn len(self) -> usize {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => bytes.len(),
            Self::Wide(units) => units.len(),
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        self.len() == 0
    }

    pub(crate) fn get(self, index: usize) -> Option<u16> {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => bytes.get(index).map(|byte| u16::from(*byte)),
            Self::Wide(units) => units.get(index).copied(),
        }
    }

    /// The unit at `index`; panics past the end, as slice indexing does.
    pub(crate) fn at(self, index: usize) -> u16 {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => u16::from(bytes[index]),
            Self::Wide(units) => units[index],
        }
    }

    pub fn iter(self) -> UnitsIter<'a> {
        match self {
            Self::Ascii(bytes) => UnitsIter::Ascii(bytes.iter()),
            Self::Latin1(bytes) => UnitsIter::Latin1(bytes.iter()),
            Self::Wide(units) => UnitsIter::Wide(units.iter()),
        }
    }

    /// The units in `range`; panics on an out-of-bounds range, as slice indexing does.
    pub(crate) fn slice(self, range: Range<usize>) -> Self {
        match self {
            Self::Ascii(bytes) => Self::Ascii(&bytes[range]),
            Self::Latin1(bytes) => Self::Latin1(&bytes[range]),
            Self::Wide(units) => Self::Wide(&units[range]),
        }
    }

    pub fn get_range(self, range: Range<usize>) -> Option<Self> {
        match self {
            Self::Ascii(bytes) => bytes.get(range).map(Self::Ascii),
            Self::Latin1(bytes) => bytes.get(range).map(Self::Latin1),
            Self::Wide(units) => units.get(range).map(Self::Wide),
        }
    }

    pub(crate) fn to_vec(self) -> Vec<u16> {
        self.iter().collect()
    }

    /// These units' UTF-8 encoding, each lone surrogate encoded as the replacement character
    /// (`utf8_len` counts it): an ASCII run's bytes as they are stored.
    pub(crate) fn to_utf8(self) -> Vec<u8> {
        match self {
            Self::Ascii(bytes) => bytes.to_vec(),
            Self::Latin1(bytes) => latin1_text(bytes).into_bytes(),
            Self::Wide(units) => utf16_lossy(units).into_bytes(),
        }
    }

    /// The length of these units' UTF-8 encoding, each lone surrogate encoded as the
    /// replacement character, as V8's `String::Utf8Length` counts it: an ASCII run's length,
    /// or a wide run's code points summed without copying the units.
    pub(crate) fn utf8_len(self) -> usize {
        match self {
            Self::Ascii(bytes) => bytes.len(),
            Self::Latin1(bytes) => bytes.iter().map(|byte| char::from(*byte).len_utf8()).sum(),
            Self::Wide(units) => char::decode_utf16(units.iter().copied())
                .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER).len_utf8())
                .sum(),
        }
    }

    /// The units as UTF-16, borrowed when they already are.
    pub(crate) fn wide(self) -> Cow<'a, [u16]> {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => Cow::Owned(bytes.iter().map(|byte| u16::from(*byte)).collect()),
            Self::Wide(units) => Cow::Borrowed(units),
        }
    }

    pub(crate) fn extend_into(self, output: &mut Vec<u16>) {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => output.extend(bytes.iter().map(|byte| u16::from(*byte))),
            Self::Wide(units) => output.extend_from_slice(units),
        }
    }

    pub(crate) fn starts_with(self, prefix: Units<'_>) -> bool {
        prefix.len() <= self.len() && self.slice(0..prefix.len()) == prefix
    }

}

impl PartialEq for Units<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Ascii(left) | Self::Latin1(left), Self::Ascii(right) | Self::Latin1(right)) => left == right,
            (Self::Wide(left), Self::Wide(right)) => left == right,
            (left, right) => left.len() == right.len() && left.iter().eq(right.iter()),
        }
    }
}

impl Eq for Units<'_> {}

impl PartialEq<[u16]> for Units<'_> {
    fn eq(&self, other: &[u16]) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter().copied())
    }
}

impl<const N: usize> PartialEq<[u16; N]> for Units<'_> {
    fn eq(&self, other: &[u16; N]) -> bool {
        *self == other[..]
    }
}

impl PartialEq<&[u16]> for Units<'_> {
    fn eq(&self, other: &&[u16]) -> bool {
        *self == **other
    }
}

impl<const N: usize> PartialEq<&[u16; N]> for Units<'_> {
    fn eq(&self, other: &&[u16; N]) -> bool {
        *self == other[..]
    }
}

impl PartialEq<Vec<u16>> for Units<'_> {
    fn eq(&self, other: &Vec<u16>) -> bool {
        *self == other[..]
    }
}

impl Ord for Units<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (*self, *other) {
            (Self::Ascii(left) | Self::Latin1(left), Self::Ascii(right) | Self::Latin1(right)) => left.cmp(right),
            (Self::Wide(left), Self::Wide(right)) => left.cmp(right),
            (left, right) => left.iter().cmp(right.iter()),
        }
    }
}

impl PartialOrd for Units<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Debug for Units<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.iter()).finish()
    }
}

#[derive(Clone)]
pub enum UnitsIter<'a> {
    Ascii(std::slice::Iter<'a, u8>),
    Latin1(std::slice::Iter<'a, u8>),
    Wide(std::slice::Iter<'a, u16>),
}

impl Iterator for UnitsIter<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => bytes.next().map(|byte| u16::from(*byte)),
            Self::Wide(units) => units.next().copied(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => bytes.size_hint(),
            Self::Wide(units) => units.size_hint(),
        }
    }
}

impl DoubleEndedIterator for UnitsIter<'_> {
    fn next_back(&mut self) -> Option<u16> {
        match self {
            Self::Ascii(bytes) | Self::Latin1(bytes) => bytes.next_back().map(|byte| u16::from(*byte)),
            Self::Wide(units) => units.next_back().copied(),
        }
    }
}

impl ExactSizeIterator for UnitsIter<'_> {}

fn is_ascii_unit(unit: u16) -> bool {
    unit < 0x80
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
    if text.chars().all(|character| u32::from(character) <= u32::from(LATIN1_MAX_UNIT)) {
        return FlatUnits::Latin1(text.chars().map(|character| character as u32 as u8).collect());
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

impl JsStringInner {
    fn flat(units: FlatUnits) -> Self {
        let (length, ascii, narrow) = (units.view().len(), units.is_ascii(), units.is_narrow());
        Self {
            length: stored_length(length),
            ascii,
            narrow,
            compare_hash: std::cell::Cell::new(0),
            rope_reads: std::cell::Cell::new(0),
            flat: OnceCell::from(units),
            aside: UnsafeCell::new(None),
        }
    }

    /// Non-ASCII text of `length` units held as the UTF-8 `host` it was decoded from: its
    /// units are made from it when first read (`JsString::flattened`), and its host text
    /// needs no transcoding. UTF-8 text holds no lone surrogate, so the host text gives back
    /// exactly the units `host_string` would make from them.
    fn decoded(host: Rc<str>, length: usize) -> Self {
        Self {
            length: stored_length(length),
            ascii: false,
            narrow: false,
            compare_hash: std::cell::Cell::new(0),
            rope_reads: std::cell::Cell::new(0),
            flat: OnceCell::new(),
            aside: UnsafeCell::new(Some(Rc::new(Aside::Host(host)))),
        }
    }

    /// The host text of decoded text whose units are not made yet (`decoded`).
    fn unflattened_host(&self) -> Option<&str> {
        if self.flat.get().is_some() {
            return None;
        }
        self.cached_host()
    }

    fn concat(left: Rc<Self>, right: Rc<Self>) -> Self {
        Self {
            length: left.length.saturating_add(right.length),
            ascii: left.ascii && right.ascii,
            narrow: left.narrow && right.narrow,
            compare_hash: std::cell::Cell::new(0),
            rope_reads: std::cell::Cell::new(0),
            flat: OnceCell::new(),
            aside: UnsafeCell::new(Some(Rc::new(Aside::Rope(left, right)))),
        }
    }

    /// The halves of a string that is still a rope.
    fn halves(&self) -> Option<(Rc<Self>, Rc<Self>)> {
        // SAFETY: a shared read; the slot is written only while no reference into it is live
        // (`release_halves` and `host`'s first write below).
        match unsafe { (*self.aside.get()).as_deref() } {
            Some(Aside::Rope(left, right)) => Some((left.clone(), right.clone())),
            Some(Aside::Host(_)) | None => None,
        }
    }

    /// Drops the halves once the units are flat.
    fn release_halves(&self) {
        // SAFETY: while the string is a rope nothing borrows into the slot (`halves` clones),
        // and no host text exists before flattening.
        unsafe {
            let slot = self.aside.get();
            if matches!((*slot).as_deref(), Some(Aside::Rope(..))) {
                *slot = None;
            }
        }
    }

    /// A flat `Wide` string's host text, if `host` has made it.
    fn cached_host(&self) -> Option<&str> {
        self.existing_host().map(|host| &**host)
    }

    /// A flat `Wide` string's host text, made by `make` on first use.
    fn host(&self, make: impl FnOnce() -> Rc<str>) -> &Rc<str> {
        // SAFETY: the slot is written only while empty, when no reference into it exists; a
        // `Host` is never replaced, so the returned borrow stays valid for `&self`.
        unsafe {
            let slot = self.aside.get();
            if (*slot).is_none() {
                let host = make();
                charge_materialized_beside(host.len());
                *slot = Some(Rc::new(Aside::Host(host)));
            }
            match (*slot).as_deref() {
                Some(Aside::Host(host)) => host,
                Some(Aside::Rope(..)) | None => {
                    unreachable!("a flat string's aside is its host text")
                }
            }
        }
    }

    /// A flat `Wide` string's host text, if made.
    fn existing_host(&self) -> Option<&Rc<str>> {
        // SAFETY: as `host`: a made `Host` is never replaced.
        match unsafe { (*self.aside.get()).as_deref() } {
            Some(Aside::Host(host)) => Some(host),
            Some(Aside::Rope(..)) | None => None,
        }
    }

    /// A rope's host text joined from its parts' own host texts, without making its units:
    /// ASCII runs, decoded UTF-8 text and wide runs whose host text is already made. `None`
    /// when a part has no host text yet, or a wide part's ends could pair with a neighbour's
    /// surrogate (joining lossy texts would then differ from transcoding the joined units).
    fn joined_host(self: &Rc<Self>) -> Option<String> {
        let mut text = String::with_capacity(self.length as usize);
        let mut pending = vec![self.clone()];
        while let Some(part) = pending.pop() {
            if let Some(units) = part.flat.get() {
                match units.view() {
                    // SAFETY: ASCII units are UTF-8.
                    Units::Ascii(bytes) => text.push_str(unsafe { std::str::from_utf8_unchecked(bytes) }),
                    Units::Latin1(bytes) => text.push_str(&latin1_text(bytes)),
                    Units::Wide(units) => {
                        let host = part.cached_host()?;
                        let pairs_at_ends = units.first().is_some_and(|&u| (LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&u))
                            || units.last().is_some_and(|&u| (HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&u));
                        if pairs_at_ends {
                            return None;
                        }
                        text.push_str(host);
                    }
                }
                continue;
            }
            if let Some(host) = part.unflattened_host() {
                text.push_str(host);
                continue;
            }
            let (left, right) = part.halves()?;
            pending.push(right);
            pending.push(left);
        }
        Some(text)
    }

    /// Calls `visit` with each flat run of this string, in order.
    fn for_each_run(self: &Rc<Self>, mut visit: impl FnMut(Units<'_>)) {
        let mut pending = vec![self.clone()];
        while let Some(part) = pending.pop() {
            if let Some(units) = part.flat.get() {
                visit(units.view());
                continue;
            }
            if let Some(host) = part.unflattened_host() {
                visit(Units::Wide(&wide_units(host, part.length as usize)));
                continue;
            }
            let (left, right) = part.halves().expect("an unflattened string is a rope or decoded text");
            pending.push(right);
            pending.push(left);
        }
    }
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
const ROPE_LEAF_MAX_UNITS: usize = 512;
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
    #[inline(always)]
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
        // Shared text: one allocation is equal to itself, and strings whose compare hashes
        // differ are unequal without reading their units again.
        if let (Repr::Shared(left), Repr::Shared(right)) = (&self.repr, &other.repr) {
            if Rc::ptr_eq(left, right) {
                return true;
            }
            if self.compare_hash(left) != other.compare_hash(right) {
                return false;
            }
        }
        self.read_units(|left| other.read_units(|right| left == right))
    }

    /// `JsStringInner::compare_hash` of this string's shared text `inner`, made on first use.
    fn compare_hash(&self, inner: &JsStringInner) -> u16 {
        let cached = inner.compare_hash.get();
        if cached != 0 {
            return cached;
        }
        let hash = (self.read_units(|units| units.text_hash()) as u16) | 1;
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
mod tests {
    use super::{utf16_len, JsString};

    #[test]
    fn utf16_length_from_bytes_matches_encoding() {
        for text in ["", "abc", "é", "€", "𝄞", "a😀b中文\u{10FFFF}", "\u{7FF}\u{800}\u{FFFF}"] {
            assert_eq!(utf16_len(text), text.encode_utf16().count(), "{text:?}");
        }
    }

    #[test]
    fn wide_utf8_length_matches_the_lossy_encoding() {
        let samples: [&[u16]; 7] = [&[], &[0x61], &[0xE9, 0x800, 0xFFFF], &[0xD83D, 0xDE00], &[0xD800, 0x62], &[0xDC00, 0xD800], &[0xD83D, 0xD83D, 0xDE00]];
        for units in samples {
            assert_eq!(super::wide_utf8_len(units), String::from_utf16_lossy(units).len(), "{units:?}");
        }
    }

    #[test]
    fn wide_units_match_the_standard_encoding() {
        for text in ["", "abc", "é", "aé\u{1F600}b", "\u{1F600}", "x".repeat(100).as_str(), "мир, 世界 and ascii"] {
            let expected: Vec<u16> = text.encode_utf16().collect();
            assert_eq!(&*super::wide_units(text, expected.len()), expected.as_slice(), "{text}");
        }
    }

    #[test]
    fn concatenation_length_checks_the_limit_and_arithmetic_overflow() {
        use super::{MAX_STRING_UNITS, StringBuildError, checked_string_length};
        assert_eq!(
            checked_string_length(MAX_STRING_UNITS - 1, 1),
            Ok(MAX_STRING_UNITS)
        );
        assert_eq!(
            checked_string_length(MAX_STRING_UNITS, 1),
            Err(StringBuildError::InvalidLength)
        );
        assert_eq!(
            checked_string_length(usize::MAX, 1),
            Err(StringBuildError::InvalidLength)
        );
    }

    #[test]
    fn preserves_lone_surrogates_until_host_conversion() {
        let value = JsString::from_units(&[0xD800, b'a' as u16, 0xDC00]);
        assert_eq!(value.units(), &[0xD800, b'a' as u16, 0xDC00]);
        assert_eq!(value.to_string(), "�a�");
    }

    #[test]
    fn encodes_unicode_scalars_as_utf16_units() {
        let value = JsString::from_str("A🦀");
        assert_eq!(value.units(), &[u16::from(b'A'), 0xD83E, 0xDD80]);
    }

    #[test]
    fn concatenation_keeps_utf16_units_and_flattens_on_demand() {
        let mut value = JsString::from_units(&[0xD800, b'a' as u16]);
        value.push_js_string(&JsString::from_str("bc"));
        assert_eq!(value.units().len(), 4);
        assert_eq!(
            value.units(),
            &[0xD800, b'a' as u16, b'b' as u16, b'c' as u16]
        );
        assert_eq!(value.host_string(), "�abc");
    }

    #[test]
    fn repeats_units_without_reencoding_surrogates() {
        let value = JsString::from_units(&[0xD800, b'a' as u16]);
        let repeated = value.repeat(2);
        assert_eq!(
            repeated.units(),
            &[0xD800, b'a' as u16, 0xD800, b'a' as u16]
        );
    }

    #[test]
    fn searches_and_splits_by_units() {
        let value = JsString::from_units(&[0xD800, b'|' as u16, 0xDC00]);
        assert_eq!(
            value.find_units(super::Units::Wide(&[b'|' as u16]), 0),
            Some(1)
        );
        let mut parts = Vec::new();
        crate::staged::string_split::runs(value.units(), super::Units::Wide(&[b'|' as u16]), usize::MAX, |run| parts.push(JsString::from_unit_run(run)));
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].units(), &[0xD800]);
        assert_eq!(parts[1].units(), &[0xDC00]);
    }

    #[test]
    fn host_text_is_lazy_and_utf16_remains_authoritative() {
        let paired = JsString::from_units(&[0xD83E, 0xDD80]);
        let lone = JsString::from_units(&[0xD800]);

        assert!(paired.existing_host().is_none());
        assert!(lone.existing_host().is_none());
        assert!(paired.existing_host().is_none());
        assert!(lone.existing_host().is_none());
        assert_eq!(lone.host_string(), "�");
        assert_eq!(lone.units(), &[0xD800]);
        assert!(lone.existing_host().is_some());
    }
}
