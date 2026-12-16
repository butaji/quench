//! An array's dense elements: one copy-on-write run in the element arena (`ElementArena`) that
//! holds front room, then a header (owner count, length, capacity, front room size), then the
//! values, which always follow the header. Arrays that
//! copy a constant literal or a slice share one run until either writes, so an element read is
//! one load from the run, and an empty array owns no allocation at all.
//!
//! An `ArrayElements` is the run's id, a `u32`, and owns nothing by itself: `retain` adds an
//! owner, and `release` gives one up (the last one frees the run). A young run
//! (`ArrayElements::young`) is a run no owner counts: the first write copies it to a run of its
//! own (`make_mut`), as does the collection its array survives (`ArrayElements::survive_nursery`),
//! so every young run's owner is a young array record its sweep shows.
//!
//! Every read takes `&ElementArena` and every write takes `&mut ElementArena`: the arena is the
//! one place the runs' words live.
#![allow(dangerous_implicit_autorefs)]
use crate::heap::RunRead;
use super::double_word;
use super::element_arena::{
    ElementArena, ElementKind, ElementRun, EMPTY_ONE_BASED_RUN, EMPTY_RUN, Encoding, HeaderView,
};
use super::growth::{GrowthPolicy, grown_capacity};
use crate::value::Value;
use std::ptr::NonNull;

pub use crate::staged::encodings::OTHERS_UNKNOWN;

use crate::staged::elements::{concrete_other as other, concrete_recount as recounted};

fn others(values: &[Value]) -> u32 {
    values.iter().map(|value| other(*value)).sum()
}

/// The total number of values in `parts`.
fn parts_len(parts: &[&[Value]]) -> usize {
    parts.iter().map(|part| part.len()).sum()
}

/// Writes `parts` in order to `values`, which starts room for their total length, and returns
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

// The `RunHeader::capacity` flags (`staged::object_encoding`): `BIASED` marks a run whose front
// room holds values a front removal dropped; `KEEP_WIDE` marks a wide run made from a narrow one
// (`widened`), which no collection narrows again (`may_narrow`). Front removals may drop it.
pub(super) use crate::staged::object_encoding::{BIASED, KEEP_WIDE};

// Widened as its source is: under the feature only.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The `RunHeader::len` flag of a narrow run: its values are 4-byte narrow forms
/// (`Value::to_narrow`) from its first value, read through `ArrayElements::get`. A replacement by
/// a value with a narrow form stays narrow (`replace_in_place`); any other write widens it first
/// (`make_mut`). Only a collection makes a narrow run (`narrow_in_place`), never one a running view
/// holds.
pub(crate) use crate::staged::encodings::NARROW_LEN;

/// The `RunHeader::len` flag of a double run: every value word is the IEEE-754 bits of a Number,
/// whole or not, and a hole is `Value::DELETED`'s word; `others` then counts holes, and the run
/// holds no heap reference. Reads re-canonicalize (`Value::number`), so values are unchanged. A
/// Number stored into a double run it alone owns stays double (`replace_in_place`,
/// `push_double`); any other write makes it generic first (`make_mut`), for good (`KEEP_WIDE`).
/// Double runs are on by default (`new Array(n)` starts as one). No run is both narrow and double.
pub use crate::staged::encodings::DOUBLE_LEN;

/// Either flag of a run whose values are not `Value`s in place: narrow or double.
pub use crate::staged::encodings::{ENCODED_LEN, LEN_FLAGS_MASK, Origin};

/// Whether runs may take the double kind (`DOUBLE_LEN`): in production always; in a test only
/// where it asks (`TEST_DOUBLES`), as tests slice runs as wide values.
#[cfg(not(any(test, feature = "test-support")))]
#[inline]
fn double_elements() -> bool {
    true
}

/// `double_elements` in a test (the engine's too, through `test-support`).
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn double_elements() -> bool {
    TEST_DOUBLES.get()
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// The double kind on for this test thread alone (`double_elements`).
    static TEST_DOUBLES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The value a double run's `word` holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decode_double(word: u64) -> Value {
    if word == Value::DELETED.to_bits() {
        Value::DELETED
    } else {
        Value::number(f64::from_bits(word))
    }
}

/// The value a 1-based double run's `word` holds (preserves float subtype).
#[inline]
fn decode_unboxed_double(word: u64) -> Value {
    if word == Value::DELETED.to_bits() {
        Value::DELETED
    } else {
        Value::from_float_bits64(word)
    }
}

/// The shortest run whose front removal moves its front room instead of its values: V8 moves the
/// values of short arrays too, where the copy costs less than the bookkeeping.
const TRIM_MIN_LEN: usize = 16;

/// A run with front room compacts in place, instead of growing, while at most 1/COMPACT_LIVE_DIVISOR
/// of it is live: each compaction then follows as many front removals as it moves values.
const COMPACT_LIVE_DIVISOR: usize = 2;

/// The smallest capacity a growing run takes, as `Vec` grows from empty. The run grows by half
/// (`GrowthPolicy::Half`, in `heap::growth`), not doubled as `Vec`.
const MIN_GROWN_CAPACITY: usize = 4;

/// An array record holds its elements' run id in its payload word (`ArrayObject`): the word an
/// `ArrayElements` is, owned by whoever holds it. No owner is counted by the value itself.
#[repr(transparent)]
pub struct ArrayElements {
    run: ElementRun,
}

/// An `ArrayElements` that no other array shares (`ArrayElements::make_mut`): the only view
/// through which values change.
#[repr(transparent)]
pub struct UniqueElements(ArrayElements);

const _: () = assert!(size_of::<ArrayElements>() == size_of::<u32>());

impl ArrayElements {
    /// The shared empty backing, owned by no object: what an object without extras that is no
    /// array reads as its indexed store (`Object::elements`), and an extras record's none.
    pub(crate) const EMPTY: Self = Self { run: EMPTY_RUN };

    /// The shared empty backing, owned by no object.
    #[inline]
    pub(super) fn empty_ref() -> &'static ArrayElements {
        &Self::EMPTY
    }

    /// The run this backing names.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn run(&self) -> ElementRun {
        self.run
    }

    /// The run's header, as a copy.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn view(&self, arena: &impl RunRead<HeaderView>) -> HeaderView {
        arena.header(self.run)
    }

    /// The bytes of the run's values, from its first value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn bytes<'a>(&self, arena: &'a impl RunRead<HeaderView>) -> &'a [u8] {
        arena.value_bytes(self.run)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn len(&self, arena: &impl RunRead<HeaderView>) -> usize {
        self.view(arena).len()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_empty(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.len(arena) == 0
    }

    #[inline]
    pub(crate) fn is_one_based(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.view(arena).origin() == Origin::One
    }

    /// Whether this backing holds narrow values (`NARROW_LEN`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn is_narrow(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.view(arena).encoding() == Encoding::Narrow
    }

    /// Whether this backing holds raw doubles (`DOUBLE_LEN`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_double(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.view(arena).encoding() == Encoding::Double
    }

    /// Whether this backing's values are not `Value`s in place: narrow or double.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn is_encoded(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.view(arena).encoding() != Encoding::Wide
    }

    /// The values the run has room for, after its header, flags cleared.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn capacity(&self, arena: &impl RunRead<HeaderView>) -> usize {
        self.view(arena).capacity()
    }

    /// The words of front room before the run's header (a front removal's gain).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn front(&self, arena: &impl RunRead<HeaderView>) -> usize {
        self.view(arena).front()
    }

    /// The owners of this run; zero for the shared empty one and young runs.
    #[inline]
    pub fn owner_count(&self, arena: &impl RunRead<HeaderView>) -> usize {
        self.view(arena).owners() as usize
    }

    /// The count of values below `len` that are not int32s (`OTHERS_UNKNOWN` when uncounted).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn others_count(&self, arena: &impl RunRead<HeaderView>) -> u32 {
        self.view(arena).others()
    }

    /// Whether this array alone owns its run, so writes reach no other array.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn is_unique(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.owner_count(arena) == 1 && !self.is_encoded(arena)
    }

    /// Sets the count of other values (`set_others`'s guard: an empty run has no header to write).
    #[inline]
    pub(super) fn set_others(&mut self, arena: &mut ElementArena, others: u32) {
        if arena.header(self.run).capacity() != 0 {
            arena.header_mut(self.run).others = others;
        }
    }

    /// The wide values' first slot, for a backing of wide values (`value_bytes`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn wide_ptr(&self, arena: &impl RunRead<HeaderView>) -> *const Value {
        debug_assert!(!self.is_encoded(arena), "a narrow or double backing read as wide values");
        self.bytes(arena).as_ptr().cast()
    }

    /// `wide_ptr`, writable.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn wide_ptr_mut(&self, arena: &mut ElementArena) -> *mut Value {
        debug_assert!(!self.is_encoded(arena), "a narrow or double backing written as wide values");
        arena.value_bytes_mut(self.run).as_mut_ptr().cast()
    }

    /// The double words' first slot, for a double backing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn double_ptr(&self, arena: &impl RunRead<HeaderView>) -> *const u64 {
        self.bytes(arena).as_ptr().cast()
    }

    /// The narrow words' first slot, for a narrow backing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn narrow_ptr(&self, arena: &impl RunRead<HeaderView>) -> *const u32 {
        self.bytes(arena).as_ptr().cast()
    }

    /// `narrow_ptr`, writable.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn narrow_ptr_mut(&self, arena: &mut ElementArena) -> *mut u32 {
        arena.value_bytes_mut(self.run).as_mut_ptr().cast()
    }

    /// `double_ptr`, writable.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn double_ptr_mut(&self, arena: &mut ElementArena) -> *mut u64 {
        arena.value_bytes_mut(self.run).as_mut_ptr().cast()
    }

    /// The raw word an array record holds for this backing (`into_raw`'s inverse, `from_raw`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn into_raw(self) -> u64 {
        u64::from(self.run.raw())
    }

    /// The backing an array record's word holds (`into_raw`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn from_raw(raw: u64) -> Self {
        debug_assert!(raw >> 32 == 0, "array elements outside the 32-bit run space");
        Self {
            run: ElementRun::from_raw(raw as u32),
        }
    }

    /// The backing a raw word (`into_raw`) names, borrowed in place. The record's payload word
    /// holds the run id in its low four bytes.
    ///
    /// # Safety
    /// `raw` holds an `into_raw` word for the borrow's whole lifetime.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) unsafe fn from_raw_ref<'a>(raw: *const u64) -> &'a Self {
        // SAFETY: `ArrayElements` is a `u32` run id, aligned within a record's payload word.
        unsafe { &*raw.cast::<Self>() }
    }

    /// `from_raw_ref`, mutably: a replacement written through it is a raw word again.
    ///
    /// # Safety
    /// As `from_raw_ref`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) unsafe fn from_raw_mut<'a>(raw: *mut u64) -> &'a mut Self {
        // SAFETY: as in `from_raw_ref`; the caller holds the word uniquely.
        unsafe { &mut *raw.cast::<Self>() }
    }

    /// The backing an extras record's `elements` word names, borrowed in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn from_record(raw: &u32) -> &Self {
        // SAFETY: `ArrayElements` is a transparent `u32` run id, as the record's word is.
        unsafe { &*std::ptr::from_ref(raw).cast::<Self>() }
    }

    /// `from_record`, mutably.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn from_record_mut(raw: &mut u32) -> &mut Self {
        // SAFETY: as in `from_record`; `&mut` makes the borrow unique.
        unsafe { &mut *std::ptr::from_mut(raw).cast::<Self>() }
    }
}

/// An array record keeps its elements' run id as a raw word where it has no extras
/// (`ArrayObject`): the word an `ArrayElements` is, owned by whoever holds it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn empty_run_word() -> u64 {
    u64::from(EMPTY_RUN.raw())
}

/// The raw word (`into_raw`) of the shared empty 1-based run.
#[inline]
pub(crate) fn empty_one_based_run_word() -> u64 {
    u64::from(EMPTY_ONE_BASED_RUN.raw())
}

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
