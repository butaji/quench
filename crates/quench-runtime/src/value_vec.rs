use crate::Value;
use crate::fact_stats::{self, FactKind};
use crate::heap::growth::{GrowthPolicy, grown_capacity};
use crate::typed_ir::Representation;
use crate::typed_ir::SlotType;
use crate::vm::switches;
use rustc_hash::FxHashMap;

mod buffer;
mod plan_values;
mod subscribe;
#[allow(unused_imports)]
pub use buffer::NATIVE_PROPERTY_BUFFER_LAYOUT;
use buffer::PropertyBuffer;

/// The word of an arena slot that holds `value`, where the slot's owner has type `owner`: the one
/// place a stored word is encoded. A slot of `Representation::Float64` holds its Number as the IEEE double (an
/// integer as the integral double; NaN is already canonical, so the word is a valid `Value` the
/// collector reads as a non-reference); any other slot holds the `Value` as it is.
#[inline(always)]
pub(crate) fn encode_slot(owner: SlotType, value: Value) -> Value {
    match owner.rep() {
        Representation::Float64 => value
            .as_int()
            .map_or(value, |int| Value::from_bits(f64::from(int).to_bits())),
        // Slots never hold Int64 words: `SlotType::rep` yields only Int32, Float64 or Tagged.
        Representation::Int64 => unreachable!("a slot word is never an Int64"),
        Representation::Int32 | Representation::Tagged => value,
    }
}

/// The `Value` that the arena word `word` holds, where the slot's owner has type `owner`: the one
/// place a stored word is decoded, `encode_slot`'s inverse. A double word is a Number as
/// `Value::number` makes it (an integral double in int32 range is an int32, `-0` stays a double);
/// a word that is no Number (the deleted marker a removed property leaves) is itself.
#[inline(always)]
pub(crate) fn decode_slot(owner: SlotType, word: Value) -> Value {
    match owner.rep() {
        // A tagged word (an int32, a reference, the deleted marker, a word a packed or narrow form
        // decoded) is canonical already: one tag test passes it. Only a raw double's bits take
        // `Value::number`'s canonical form.
        Representation::Float64 if word.is_tagged() => word,
        Representation::Float64 => Value::number(f64::from_bits(word.to_bits())),
        // Slots never hold Int64 words: `SlotType::rep` yields only Int32, Float64 or Tagged.
        Representation::Int64 => unreachable!("a slot word is never an Int64"),
        Representation::Int32 | Representation::Tagged => word,
    }
}

/// The `Value` of a word a staged read took from an arena run, whose owner the reader does not know
/// (`decode_slot` of `read_type`).
#[inline(always)]
pub fn decode_staged_word(word: u64) -> Value {
    decode_slot(read_type(), Value::from_bits(word))
}

/// `decode_staged_word` of a read whose row runs only where slots hold raw doubles (an own read
/// of a form not tagged, `dispatch_fast::own_formed_handler`): the Number decoding, which passes
/// any tagged word too, without testing the switch again.
#[inline(always)]
pub fn decode_float_word(word: u64) -> Value {
    decode_slot(SlotType::Number, Value::from_bits(word))
}

/// The type a word of a slot is decoded as where its owner is unknown to the reader (`decode_slot`):
/// Number where slots of that type hold raw doubles (`switches::float_slots`), whose decoding is the
/// identity on every canonical `Value`, so it reads the word of any owner; else the type of tagged words.
#[inline(always)]
fn read_type() -> SlotType {
    if switches::float_slots() {
        SlotType::Number
    } else {
        SlotType::Tagged
    }
}

// The storage-form and integrity bits are the shared object encoding (`staged::object_encoding`).
pub use crate::staged::object_encoding::{
    DICTIONARY_STORAGE, EXOTIC_ACCESS, EXTRAS_FORM, FROZEN, INLINE_FORM, NARROW_FORM,
    NON_EXTENSIBLE, START_MASK,
};
pub const STORAGE_FORM: u32 = INLINE_FORM | EXTRAS_FORM | NARROW_FORM;
/// An object whose values code holds as constants (`Object::mark_constant`, an own-constant
/// read): set by the read that takes a value as a constant, cleared by the first write to any
/// value or any change of the object's layout or storage, which retires that code
/// (`Object::note_constant_write`). It is part of the raw auxiliary word and so of the layout
/// id, so every guard that compares the raw word (a lane hint, a generated row's recorded
/// shape, `formed_plain_start`) misses a marked object and leaves to the VM, whose stores clear
/// it; the Rust-side shapes (`shape`, `exact_auxiliary`, `ordinary_shape`) leave it out, so a
/// marked object keeps its shape tables and cache entries. Unlike extras it is cleared once:
/// a written object returns to every fast store.
pub(crate) const CONSTANT_FORM: u32 = 1 << 25;
const SHAPE_MASK: u32 =
    !(DICTIONARY_STORAGE | EXOTIC_ACCESS | STORAGE_FORM | CONSTANT_FORM | SHAPE_LIMIT_BITS);
/// The auxiliary bits above `CONSTANT_FORM` no storage form uses (26): no shape reaches them.
const SHAPE_LIMIT_BITS: u32 = 1 << 26;
/// Shapes are numbered below `CONSTANT_FORM`.
const SHAPE_LIMIT: u32 = CONSTANT_FORM - 1;
const _: () = assert!(
    CONSTANT_FORM & (STORAGE_FORM | DICTIONARY_STORAGE | EXOTIC_ACCESS) == 0
        && SHAPE_MASK == SHAPE_LIMIT
);
const _: () = assert!(
    STORAGE_FORM & (DICTIONARY_STORAGE | EXOTIC_ACCESS) == 0 && INLINE_FORM & EXTRAS_FORM == 0
);
/// Narrow values packed into each word of a narrow run.
const NARROW_VALUES_PER_WORD: usize = 2;
/// Buckets of one octave of size classes: four per doubling.
const CLASS_BUCKETS_PER_OCTAVE: usize = 4;
/// The first bucket of the octave series; buckets 0 and 1 are the minimum class and its three-quarter step.
const FIRST_OCTAVE_BUCKET: usize = 2;
/// The octave the bucket series starts at, as a power of two.
const FIRST_OCTAVE: usize = 3;
/// The bit a narrow word's high half is shifted to.
pub(crate) const HALF_WORD_BITS: u32 = 32;
/// The inline words a narrow run's words are gathered into.
const NARROW_WORDS_INLINE: usize = 16;
/// The released share of a range's values past which its pages are given back: half of them.
const RETURN_PAGES_RELEASED_FACTOR: usize = 2;
/// The words a narrow run of `len` values fills.
#[inline(always)]
const fn narrow_words(len: usize) -> usize {
    len.div_ceil(NARROW_VALUES_PER_WORD)
}
/// The narrow value at `slot` of the narrow run whose first word is `words`.
///
/// # Safety
/// `words` addresses a narrow run holding `slot`.
#[inline(always)]
unsafe fn narrow_slot(words: *const Value, slot: usize) -> u32 {
    let half = if cfg!(target_endian = "little") {
        slot % NARROW_VALUES_PER_WORD
    } else {
        NARROW_VALUES_PER_WORD - 1 - slot % NARROW_VALUES_PER_WORD
    };
    // SAFETY: the caller's run holds the word; a `Value` is a `u64`, two `u32` halves.
    unsafe {
        words
            .add(slot / NARROW_VALUES_PER_WORD)
            .cast::<u32>()
            .add(half)
            .read()
    }
}
const EMPTY_START: u32 = START_MASK;
const INLINE_PROPERTY_START: u32 = EMPTY_START - 1;
const MAX_ARENA_START: usize = INLINE_PROPERTY_START as usize;
/// Properties an object keeps in its record (`staged::object_encoding`). The Score lane runs three for
/// RayTrace's vectors at the cost of max RSS (Splay 162 -> 204 MB); the integration branch keeps
/// memory-first defaults (the owner's direction, 2026-10-17 and 2026-10-18).
pub use crate::staged::object_encoding::INLINE_PROPERTY_COUNT;
/// The smallest arena range. An object reaches the arena by outgrowing its inline slots, or
/// by storing a value they cannot hold before that; a range for its first values would regrow
/// as it grows past them.
const MIN_CAPACITY: usize = (INLINE_PROPERTY_COUNT + 1).next_power_of_two();
/// Range capacities are the size classes `capacity_class` derives, one free list each.
const BUCKETS: usize = 128;
/// The most an add that moves an object's run reserves for it, as a multiple of the length
/// the run grows to: the size the shape tree predicts (`Vm::predicted_run_capacity`), clamped
/// to this. A prediction that comes true saves the moves that growing by doubling would take;
/// one that does not wastes at most what doubling would have wasted, since the reserve never
/// exceeds twice the length.
pub(crate) const PREDICTED_RUN_CAP_FACTOR: usize = 2;

/// A size class's released runs, linked through each run's first value: a released run's
/// values are dead, so its list costs no memory of its own. As a `Vec<u32>` per class, the
/// lists held 2.2 MB at TypeScript's peak, the full collection that releases millions of runs.
///
/// The list is `unreleased` runs at the head, then released ones: a run is pushed at the head
/// unreleased, `pop_free` takes the head, and `return_free_pages` gives back the pages of the
/// first `unreleased` runs and then counts them released. So a run whose pages are already
/// given back is never walked again, and every link stays the one `push_free` wrote.
#[derive(Clone, Copy, Debug)]
struct FreeRuns {
    head: u32,
    len: u32,
    unreleased: u32,
}

impl FreeRuns {
    const EMPTY: Self = Self {
        head: u32::MAX,
        len: 0,
        unreleased: 0,
    };

    fn is_empty(self) -> bool {
        self.len == 0
    }

    fn len(self) -> usize {
        self.len as usize
    }
}
/// The factor a capacity class doubles by, and the divisor of its three-quarter step.
const CLASS_DOUBLING: usize = 2;
/// The divisor that makes a class's quarter step from the next power of two.
const CLASS_QUARTER_DIVISOR: usize = 8;
/// The capacity of a range holding `len` values: `MIN_CAPACITY`, the step of 6, then from 8
/// the quarter steps of each doubling (8, 10, 12, 14, 16, 20, 24, 28, 32, ...), the smallest
/// that holds them. Quarter steps leave a range at most a fifth unused where three-quarter
/// steps left a third (ai-astar: 250K nodes of 9 values held 12 each, 6 MB idle), and every
/// class is a multiple of `CAPACITY_CLASS_STEP`, which `young_run_padded` copies by.
#[inline]
pub(crate) const fn capacity_class(len: usize) -> usize {
    if len <= MIN_CAPACITY {
        return MIN_CAPACITY;
    }
    if len <= CLASS_DOUBLING * MIN_CAPACITY {
        let three_quarters = MIN_CAPACITY + MIN_CAPACITY / CLASS_DOUBLING;
        return if len <= three_quarters {
            three_quarters
        } else {
            CLASS_DOUBLING * MIN_CAPACITY
        };
    }
    let quarter = len.next_power_of_two() / CLASS_QUARTER_DIVISOR;
    len.div_ceil(quarter) * quarter
}
/// Whether the arena range of `len` values has room for one more without moving: its capacity is a
/// class of its length alone (`ordered_capacity`), so for a range that exists (`len` above zero)
/// the room is a fact of the shape's length, which a staged add reads as a layout fact.
pub(crate) const fn range_has_room(len: usize) -> bool {
    len > 0 && len < capacity_class(len)
}
/// Released values on the free lists, as a share (`1 / divisor`) of the arena's length, that
/// make a full collection compact the arena. Freed ranges are reused within their size class,
/// so compaction recovers only what other classes leave idle; rewriting every live object's
/// storage on each full collection cost source-map-wtb 3 s of 27 (TOD-137).
/// The values each size class adds to the one before it up to `2 * MIN_CAPACITY`, the
/// unit `young_run_padded` copies past `MIN_CAPACITY`.
const CAPACITY_CLASS_STEP: usize = capacity_class(MIN_CAPACITY + 1) - MIN_CAPACITY;
const COMPACTION_RELEASED_SHARE_DIVISOR: usize = 4;
/// The arena capacity a compaction keeps, as a multiple of the values it kept: the room one
/// doubling of the compacted arena would give. Before, a load burst's growth stayed resident
/// for good: a fastify server under 500 connections grew the arena to 654K values (5.2 MB)
/// while full collections kept 48-250K, and returning the rest lowered the board's final
/// peak 40.7 -> 37.8 MB (median of 8 rounds, bombardier, board phases, plain x86_64 build,
/// 2026-10-26); V8-v7 RSS and Score and the npm-perf fastify workload were unchanged.
const COMPACTED_CAPACITY_FACTOR: usize = 2;
/// The arena size from which a full collection that leaves over half its values released gives
/// the pages of those released runs back (`ValueArena::return_free_pages`). Below it the
/// resident waste is small and the next compaction recovers it.
const FREE_PAGES_MIN_BYTES: usize = 16 << 20;
/// The values the nursery (`Nursery`) adds to its range at a time once its runs reach the end
/// of it, while it ends the arena: one resize and one fill of `undefined` per that many values
/// rather than per run. A range keeps its size across collections, so it grows to the largest
/// cycle of new runs. Large (1 MB of values) because allocations of ordinary runs end the arena and strand a small range: raytrace then took the slow path on 150k of 164k constructs (0 now).
const NURSERY_GROWTH: usize = 1 << 17;
/// The longest array whose elements a young run holds (`ValueArena::young_elements`): a
/// young array's elements are copied once more when it survives or is first written, so the
/// bound keeps that copy as short as the inline element initialization V8 unrolls for
/// literals (`kElementLoopUnrollLimit`, js-create-lowering.cc).
const YOUNG_ELEMENTS_MAX: usize = 16;

/// The runs of new objects (`ValueArena::young_run_padded`), bumped from one range of the
/// arena, `[floor, end)`: those taken since the last collection are `[floor, top)`. A dead
/// young object releases nothing; its collection moves the few young runs whose owners
/// survive (`ValueArena::evacuate_young`) and takes back the rest of `[floor, top)` at once,
/// so a dead young object's storage costs nothing to reclaim and the collection's cost follows
/// its survivors (a scavenger's bump allocation and evacuation, over immix's line reclaim).
///
/// Only an object's creation takes a young run: any other range comes from `allocate`, so
/// every owner of a young run is a young object, which the sweep shows (`RecordSweep::Keep`).
/// Young runs are ordinary size-class runs, so forgetting the nursery (`Nursery::default`) is
/// always sound: its dead runs then wait for a compaction.
///
/// The range stays where it is: once something else ends the arena it no longer grows, and
/// young runs past its end are ordinary ones. Retiring it to start again at the arena's end
/// handed its unused values to the free lists as runs of classes few allocations asked for:
/// on acorn-wtb they held 15K idle values more than the old path's at the peak, 0.2 MB of
/// max RSS.
#[derive(Clone, Copy, Debug, Default)]
struct Nursery {
    floor: usize,
    top: usize,
    end: usize,
}

/// The nursery's young range, `[floor, top)`, which a collection's releases leave as it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct YoungRuns {
    pub(crate) floor: usize,
    pub(crate) top: usize,
}

impl YoungRuns {
    /// Whether `vector` holds one of these runs.
    #[inline(always)]
    pub(crate) fn hold(self, vector: ValueVec) -> bool {
        !vector.is_dictionary() && vector.start().wrapping_sub(self.floor) < self.top - self.floor
    }
}

/// Entries in the direct-mapped `ValueArena::reservations` table; a power of two.
const RESERVATIONS: usize = 16;

/// A young run taken past the class of its length for a constructor's receiver
/// (`ValueArena::young_reserved_run`): `[start, end)` was bumped from the nursery whole, so no
/// other run holds any of it until the young cycle ends, and the run's owner may grow into it
/// without moving (`ValueArena::reserved_room`). A run's capacity is otherwise a fact of its
/// length (`ordered_capacity`), which every other reader still sees: the words past it are
/// only the owner's to append into, and a release, an evacuation or a compaction moves or
/// frees no more than that capacity, leaving the rest as dead nursery words. Valid while
/// `cycle` is the arena's `reservation_cycle`, which every event that frees or moves young
/// runs advances; an entry another reservation evicts only loses the room, never a value.
#[derive(Clone, Copy, Debug, Default)]
struct Reservation {
    start: u32,
    end: u32,
    cycle: u32,
}

/// The multiplier of Fibonacci hashing: the 32-bit golden ratio, odd.
const FIBONACCI_HASH_MULTIPLIER: u32 = 0x9E37_79B9;

impl Reservation {
    #[inline(always)]
    fn index(start: usize) -> usize {
        // Fibonacci hashing: reserved runs lie a few classes apart.
        ((start as u32).wrapping_mul(FIBONACCI_HASH_MULTIPLIER)
            >> (u32::BITS - RESERVATIONS.trailing_zeros())) as usize
    }
}

#[quench_macros::test_visible]
/// Compact per-object shape, integrity, and property-storage metadata.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueVec {
    start: u32,
    auxiliary: u32,
}

/// `ValueVec::start` bits that hold the storage position: an arena offset, a dictionary id,
/// or one of the empty and inline markers.
pub(crate) const VALUE_VEC_START_BITS: u32 = START_MASK;
/// `ValueVec::start` bits that hold the object's integrity level, and the integrity bit of a frozen
/// object, whose elements no store replaces (`staged::object_encoding`).
pub(crate) use crate::staged::object_encoding::{VALUE_VEC_FROZEN, VALUE_VEC_INTEGRITY_BITS};

mod allocation_and_capacity;
mod element_access;
mod release_and_compaction;
mod shape_tracking;
mod snapshot_io;
mod young_generation;

impl ValueVec {
    /// The two words, for an owner that stores them apart.
    #[inline]
    pub(crate) const fn into_parts(self) -> (u32, u32) {
        (self.start, self.auxiliary)
    }

    #[inline(always)]
    pub(crate) const fn from_parts(start: u32, auxiliary: u32) -> Self {
        Self { start, auxiliary }
    }

    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            start: EMPTY_START,
            auxiliary: 0,
        }
    }

    #[inline]
    pub(crate) const fn inline_property_storage(shape: u32) -> Self {
        Self {
            start: INLINE_PROPERTY_START,
            auxiliary: shape,
        }
    }

    #[inline]
    pub(crate) const fn auxiliary(self) -> u32 {
        self.auxiliary & SHAPE_MASK
    }

    /// The auxiliary word with its dictionary and exotic bits, without its storage form: equal
    /// to `auxiliary` exactly when the vector is neither in dictionary storage nor an exotic
    /// object's, so one comparison with a recorded shape proves all three.
    #[inline(always)]
    pub(crate) const fn exact_auxiliary(self) -> u32 {
        self.auxiliary & !(STORAGE_FORM | CONSTANT_FORM)
    }

    #[inline]
    pub(crate) fn has_inline_property_storage(self) -> bool {
        self.start() as u32 == INLINE_PROPERTY_START
    }

    pub(crate) fn has_compact_range(self) -> bool {
        !self.has_inline_property_storage()
            && !self.is_dictionary()
            && self.start() != EMPTY_START as usize
    }

    #[inline]
    pub(crate) fn set_auxiliary(&mut self, value: u32) {
        // The last shape stays unused, so a dictionary vector's exact auxiliary
        // (`exact_auxiliary`) never equals the all-ones sentinel caches record as "none".
        assert!(value < SHAPE_LIMIT, "object shape table exhausted");
        self.auxiliary = (self.auxiliary & !SHAPE_MASK) | value;
    }

    /// Whether the vector holds no values at all: an empty compact range.
    #[inline(always)]
    pub(crate) fn holds_no_values(self) -> bool {
        !self.is_dictionary() && self.start() == EMPTY_START as usize
    }

    /// Whether its values are a narrow run (`NARROW_FORM`).
    #[inline(always)]
    pub(crate) fn is_narrow(self) -> bool {
        self.auxiliary & NARROW_FORM != 0
    }

    #[inline]
    pub(crate) fn is_dictionary(self) -> bool {
        self.auxiliary & DICTIONARY_STORAGE != 0
    }

    #[inline]
    fn dictionary_id(self) -> u32 {
        debug_assert!(self.is_dictionary());
        self.start & START_MASK
    }

    fn use_dictionary(&mut self, id: u32) {
        assert!(id <= START_MASK, "property dictionary table exhausted");
        self.start = (self.start & !START_MASK) | id;
        self.auxiliary |= DICTIONARY_STORAGE;
    }

    #[inline]
    pub(crate) fn is_extensible(self) -> bool {
        self.start & NON_EXTENSIBLE == 0
    }

    pub(crate) fn set_extensible(&mut self, value: bool) {
        if value {
            self.start &= !NON_EXTENSIBLE;
        } else {
            self.start |= NON_EXTENSIBLE;
        }
    }

    #[inline]
    pub(crate) fn is_frozen(self) -> bool {
        self.start & FROZEN != 0
    }

    pub(crate) fn set_frozen(&mut self, value: bool) {
        if value {
            self.start |= FROZEN;
        } else {
            self.start &= !FROZEN;
        }
    }

    #[inline]
    pub(crate) fn preserve_integrity_from(&mut self, previous: Self) {
        self.start = (self.start & !(NON_EXTENSIBLE | FROZEN))
            | (previous.start & (NON_EXTENSIBLE | FROZEN));
    }

    #[inline]
    fn start(self) -> usize {
        (self.start & START_MASK) as usize
    }

    pub(crate) fn start_offset(self) -> usize {
        debug_assert!(!self.is_dictionary());
        debug_assert!(!self.has_inline_property_storage());
        self.start()
    }

    fn relocate(&mut self, start: usize) {
        assert!(start < EMPTY_START as usize, "property arena exhausted");
        self.start = start as u32 | (self.start & !START_MASK);
    }
}

impl Default for ValueVec {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) struct ValueArena {
    values: PropertyBuffer,
    free: [FreeRuns; BUCKETS],
    /// Values held by the ranges on `free`.
    released_values: usize,
    /// The narrow-run words the current compaction wrote, for its `QUENCH_TRACE=gc` census.
    narrowed_words: usize,
    /// Shapes a narrow run of which widened for a value without a narrow form: their objects
    /// keep ordinary runs from then on, so a run is not narrowed and widened again each cycle.
    widened_shapes: rustc_hash::FxHashSet<u32>,
    shape_lengths: Vec<u32>,
    /// The slot owners of every shape (`ValueArena::slot_owner`): each shape's chain starts at
    /// its `shape_chains` index in `chain_owners`, which names, per slot, the shape that added
    /// it. A child that appends a slot at its parent's chain end shares that chain.
    shape_chains: Vec<u32>,
    chain_owners: Vec<u32>,
    /// Per owner shape, compact content types, maintained by every store: a host write joins its
    /// value's class before it lands (`note_slot_value`, `note_shape_value`, `note_plan_values`,
    /// publication's `join_object_slot_values`), a native raw write is admitted before it is
    /// exposed (`note_slot_type`), and a widening retires the readers first. While tracking, a
    /// slot holds a value of its owner's type; code subscribed to the observation
    /// (`subscribe_slot_observation`) is retired before any other value lands.
    owner_types: Vec<SlotType>,
    slot_readers: crate::code_dependencies::CodeReaders,
    /// Numeric shape departures only; heap admission, exotic access and physical
    /// storage remain separate proof obligations.
    shape_readers: crate::code_dependencies::CodeReaders,
    /// Whether writes join their values' classes (`ValueArena::track`): only a runtime whose
    /// native code reads representations keeps them.
    tracking: bool,
    /// Whether a slot whose owner's type is Number holds its Number as a raw double
    /// (`encode_slot`): tracking under `switches::float_slots`. The words of an owner that left or
    /// entered that type wait in `widened` for the heap to recode them (`recode_owned_run`).
    float: bool,
    widened: Vec<u32>,
    /// Bumped whenever an owner's type or shape assignment changes: slots of two shapes encode
    /// alike only under one epoch, as `encodings_match` proved them.
    owner_epoch: u64,
    dictionaries: FxHashMap<u32, FxHashMap<u32, Value>>,
    free_dictionaries: Vec<u32>,
    next_dictionary: u32,
    nursery: Nursery,
    /// Values the arena held, past its idle nursery and released runs, after the last full
    /// collection (`GenerationalPacing::arena_growth_reached`).
    settled_values: usize,
    /// Young runs reserved for constructors' receivers (`Reservation`).
    reservations: [Reservation; RESERVATIONS],
    /// The young cycle the valid `reservations` belong to (`Reservation::cycle`).
    reservation_cycle: u32,
}

impl Default for ValueArena {
    fn default() -> Self {
        Self {
            values: PropertyBuffer::default(),
            free: [FreeRuns::EMPTY; BUCKETS],
            released_values: 0,
            narrowed_words: 0,
            widened_shapes: rustc_hash::FxHashSet::default(),
            shape_lengths: vec![0],
            shape_chains: Vec::new(),
            chain_owners: Vec::new(),
            owner_types: Vec::new(),
            slot_readers: crate::code_dependencies::CodeReaders::default(),
            shape_readers: crate::code_dependencies::CodeReaders::default(),
            tracking: false,
            float: false,
            widened: Vec::new(),
            owner_epoch: 0,
            dictionaries: FxHashMap::default(),
            free_dictionaries: Vec::new(),
            next_dictionary: 0,
            nursery: Nursery::default(),
            settled_values: 0,
            reservations: [Reservation::default(); RESERVATIONS],
            reservation_cycle: 0,
        }
    }
}

impl ValueArena {
    pub(crate) const BUFFER_OFFSET: usize = std::mem::offset_of!(Self, values);
}

#[cfg(test)]
mod tests;
