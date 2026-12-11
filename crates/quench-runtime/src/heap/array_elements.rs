//! An array's dense elements: one copy-on-write backing that holds a header (owner count,
//! length, capacity) followed by the values. Arrays that copy a constant literal or a slice
//! share one backing until either writes, so an element read is one load from the backing,
//! and an empty array owns no allocation at all.
//!
//! A backing is a heap allocation its owners count, or a young run (`ArrayElements::young`)
//! that no owner counts: a new small array's elements, bumped from the property arena's
//! nursery (`ValueArena::young_elements`) beside the young objects' runs, where a dead one
//! costs nothing to reclaim. Like a shared backing it admits reads only: the first write
//! copies it to an allocation of its own (`make_mut`), as does the collection its array
//! survives (`ArrayElements::leave_nursery`), so every young run's owner is a young array
//! record its sweep shows.
// Raw-pointer field access predates `dangerous_implicit_autorefs`; the sites are reads and
// writes of `Copy` fields of a live record, and converting them to `addr_of!` is its own
// change (TOD-1202). Nothing here is a new allow: the lint did not exist when they landed.
#![allow(dangerous_implicit_autorefs)]
use super::double_word;
use super::growth::{GrowthPolicy, grown_capacity};
use crate::staged::record_heads::ArrayHeaderHead;
use crate::value::Value;
use std::alloc::{Layout, alloc, dealloc, handle_alloc_error, realloc};
use std::ptr::NonNull;

/// A backing's header: its words are `ArrayHeaderHead` (`staged::record_heads`), which the
/// stencils read by offset. `capacity` takes `BIASED` when the header was moved past values a
/// front removal dropped (`UniqueElements::remove` of index 0), and `others` is the fold of
/// every write's int32-ness, which native code reads with one load (`OTHERS_UNKNOWN` once it
/// stores uncounted values). Field accesses reach the head through `Deref`.
#[repr(C, align(8))]
struct Header {
    head: ArrayHeaderHead,
}

impl std::ops::Deref for Header {
    type Target = ArrayHeaderHead;
    #[inline(always)]
    fn deref(&self) -> &ArrayHeaderHead {
        &self.head
    }
}

impl std::ops::DerefMut for Header {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut ArrayHeaderHead {
        &mut self.head
    }
}

pub use crate::staged::encodings::OTHERS_UNKNOWN;

use crate::staged::elements::{concrete_other as other, concrete_recount as recounted};

fn others(values: &[Value]) -> u32 {
    values.iter().map(|value| other(*value)).sum()
}

/// The total number of values in `parts`.
fn parts_len(parts: &[&[Value]]) -> usize {
    parts.iter().map(|part| part.len()).sum()
}

/// Copies `parts` in order to `values`, which starts room for their total length, and returns
/// their count of other values, counted part by part as each is copied.
///
/// # Safety
/// `values` starts `parts_len(parts)` slots that nothing else reads or writes during the call,
/// and no part overlaps those slots.
unsafe fn write_parts(values: *mut Value, parts: &[&[Value]]) -> u32 {
    let mut counted = 0;
    let mut offset = 0;
    for &part in parts {
        counted += others(part);
        // SAFETY: the caller's contract; the slots from `offset` on hold exactly this part.
        unsafe {
            std::slice::from_raw_parts_mut(values.add(offset), part.len()).copy_from_slice(part)
        };
        offset += part.len();
    }
    counted
}

/// Frees a backing allocation no owner holds.
///
/// # Safety
/// `start` was allocated with `layout` and nothing uses it after this call.
#[inline(always)]
pub unsafe fn release(start: *mut u8, layout: Layout) {
    // SAFETY: the caller's contract.
    unsafe { dealloc(start, layout) };
}

/// The values start right after the header, at their own alignment.
const VALUES_OFFSET: usize = size_of::<Header>();
/// The arena values a young run's header takes ahead of its values.
pub const HEADER_VALUES: usize = VALUES_OFFSET / size_of::<Value>();
const _: () = assert!(HEADER_VALUES * size_of::<Value>() == VALUES_OFFSET);
const _: () = assert!(align_of::<Header>() <= align_of::<Value>());
const _: () = assert!(VALUES_OFFSET.is_multiple_of(align_of::<Value>()));
const _: () = assert!(align_of::<Header>() >= align_of::<Value>());
/// The byte offset from a backing's first value to its `u32` length, which native appends advance.
pub const LENGTH_FROM_VALUES: i32 = (std::mem::offset_of!(Header, head)
    + std::mem::offset_of!(ArrayHeaderHead, len)) as i32
    - VALUES_OFFSET as i32;
/// The byte offset from a backing's first value to its `u32` count of other values
/// (`Header::others`), which native code reads at entry, and sets to `OTHERS_UNKNOWN` where
/// it may store uncounted values.
pub const OTHERS_FROM_VALUES: i32 = (std::mem::offset_of!(Header, head)
    + std::mem::offset_of!(ArrayHeaderHead, others)) as i32
    - VALUES_OFFSET as i32;

/// The header every empty backing shares: never written, never freed.
static EMPTY: Header = Header {
    head: ArrayHeaderHead {
        owners: 0,
        len: 0,
        capacity: 0,
        others: 0,
    },
};

// The `Header::capacity` flags (`staged::object_encoding`): `BIASED` marks a header moved past dropped
// front values; `KEEP_WIDE` marks a wide backing made from a narrow one (`widened`), which no collection
// narrows again (`may_narrow`), so an array narrows and widens at most once. Front removals may drop it.
pub(super) use crate::staged::object_encoding::{BIASED, KEEP_WIDE};

// Widened as its source is: under the feature only.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The `Header::len` flag of a narrow backing: its values are 4-byte narrow forms
/// (`Value::to_narrow`) from `VALUES_OFFSET`, read through `ArrayElements::get`. A
/// replacement by a value with a narrow form stays narrow (`replace_in_place`); any other
/// write widens it first (`make_mut`). Native element reads test the flag where they load
/// the length (`staged::elements::array_backing`) and miss, except the interpreter's, which
/// decodes (`concrete_record_element`); a length read as an int32 fails its sign test. Only
/// a collection makes a narrow backing (`leave_nursery`, `narrow_in_place`), never one a
/// running view holds.
pub(crate) use crate::staged::encodings::NARROW_LEN;

/// The `Header::len` flag of a double backing: every value word is the IEEE-754 bits of a
/// Number, whole or not (3 as 3.0's bits, never the int32 tag), and a hole is
/// `Value::DELETED`'s word, which arithmetic never produces; `Header::others` then counts
/// holes, and the backing holds no heap reference. Reads re-canonicalize (`Value::number`),
/// so values are unchanged. A Number stored into a double backing it alone owns stays double
/// (`replace_in_place`, `push_double`); any other write makes it generic first (`make_mut`),
/// for good (`KEEP_WIDE`). An all-int32 backing becomes double where it takes its first
/// other Number. Dense capacities stay below this bit (`grow_to`), and no backing is both
/// narrow and double. Format: research/nojit/n2-n4/double-kind-format.txt. Double backings
/// are on by default (`new Array(n)` starts as one). Native element readers miss on it with
/// the narrow flag (`ENCODED_LEN`) unless they take a double view; the native `length` read
/// masks both flags off.
pub use crate::staged::encodings::DOUBLE_LEN;

/// Either flag of a backing whose values are not 8-byte `Value`s in place.
pub use crate::staged::encodings::{
    ENCODED_LEN, LEN_FLAGS_MASK, ORIGIN_ONE_LEN, ORIGIN_ONE_SHIFT,
};

/// The shared empty header for 1-based dense arrays: never written, never freed.
static EMPTY_ONE_BASED: Header = Header {
    head: ArrayHeaderHead {
        owners: 0,
        len: ORIGIN_ONE_LEN,
        capacity: 0,
        others: 0,
    },
};

/// Whether backings may take the double kind (`DOUBLE_LEN`): in production always; in a test
/// only where it asks (`TEST_DOUBLES`), as tests slice backings as wide values.
#[cfg(not(any(test, feature = "test-support")))]
#[inline(always)]
fn double_elements() -> bool {
    true
}

/// `double_elements` in a test (the engine's too, through `test-support`).
#[cfg(any(test, feature = "test-support"))]
#[inline(always)]
fn double_elements() -> bool {
    TEST_DOUBLES.get()
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// The double kind on for this test thread alone (`double_elements`).
    static TEST_DOUBLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The value a double backing's `word` holds.
#[inline(always)]
fn decode_double(word: u64) -> Value {
    if word == Value::DELETED.to_bits() {
        Value::DELETED
    } else {
        Value::number(f64::from_bits(word))
    }
}

/// The value a 1-based double backing's `word` holds (preserves float subtype).
#[inline]
fn decode_unboxed_double(word: u64) -> Value {
    if word == Value::DELETED.to_bits() {
        Value::DELETED
    } else {
        Value::from_float_bits64(word)
    }
}

use quench_alloc::GRANULE_BYTES;

/// The shortest backing whose front removal moves its header instead of its values: V8
/// moves the values of short arrays too, where the copy costs less than the bookkeeping.
const TRIM_MIN_LEN: usize = 16;

/// A backing with front room compacts in place, instead of growing, while at most
/// 1/COMPACT_LIVE_DIVISOR of it is live: each compaction then follows as many front removals
/// as it moves values.
const COMPACT_LIVE_DIVISOR: usize = 2;

/// The smallest capacity a growing backing takes, as `Vec` grows from empty. The backing
/// grows by half (`GrowthPolicy::Half`, in `heap::growth`), not doubled as `Vec`.
const MIN_GROWN_CAPACITY: usize = 4;

/// Packed to four bytes: an array record (`ArrayObject`) holds it in its 4-aligned payload word.
#[repr(C, packed(4))]
pub struct ArrayElements {
    header: NonNull<Header>,
}

/// Offsets for the native read-only array view. These are derived beside the fields they
/// describe so native code does not maintain a second copy of the storage layout.
pub(super) const NATIVE_HEADER_POINTER_OFFSET: usize = std::mem::offset_of!(ArrayElements, header);
pub(super) const NATIVE_HEADER_LENGTH_OFFSET: usize =
    std::mem::offset_of!(Header, head) + std::mem::offset_of!(ArrayHeaderHead, len);
pub(super) const NATIVE_HEADER_OWNERS_OFFSET: usize =
    std::mem::offset_of!(Header, head) + std::mem::offset_of!(ArrayHeaderHead, owners);
/// The byte offset of the `u32` capacity word, which only the backing's allocator and growth change.
pub(super) const NATIVE_HEADER_CAPACITY_OFFSET: usize =
    std::mem::offset_of!(Header, head) + std::mem::offset_of!(ArrayHeaderHead, capacity);
/// The capacity word's bits that count values: those left once the `BIASED` and `KEEP_WIDE`
/// flags are dropped.
pub(super) use crate::staged::object_encoding::HEADER_CAPACITY_MASK as NATIVE_HEADER_CAPACITY_MASK;
pub(super) const NATIVE_HEADER_VALUES_OFFSET: usize = VALUES_OFFSET;

const _: () = assert!(NATIVE_HEADER_POINTER_OFFSET == 0);
const _: () = assert!(NATIVE_HEADER_LENGTH_OFFSET + size_of::<u32>() <= size_of::<Header>());
const _: () = assert!(NATIVE_HEADER_VALUES_OFFSET >= size_of::<Header>());

/// An `ArrayElements` that no other array shares (`ArrayElements::make_mut`): the only view
/// through which values change.
#[repr(transparent)]
pub struct UniqueElements(ArrayElements);

impl ArrayElements {
    #[inline(always)]
    fn header(&self) -> &Header {
        // SAFETY: the header is live while any owner holds the backing.
        unsafe { &*{ self.header }.as_ptr() }
    }

    #[inline(always)]
    fn values(&self) -> *mut Value {
        // Every wide reader and writer comes through here: a narrow backing's words are not
        // values, so reaching one here means a caller skipped `widen` or `wide_values`.
        debug_assert!(
            !self.is_narrow(),
            "a narrow array backing read as wide values"
        );
        // SAFETY: the values start right after the header in the same allocation; for the
        // shared empty header the pointer is aligned and never dereferenced.
        unsafe {
            self.header
                .as_ptr()
                .cast::<u8>()
                .add(VALUES_OFFSET)
                .cast::<Value>()
        }
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        (self.header().len & !LEN_FLAGS_MASK) as usize
    }

    #[inline]
    pub(crate) fn is_one_based(&self) -> bool {
        self.header().len & ORIGIN_ONE_LEN != 0
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether this backing holds narrow values (`NARROW_LEN`).
    #[inline(always)]
    pub(crate) fn is_narrow(&self) -> bool {
        self.header().len & NARROW_LEN != 0
    }

    /// Whether this backing holds raw doubles (`DOUBLE_LEN`).
    #[inline(always)]
    pub fn is_double(&self) -> bool {
        self.header().len & DOUBLE_LEN != 0
    }

    /// Whether this backing's values are not `Value`s in place: narrow or double.
    #[inline(always)]
    pub(crate) fn is_encoded(&self) -> bool {
        self.header().len & ENCODED_LEN != 0
    }

    #[inline(always)]
    fn double_words(&self) -> *mut u64 {
        // SAFETY: as in `values`: the words follow the header.
        unsafe {
            self.header
                .as_ptr()
                .cast::<u8>()
                .add(VALUES_OFFSET)
                .cast::<u64>()
        }
    }

    #[inline(always)]
    fn narrow_values(&self) -> *const u32 {
        // SAFETY: as in `values`.
        unsafe {
            self.header
                .as_ptr()
                .cast::<u8>()
                .add(VALUES_OFFSET)
                .cast::<u32>()
        }
    }
}

/// An array record keeps its elements' header pointer as a raw word where it has no extras
/// (`ArrayObject`): the word an `ArrayElements` is, owned by whoever holds it.
const _: () = assert!(size_of::<ArrayElements>() == size_of::<u64>());

/// The raw word (`ArrayElements::into_raw`) of the shared empty header, which no array owns.
#[inline(always)]
pub(super) fn empty_header_word() -> u64 {
    std::ptr::addr_of!(EMPTY) as usize as u64
}

/// The raw word (`ArrayElements::into_raw`) of the shared empty 1-based header.
#[inline]
pub(crate) fn empty_one_based_header_word() -> u64 {
    std::ptr::addr_of!(EMPTY_ONE_BASED) as usize as u64
}

/// The shared empty backing as an `ArrayElements`: what an object without extras that is no
/// array reads as its indexed store (`Object::elements`).
struct EmptyElements(ArrayElements);
// SAFETY: the shared empty header is never written or freed.
unsafe impl Sync for EmptyElements {}
static EMPTY_ELEMENTS: EmptyElements = EmptyElements(ArrayElements {
    // SAFETY: the address of a static is never null.
    header: unsafe { NonNull::new_unchecked(std::ptr::addr_of!(EMPTY).cast_mut()) },
});

impl ArrayElements {
    /// The shared empty backing, owned by no object.
    #[inline(always)]
    pub(super) fn empty_ref() -> &'static ArrayElements {
        &EMPTY_ELEMENTS.0
    }
}

impl UniqueElements {}

mod construct;
mod double;
mod front_room;
mod narrow;
mod ownership;
mod reads;
mod replace;
#[cfg(test)]
mod tests;
mod unique;
mod unique_resize;
