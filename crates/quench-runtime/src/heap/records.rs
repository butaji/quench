use super::pacing::{AgedFates, PromotionAge};
use super::{
    ArrayObject, AwaitState, CollectionRecord, FunctionRecord, IteratorRecord, Object, PromiseCell,
};

#[cfg(feature = "profile-memory")]
mod memory_profile;
mod prefetch;
mod reservation;
pub(super) mod sweep_support;
#[cfg(test)]
mod vacancy_tests;
use crate::bitset::BitSet;
use crate::value::Value;
use crate::vm::wtf16::JsString;
use reservation::Reservation;
use std::mem::MaybeUninit;
#[cfg(feature = "profile-memory")]
use std::mem::size_of;
use std::ptr::NonNull;

pub(super) type RecordId = u32;

/// A hole keeps the ids from `HOLE` up to `HOLE_SPAN_FACTOR * HOLE`: the span it withholds is
/// this many holes long.
const HOLE_SPAN_FACTOR: usize = 2;
/// The reserve beside the high water mark is a share of the live blocks: `1 / RESERVE_SHARE_DIVISOR`
/// of them, at least `RESERVE_MIN_BLOCKS`.
const RESERVE_SHARE_DIVISOR: usize = 4;

/// What a record keeps alive, copied out for the reference-count barrier
/// (`RecordSpace::rc_note`): the values its trace would push, read before a write changes them.
/// Shape roots are left out.
pub(super) trait TraceRecord {
    fn extend_children(&self, properties: &crate::value_vec::ValueArena, out: &mut Vec<Value>);
}

pub(super) type ObjectRecordSpace = RecordSpace<Object, OBJECT_RECORD_CAPACITY>;
pub(super) type ArrayRecordSpace = RecordSpace<ArrayObject, ARRAY_RECORD_CAPACITY>;
pub(super) type FunctionRecordSpace = RecordSpace<FunctionRecord, FUNCTION_RECORD_CAPACITY>;
pub(super) type PromiseRecordSpace = RecordSpace<PromiseCell, PROMISE_RECORD_CAPACITY>;
pub(super) type AwaitRecordSpace = RecordSpace<AwaitState, AWAIT_RECORD_CAPACITY>;
/// Iterators: records only, with no legacy-slot fallback. The space holds
/// `ITERATOR_RECORD_CAPACITY` records, the window its prototype links name (`cell.rs`).
pub(super) type IteratorRecordSpace = RecordSpace<IteratorRecord, ITERATOR_RECORD_CAPACITY>;
/// Maps and Sets: records of an object and its entries, with no legacy-slot fallback. The space
/// holds `COLLECTION_RECORD_CAPACITY` records, the window its prototype links name (`cell.rs`).
pub(super) type CollectionRecordSpace = RecordSpace<CollectionRecord, COLLECTION_RECORD_CAPACITY>;
/// Environments have no legacy-slot fallback, so their space holds as many records as the
/// legacy slots do (`MAX_HEAP_CELLS`).
pub(super) type EnvironmentRecordSpace =
    RecordSpace<super::EnvironmentRecord, { super::MAX_HEAP_CELLS }>;
/// Symbols are immutable and have no legacy-slot fallback, so their space holds as many records
/// as the legacy slots do (`MAX_HEAP_CELLS`).
pub(super) type SymbolRecordSpace = RecordSpace<super::SymbolData, { super::MAX_HEAP_CELLS }>;
/// Wasm vectors: immutable leaves, so a record's bytes are its whole state.
pub(super) type V128RecordSpace = RecordSpace<[u8; crate::wasm::V128_BYTES], V128_RECORD_CAPACITY>;
/// Wasm GC objects: a record holds its head (`WasmGcHead`) and its payload, read in place by compiled code.
pub(super) type WasmGcRecordSpace = RecordSpace<super::WasmGcRecord, WASM_GC_RECORD_CAPACITY>;
/// Strings have no legacy-slot fallback, so their space holds as many records as the legacy
/// slots do (`MAX_HEAP_CELLS`).
/// The ids `[STRING_RECORD_HOLE, 2 * STRING_RECORD_HOLE)` are never this space's: they name the
/// records of small strings (`super::small_strings`), which stay below the narrow index limit.
pub(super) type StringRecordSpace =
    RecordSpace<JsString, STRING_RECORD_CAPACITY, STRING_RECORD_HOLE>;
pub(super) const STRING_RECORD_CAPACITY: usize = super::MAX_HEAP_CELLS;
pub(super) const STRING_RECORD_HOLE: usize =
    crate::staged::layout_offsets::STRING_RECORD_HOLE as usize;
const _: () = assert!(
    STRING_RECORD_HOLE.is_multiple_of(RECORDS_PER_BLOCK)
        && 2 * STRING_RECORD_HOLE <= STRING_RECORD_CAPACITY
);
const _: () = assert!(STRING_RECORD_CAPACITY.is_power_of_two());
const _: () = assert!(STRING_RECORD_CAPACITY.is_multiple_of(RECORDS_PER_BLOCK));
const _: () = assert!(STRING_RECORD_CAPACITY <= u32::MAX as usize);

/// What the collector does to every record family alike, whatever its record type: the
/// per-collection passes iterate `Heap::record_families` instead of naming each space.
pub(super) trait RecordFamily {
    /// Every record becomes young: a full collection's starting state.
    fn clear_marks(&mut self);
    /// The records the barrier logged since the last collection; each is unmarked.
    fn take_remembered(&mut self) -> Vec<RecordId>;
    /// Before a minor collection marks under `age`: which records are newborn
    /// (`RecordSpace::prepare_minor`), with the barrier's `logged` records, old, among them.
    fn prepare_minor(&mut self, logged: &[RecordId], age: PromotionAge);
    /// The records the last minor sweep promoted from aged, emptied.
    fn take_promoted(&mut self) -> Vec<RecordId>;
    /// Every aged record becomes old: a full collection promotes every survivor.
    fn forget_ages(&mut self);
    /// What minor sweeps found of the aged records since the last call, emptied.
    fn take_aged_fates(&mut self) -> AgedFates;
    fn live_count(&self) -> usize;
    /// Bytes of the occupied ids: live plus unswept garbage before a sweep, the survivors
    /// after it (pacing's resident measure).
    fn occupied_bytes(&self) -> usize;
    /// Visits every live record's id.
    fn for_each_live_id(&self, visit: &mut dyn FnMut(RecordId));
    #[cfg(feature = "profile-aggregate")]
    fn high_water(&self) -> usize;
    #[cfg(feature = "profile-aggregate")]
    fn remembered_count(&self) -> usize;
    #[cfg(debug_assertions)]
    fn snapshot_marks(&self) -> Vec<u64>;
    #[cfg(debug_assertions)]
    fn restore_marks(&mut self, marks: &[u64]);
    #[cfg(debug_assertions)]
    fn for_each_marked(&self, visit: &mut dyn FnMut(RecordId));

    /// After a full collection's sweep: returns the pages of the empty blocks to the kernel and
    /// lowers the high water mark past the empty top blocks (`RecordSpace::return_free_pages`).
    fn return_free_pages(&mut self);
}

impl<T, const CAPACITY: usize, const HOLE: usize> RecordFamily for RecordSpace<T, CAPACITY, HOLE> {
    fn clear_marks(&mut self) {
        RecordSpace::clear_marks(self);
    }
    fn take_remembered(&mut self) -> Vec<RecordId> {
        RecordSpace::take_remembered(self)
    }
    fn prepare_minor(&mut self, logged: &[RecordId], age: PromotionAge) {
        RecordSpace::prepare_minor(self, logged, age);
    }
    fn take_promoted(&mut self) -> Vec<RecordId> {
        std::mem::take(&mut self.promoted)
    }
    fn forget_ages(&mut self) {
        RecordSpace::forget_ages(self);
    }
    fn take_aged_fates(&mut self) -> AgedFates {
        std::mem::take(&mut self.aged_fates)
    }
    fn live_count(&self) -> usize {
        RecordSpace::live_count(self)
    }
    fn occupied_bytes(&self) -> usize {
        self.live.saturating_mul(size_of::<T>())
    }
    fn for_each_live_id(&self, visit: &mut dyn FnMut(RecordId)) {
        self.for_each_live(|id, _| visit(id));
    }
    #[cfg(feature = "profile-aggregate")]
    fn high_water(&self) -> usize {
        RecordSpace::high_water(self)
    }
    #[cfg(feature = "profile-aggregate")]
    fn remembered_count(&self) -> usize {
        RecordSpace::remembered_count(self)
    }
    #[cfg(debug_assertions)]
    fn snapshot_marks(&self) -> Vec<u64> {
        RecordSpace::snapshot_marks(self)
    }
    #[cfg(debug_assertions)]
    fn restore_marks(&mut self, marks: &[u64]) {
        RecordSpace::restore_marks(self, marks);
    }
    fn return_free_pages(&mut self) {
        RecordSpace::return_free_pages(self);
    }
    #[cfg(debug_assertions)]
    fn for_each_marked(&self, visit: &mut dyn FnMut(RecordId)) {
        RecordSpace::for_each_marked(self, visit);
    }
}

use crate::staged::object_encoding::{BLOCK_WORDS, OCCUPANCY_WORD_BITS, RECORDS_PER_BLOCK};
/// The fewest empty blocks, on each side of the high water mark, that keep their pages when a
/// full collection returns the rest (`RecordSpace::return_free_pages`).
const RESERVE_MIN_BLOCKS: usize = 8;
/// Records each typed space holds, one constant per space. A capacity is no longer bounded by
/// the prototype link: a record inside its family's link window (`cell.rs`, `*_PROTO_WINDOW`)
/// is linked as `window base + id`, and a record past it that becomes a prototype takes an
/// overflow link (`heap::prototypes`). The spaces reserve address space only (`MAP_NORESERVE`,
/// `records/reservation.rs`), so a large capacity costs no memory until records are used.
/// Every capacity is a power of two and a multiple of `RECORDS_PER_BLOCK`.
/// The capacities live in `staged::object_encoding`, beside the link layout they fit in.
pub(super) use crate::staged::object_encoding::{
    ARRAY_RECORD_CAPACITY, AWAIT_RECORD_CAPACITY, COLLECTION_RECORD_CAPACITY,
    FUNCTION_RECORD_CAPACITY, ITERATOR_RECORD_CAPACITY, OBJECT_RECORD_CAPACITY,
    PROMISE_RECORD_CAPACITY, V128_RECORD_CAPACITY, WASM_GC_RECORD_CAPACITY,
};

#[cfg(test)]
pub(super) const TEST_RECORD_CAPACITY: usize = 1 << 24;

const _: () =
    assert!(OBJECT_RECORD_CAPACITY.is_power_of_two() && ARRAY_RECORD_CAPACITY.is_power_of_two());
const _: () = assert!(
    FUNCTION_RECORD_CAPACITY.is_power_of_two() && PROMISE_RECORD_CAPACITY.is_power_of_two()
);
const _: () = assert!(
    ITERATOR_RECORD_CAPACITY.is_power_of_two() && COLLECTION_RECORD_CAPACITY.is_power_of_two()
);
const _: () = assert!(
    OBJECT_RECORD_CAPACITY.is_multiple_of(RECORDS_PER_BLOCK)
        && ARRAY_RECORD_CAPACITY.is_multiple_of(RECORDS_PER_BLOCK)
);
const _: () = assert!(
    AWAIT_RECORD_CAPACITY.is_multiple_of(RECORDS_PER_BLOCK)
        && V128_RECORD_CAPACITY.is_multiple_of(RECORDS_PER_BLOCK)
);
const _: () = assert!(
    WASM_GC_RECORD_CAPACITY.is_power_of_two()
        && WASM_GC_RECORD_CAPACITY.is_multiple_of(RECORDS_PER_BLOCK)
);
// Ids are `u32`, and the id after a space's last one must still fit.
const _: () = assert!(OBJECT_RECORD_CAPACITY < u32::MAX as usize);
const _: () = assert!(FUNCTION_RECORD_CAPACITY < u32::MAX as usize);

const _: () = assert!(RECORDS_PER_BLOCK.is_power_of_two());
const _: () = assert!(OCCUPANCY_WORD_BITS.is_power_of_two());

/// A space's allocation cursor: the run `[next, limit)` of fresh ids the allocator hands out
/// one by one (`RecordSpace::cursor_take`). Every id of the run is occupied from the refill
/// that made it (`cursor_refill`), so an allocation writes no occupancy bit; the ids past
/// `next` are freed again by `retire_cursor` before any collection reads occupancy. Generated
/// code reads and bumps `next` through `NATIVE_RECORD_CURSOR_LAYOUT`, so this is `repr(C)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RecordCursor {
    pub(super) next: RecordId,
    pub(super) limit: RecordId,
}

/// Each record family owns one fixed address range. Block metadata controls
/// allocation and sweep, but resolving a live locator never walks it. A nonzero `HOLE` keeps
/// the ids `[HOLE, 2 * HOLE)` out of use: their blocks exist, with every id withheld.
pub(super) struct RecordSpace<T, const CAPACITY: usize, const HOLE: usize = 0> {
    pub(super) base: NonNull<MaybeUninit<T>>,
    reservation: Reservation,
    /// The records its address range holds: `CAPACITY` where the whole range could be mapped,
    /// else the largest power of two down to `MIN_RESERVED_RECORDS` that could
    /// (`ensure_reserved`). An id at or past it is never handed out.
    reserved: usize,
    blocks: Vec<RecordBlock>,
    /// Per block, whether a record was written in it since its pages were last returned to the
    /// kernel (`return_free_pages`); a block not dirty holds no touched record page. Kept in step
    /// with `blocks`, outside the block so that `RecordBlock` keeps the layout native code reads.
    dirty: BitSet,
    next_id: u32,
    /// Where the downward scan for reusable IDs continues; 0 once none remain below it.
    free_cursor: RecordId,
    /// The reusable IDs of the occupancy word the scan last reached, starting at
    /// `free_word_base`; allocation takes them highest first before scanning further.
    pub(super) free_word: u64,
    pub(super) free_word_base: RecordId,
    /// The occupancy word `free_word` was loaded from: a claim sets its bit through this
    /// pointer, with no block or word index. Valid while `free_word` is nonzero, as blocks are
    /// added only once no free word is left (`claim_slow`), and set by `load_free_word` alone.
    pub(super) free_word_occupied: *mut u64,
    pub(super) live: usize,
    /// Old records written since the last collection, each logged once by the write barrier.
    remembered: Vec<RecordId>,
    /// Where young records can be. Every sweep frees each occupied, unmarked record it
    /// visits, so between collections only the ids taken since the last sweep are occupied
    /// and unmarked: fresh ids from `young_floor` up, and the free words loaded since. A
    /// minor sweep visits those words alone, at a cost that follows allocation, not heap size.
    young_floor: RecordId,
    /// The first id of each occupancy word `load_free_word` loaded since the last sweep.
    young_words: Vec<RecordId>,
    /// The first id of each occupancy word holding an aged record (`RecordBlock::aged`),
    /// which the next minor sweep visits beside the words young records were allocated in.
    aged_words: Vec<RecordId>,
    /// The words the coming minor sweep visits under `PromotionAge::Second`, each once, by
    /// first id, with the records newborn in each: occupied, unmarked, not aged and not
    /// logged by the barrier (`prepare_minor`). The mark cannot tell them from the old records
    /// it finds, so they are named before it runs.
    minor_words: Vec<(RecordId, u64)>,
    /// The aged records the last minor sweep promoted, which may point at what stays young:
    /// the collector carries them to the next minor collection (`Heap::carried_owners`).
    promoted: Vec<RecordId>,
    /// What minor sweeps found of the aged records since the collector last took it.
    aged_fates: AgedFates,
    /// How many ids `withhold` keeps from reuse.
    withheld: usize,
    /// Touches what a dead record's drop will free, before the drop (`release`): the drops of
    /// one occupancy word then wait on their cache misses together, not one after another.
    warm: Option<fn(&T)>,
    /// Whether counts are kept (`QUENCH_DEV=rc-gc`, `super::rc`): the barrier then copies an
    /// old record's children before its first write in an epoch (`rc_note`) and logs every
    /// store into an old record.
    rc: bool,
    /// The counts, a block of them per record block while `rc` (`rc_ensure`).
    rc_blocks: Vec<RcBlock>,
    /// The references past `RC_STUCK` of each record whose count bits hold it: the exact
    /// count is `RC_STUCK` plus its entry. Counts above the bits are rare and brief (a record
    /// held by its live holder and by dead ones not yet freed), so a table holds them.
    rc_overflow: std::sync::Mutex<rustc_hash::FxHashMap<RecordId, u32>>,
    /// The children the barrier copied this epoch, for decrements, and the records it logged,
    /// for increments of their children at the epoch's end.
    rc_decrements: Vec<Value>,
    rc_logged: Vec<RecordId>,
    /// The bump cursor the hot spaces allocate from (`RecordCursor`); empty elsewhere.
    pub(super) cursor: RecordCursor,
}

impl<T, const CAPACITY: usize, const HOLE: usize> Default for RecordSpace<T, CAPACITY, HOLE> {
    fn default() -> Self {
        Self {
            base: NonNull::dangling(),
            reservation: Reservation::Unreserved,
            reserved: 0,
            blocks: Vec::new(),
            dirty: BitSet::default(),
            next_id: 0,
            free_cursor: 0,
            free_word: 0,
            free_word_base: 0,
            free_word_occupied: std::ptr::null_mut(),
            cursor: RecordCursor::default(),
            live: 0,
            remembered: Vec::new(),
            young_floor: 0,
            young_words: Vec::new(),
            aged_words: Vec::new(),
            minor_words: Vec::new(),
            promoted: Vec::new(),
            aged_fates: AgedFates::default(),
            withheld: 0,
            warm: None,
            rc: false,
            rc_blocks: Vec::new(),
            rc_overflow: std::sync::Mutex::new(rustc_hash::FxHashMap::default()),
            rc_decrements: Vec::new(),
            rc_logged: Vec::new(),
        }
    }
}

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// The first address in this record family's reserved range, if it has been reserved.
    ///
    /// The range is allocated once and kept for the lifetime of the record space. A native
    /// reader may resolve a live direct Value through this base and its record ID, but it must
    /// keep the Value rooted and must not carry a record or payload pointer across a VM
    /// safepoint. In particular, a record's owned suballocations may change when the VM runs.
    #[inline(always)]
    pub(super) fn base_ptr(&self) -> Option<*const T> {
        self.is_reserved()
            .then(|| self.base.as_ptr().cast::<T>().cast_const())
    }

    /// `base_ptr` untested: the table a live record id indexes, which exists wherever a value
    /// names one (`get_live`).
    #[inline(always)]
    pub(super) fn live_base(&self) -> *const T {
        self.base.as_ptr().cast::<T>().cast_const()
    }
}

// Native JIT/AOT guards read `marked` using offsets exported from this layout (`staged::object_encoding`).
use crate::staged::object_encoding::RecordBlock;

/// Authoritative record-mark layout for native write-barrier guards.
pub(super) const NATIVE_RECORDS_PER_BLOCK: usize = RECORDS_PER_BLOCK;
pub(super) const NATIVE_RECORD_MARK_WORD_BITS: usize = OCCUPANCY_WORD_BITS;
pub(super) const NATIVE_RECORD_BLOCK_SIZE: usize = size_of::<RecordBlock>();
pub(super) const NATIVE_RECORD_MARK_OFFSET: usize = std::mem::offset_of!(RecordBlock, marked);
const _: () = assert!(
    NATIVE_RECORD_MARK_OFFSET + size_of::<[u64; BLOCK_WORDS]>() <= NATIVE_RECORD_BLOCK_SIZE
);

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// The blocks never move once the range is reserved (`ensure_reserved`); the count grows
    /// as allocation makes blocks.
    pub(super) fn native_mark_blocks(&self) -> (*const u8, usize) {
        (self.blocks.as_ptr().cast(), self.blocks.len())
    }

    /// Blocks made so far: grows with every block `native_mark_blocks` may have moved.
    pub(super) fn block_count(&self) -> usize {
        self.blocks.len()
    }
}

mod allocation;
mod barrier;
mod block;
mod marks;
mod pages;
mod parallel;
mod rc;
mod sweep;
pub(super) use parallel::ParallelRecordMarks;
use rc::RcBlock;
pub(super) use sweep::RecordSweep;

#[cfg(test)]
mod tests;
