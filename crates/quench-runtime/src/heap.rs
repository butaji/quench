use crate::staged::wasm_instance::Storage as WasmStorage;
use crate::value::{HeapReference, Value};
use crate::value_vec::{INLINE_PROPERTY_COUNT, ValueArena, ValueVec};
use crate::vm::wtf16::JsString;
use rayon::ThreadPool;
use rayon::prelude::*;
use rc_drop::{StoppedCellDrop, cell_rc_drop_lock};
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Every record space, listed once, in `Heap`'s field order. Each row is
/// `Family = field: Space [Elem] view => handle`: `Family` names the space's `RecordSpaceId`
/// variant (whose index is the family's number, in this order); `field: Space` is the space's
/// `Heap` field and type; `Elem` is the type its records hold; `view` is its field in
/// `ParallelMarkView`; and `handle` is the `Value` constructor naming its records
/// (`Heap::record_families`). `$m` is a callback called as `$m! { $pre ; rows }`, where `$pre`
/// is what the caller passes (nothing, or the heap for `mark_bits!`). The `Heap` struct still
/// declares these fields by hand, since a macro cannot expand into a struct body that also holds
/// other fields: a new space is added there as well.
macro_rules! for_each_record_space {
    ($m:ident, $($pre:tt)*) => {
        $m! {
            $($pre)* ;
            Object = object_records: ObjectRecordSpace [Object] objects => Value::direct_object,
            Array = array_records: ArrayRecordSpace [ArrayObject] arrays => Value::direct_array,
            Function = function_records: FunctionRecordSpace [FunctionRecord] functions => Value::direct_function,
            Promise = promise_records: PromiseRecordSpace [PromiseCell] promises => Value::direct_promise,
            Await = await_records: AwaitRecordSpace [AwaitState] awaits => Value::direct_await,
            Iterator = iterator_records: IteratorRecordSpace [IteratorRecord] iterators => Value::direct_iterator,
            Collection = collection_records: CollectionRecordSpace [CollectionRecord] collections => Value::direct_collection,
            String = string_records: StringRecordSpace [StringRecord] strings => Value::direct_string,
            SmallString = small_strings: small_strings::SmallStringSpace [SmallParts] small_strings => small_strings::small_string_value,
            V128 = v128_records: V128RecordSpace [[u8; crate::wasm::V128_BYTES]] v128s => Value::direct_v128,
            Environment = environment_records: EnvironmentRecordSpace [EnvironmentRecord] environments => Value::direct_environment,
            Symbol = symbol_records: SymbolRecordSpace [SymbolData] symbols => Value::direct_symbol,
            WasmGc = wasm_gc_records: WasmGcRecordSpace [WasmGcRecord] wasm_gcs => Value::direct_wasm_gc,
        }
    };
}

/// The record arms of a per-family test (`MarkBits::is_marked`, `Heap::is_live`): `$method` asked
/// of the space that holds each record reference. Strings (split between small and large) and
/// legacy slots are the caller's, matched before this; `$otherwise` answers what is left.
macro_rules! record_reference_test {
    ($s:expr, $reference:expr, $method:ident, $otherwise:expr) => {
        match $reference {
            Some(HeapReference::ObjectRecord(id)) => $s.object_records.$method(id),
            Some(HeapReference::ArrayRecord(id)) => $s.array_records.$method(id),
            Some(HeapReference::FunctionRecord(id)) => $s.function_records.$method(id),
            Some(HeapReference::PromiseRecord(id)) => $s.promise_records.$method(id),
            Some(HeapReference::AwaitRecord(id)) => $s.await_records.$method(id),
            Some(HeapReference::IteratorRecord(id)) => $s.iterator_records.$method(id),
            Some(HeapReference::CollectionRecord(id)) => $s.collection_records.$method(id),
            Some(HeapReference::V128Record(id)) => $s.v128_records.$method(id),
            Some(HeapReference::EnvironmentRecord(id)) => $s.environment_records.$method(id),
            Some(HeapReference::SymbolRecord(id)) => $s.symbol_records.$method(id),
            Some(HeapReference::WasmGcRecord(id)) => $s.wasm_gc_records.$method(id),
            _ => $otherwise,
        }
    };
}

/// `MarkBits`: every record family's mark bits, and the legacy slots' mark words.
macro_rules! mark_bits_struct {
    (; $($family:ident = $field:ident : $space:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        /// Every family's mark bits, borrowed apart from the slot a trace holds (`mark_bits!`).
        #[derive(Clone, Copy)]
        pub(super) struct MarkBits<'a> {
            $($field: &'a $space,)*
            marks: &'a [AtomicU64],
        }
    };
}

/// The `MarkBits` literal over `$heap`'s mark fields (`mark_bits!`).
macro_rules! mark_bits_literal {
    ($heap:tt ; $($family:ident = $field:ident : $space:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        MarkBits {
            $($field: &$heap.$field,)*
            marks: &$heap.marks,
        }
    };
}

/// `record_families` and `record_families_mut`, over every record space.
macro_rules! record_families_fns {
    (; $($family:ident = $field:ident : $space:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        /// Every record family, with the `Value` constructor naming its records.
        fn record_families(&self) -> [(&dyn RecordFamily, fn(RecordId) -> Value); RECORD_FAMILIES] {
            [$((&self.$field, $handle),)*]
        }

        /// `record_families`, mutably.
        fn record_families_mut(
            &mut self,
        ) -> [(&mut dyn RecordFamily, fn(RecordId) -> Value); RECORD_FAMILIES] {
            [$((&mut self.$field, $handle),)*]
        }
    };
}

/// `RecordSpaceId`, the family numbering every record-space lookup shares (`record_families`), and `RECORD_FAMILIES`, its count. A variant's index is its row's position
/// in `for_each_record_space!`. Environments and symbols are numbered but never counted, so no
/// lookup names them.
macro_rules! record_space_ids {
    (; $($family:ident = $field:ident : $space:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        /// A record space's family, named by its row in `for_each_record_space!`. Every variant
        /// is constructed by `RECORD_FAMILIES`.
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(super) enum RecordSpaceId {
            $($family,)*
        }

        /// The number of record families (`Heap::record_families`).
        const RECORD_FAMILIES: usize = [$(RecordSpaceId::$family),*].len();
    };
}

/// `Heap::reset`'s empty record spaces.
macro_rules! reset_record_spaces {
    (; $($family:ident = $field:ident : $space:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        /// Replaces every record space with an empty one (`Heap::reset`).
        fn reset_record_spaces(&mut self) {
            $(self.$field = <$space>::default();)*
        }
    };
}

mod access;
mod array_elements;
pub(crate) mod box_slab;
mod element_arena;
mod environment_arena;
pub use environment_arena::{EnvironmentRun, EnvironmentRuns, IN_PLACE_SLOTS_WORDS};
pub(crate) use environment_arena::{EnvironmentRead, EnvironmentReader, SlotCopy};
#[quench_macros::test_visible]
pub(crate) use environment_arena::SPARSE_CLONE_MIN_SLOTS;
mod collect_finish;
mod collect_mark;
mod collect_sweep;
mod compaction;
mod dense_growth;
mod diagnostics;
pub(crate) mod growth;
pub mod layouts;
mod maintenance;
mod reset;
mod sparse;
mod sweep;
mod tracing_children;
pub(crate) use dense_growth::dense_write_gap_limit;
mod store_gate;
mod typed_view;
pub(crate) use crate::staged::element_run_layout::{
    ELEMENT_RUN_CAPACITY_OFFSET, ELEMENT_RUN_FRONT_OFFSET, ELEMENT_RUN_HEADER_BYTES,
    ELEMENT_RUN_LEN_OFFSET, ELEMENT_RUN_OTHERS_OFFSET, ELEMENT_RUN_OWNERS_OFFSET, ELEMENT_RUN_STRIDE,
};
#[allow(unused_imports)]
pub use array_elements::{
    ArrayElements, DOUBLE_LEN, ENCODED_LEN, LEN_FLAGS_MASK, Origin, OTHERS_UNKNOWN, UniqueElements,
};
use typed_view::TypedViewTable;
pub use typed_view::{NATIVE_TYPED_ARRAY_LAYOUT, NO_KIND, NativeView};

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) use array_elements::NARROW_LEN;
mod array_proofs;
#[allow(unused_imports)]
pub use array_proofs::{
    ArrayStorageProofs, LaneProofScope, NO_INDEX_FREE_CHAIN_LINK, armed_proofs_address,
    index_free_chain_link, index_free_chain_link_address, retire_array_storage_proofs,
    set_index_free_chain_link,
};
mod cell;
mod dependencies;
#[quench_macros::test_visible]
pub(crate) use dependencies::ChainCell;
pub(crate) use dependencies::{
    Dependencies, FactStore, IndexFreeChainProof, InternedChains, NO_PROVED_LAYOUT, ProofKind,
};
pub use dependencies::{
    INHERITED_FIELD_CACHE_MAX_DEPTH, InheritedFieldAnswer, InheritedFieldCache,
};
mod buffer_bytes;
mod cell_access;
mod collection_entries;
mod environment_scopes;
mod environment_trace;
mod this_holders;
mod view_holders;
pub(crate) use environment_trace::{ClosureReadSource, EnvironmentReads, EnvironmentTrace};
#[cfg(any(test, feature = "test-support"))]
mod access_tests;
mod external;
mod inline_storage;
mod slot_words;
use inline_storage::widen_inline_storage;
mod memory_stats;
pub use memory_stats::HeapMemoryComposition;
mod pacing;
mod parallel_mark;
mod planned;
mod promise_abandoned;
mod promise_host_context;
mod promise_record;
mod promise_rejection_state;
mod slab;
use slab::Slab;
mod prototypes;
pub use promise_abandoned::AbandonedHostContexts;
pub use promise_host_context::StoredHostContext;
pub use promise_record::{PromiseCell, PromiseReaction, PromiseRecord, PromiseState};
pub use promise_rejection_state::{PromiseRejectionPhase, PromiseRejectionState};
pub(crate) use promise_record::{FirstReaction, PendingReactions, PromiseRare, PromiseRareTable};
mod budget;
pub(crate) use budget::page_bytes;
mod image_pages;
pub(crate) use image_pages::ImagePages;
pub(crate) mod extras_arena;
use extras_arena::{ExtrasArena, ExtrasRead};
#[allow(dead_code)]
mod side_arena;
pub(crate) use side_arena::{ArenaImage, ArenaKind};
mod native_layout;
mod rc_drop;
mod record_layouts;
mod records;
mod root;
mod slots;
mod snapshot;
mod stopped_records;
mod string_alloc;
mod string_arena;
mod string_record;
pub(crate) use string_record::StringRecord;
pub use crate::staged::layout_offsets::{LENGTH_FROM_VALUES, OTHERS_FROM_VALUES};
use string_arena::StringArenas;
mod string_atoms;
#[allow(unused_imports)]
pub use record_layouts::{
    NATIVE_ARRAY_LAYOUT, NATIVE_COLLECTION_LAYOUT, NATIVE_ENVIRONMENT_LAYOUT,
    NATIVE_FUNCTION_LAYOUT, NATIVE_ITERATOR_LAYOUT, NATIVE_OBJECT_LAYOUT,
    NATIVE_RECORD_CURSOR_LAYOUT, PropertyStoreLayout, absent_environment_storage,
};
mod small_strings;
mod string_parts;
pub use small_strings::{
    FlatText, SMALL_STRING_ID_BASE, SMALL_STRING_ID_MASK, SmallParts, is_small_string,
};
mod thin_slice;
pub(crate) use thin_slice::ThinBoxSlice;
mod weak;
pub use buffer_bytes::{BufferBytes, BufferRead, buffer_relocations_address, view_epoch};
pub use cell::*;
pub(crate) use collection_entries::{
    ArenaEntries, ArenaEntry, EntriesView, EntriesViewMut, RECORD_WORDS, WeakMapEntries,
    WeakSetEntries, number_key_hash,
};
pub(crate) use element_arena::{ElementArena, ElementRead};
use external::array_payload_bytes;
use cell::release_extras_record;
use records::{
    ArrayRecordSpace, AwaitRecordSpace, CollectionRecordSpace, EnvironmentRecordSpace,
    FunctionRecordSpace, IteratorRecordSpace, ObjectRecordSpace, PromiseRecordSpace, RecordFamily,
    RecordId, RecordSweep, StringRecordSpace, SymbolRecordSpace, V128RecordSpace,
    WasmGcRecordSpace,
};
pub use root::RootId;
pub use root::{RootTable, WeakHandle};
use slots::{FREE_SLOT_WORDS, FreeSlotBitmap, SLOTS_PER_SLAB, SlotArena};
pub use this_holders::{retire_this_holders, subscribe_this_trust};
pub(crate) use view_holders::live_view_changed;
pub use view_holders::{subscribe_typed_views, typed_views_stable};
mod young;
use young::YoungSlots;
mod alloc_arrays;
mod alloc_cells;
mod alloc_objects;
mod cell_kinds;
mod edge_walks;
mod heap_limits;
mod heap_state;
use heap_state::HeapFlags;
mod mark_records;
mod mark_state;
mod mark_values;
mod mark_work;
pub mod mutation;
mod object_storage;
mod property_adds;
mod property_reads;
mod property_stores;
mod property_writes;
mod setup;
mod sweep_outputs;
mod triggers;
mod word_runs;
pub use cell_kinds::CellKind;
pub use heap_state::Heap;
pub use mark_state::GcTraceKind;
use mark_state::{CollectionState, ENVIRONMENT_TRIM_GROWTH, MarkCtx, mark_word_if_new};
pub(crate) use mark_state::{ParallelObjectRootTrace, PushedProtos};
pub(crate) use sweep_outputs::Slot;
use sweep_outputs::{
    ParallelSweepResult, ParallelSweepSlab, StoppedStringSweep, StringSweepOutput, SweepOutput,
};
pub use word_runs::double_word;

/// The word and bit of slot `index` in a bit-per-slot vector (`Heap::marks`, `Heap::aged`,
/// `Heap::remembered_marks`, `heap/weak.rs`, `heap/snapshot.rs`, `heap/access/remembered.rs`).
pub(crate) use crate::bitset::slot_bit;
#[quench_macros::test_visible]
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(test, allow(unused_imports))] // the engine's tests read it, not this crate's
pub(crate) use heap_limits::full_collection_allocation_bound;
pub(crate) use heap_limits::{ASCII_UNITS, MAX_DENSE_ARRAY_HOLE_LENGTH, UNIT_STRINGS};
use heap_limits::{
    FREED_TRIM_BYTES, FREED_TRIM_SHARE_FRACTION, FREED_TRIM_SHARE_MIN_BYTES, MARKED_PROTOTYPE_WAYS,
    PARALLEL_MARK_MAX_THREADS, PARALLEL_MARK_MINIMUM_CELLS, PARALLEL_MARK_SPLIT_THRESHOLD,
    PARALLEL_MARK_STACK_SIZE_BYTES, PARALLEL_SWEEP_SLAB_BATCH_SIZE, SPARSE_ENTRY_SLOTS,
    WITHHELD_PROTOTYPE_IDS, dense_storage_fits, payload_unit,
};
pub use pacing::MemoryPolicy;
#[quench_macros::test_visible]
pub(crate) use pacing::PromotionAge;
#[cfg(test)]
use property_stores::{OFFSET_RADIX_BITS, OFFSET_RADIX_PASSES, OWNER_KEY_HALF_BITS};
use property_stores::{
    YoungOwner, append_property, join_object_slot_values, note_young_owner, owner_of_packed,
    pack_offset_owner, read_exact_slot, store_exact_slot,
};
/// The index keys an object's dense elements leave out: present far indices, and for an array
/// the length they give it. Kept in the object's rare extras (`Object::sparse`).
#[derive(Default, Clone, Debug)]
pub(crate) struct SparseElements {
    pub(crate) values: FxHashMap<usize, Value>,
    pub(crate) length: usize,
}

impl SparseElements {
    /// The bytes it holds on the heap: itself and its table.
    pub(crate) fn allocated_bytes(&self) -> usize {
        size_of::<Self>() + self.values.capacity() * size_of::<(usize, Value)>()
    }
}

for_each_record_space!(record_space_ids,);

for_each_record_space!(mark_bits_struct,);

/// `MarkBits` of a heap, borrowing only its mark fields.
macro_rules! mark_bits {
    ($heap:tt) => {
        for_each_record_space!(mark_bits_literal, $heap)
    };
}
use mark_bits;

impl Heap {
    pub fn new() -> Self {
        Self {
            slots: SlotArena::with_small_capacity(),
            marks: Vec::new(),
            remembered_marks: Vec::new(),
            remembered: Vec::new(),
            carried_owners: Vec::new(),
            reclaimable_program_bytes_since_full: 0,
            reclaimable_program_bytes_after_full: 0,
            young: YoungSlots::default(),
            weak_cells: Vec::new(),
            free_by_slab: Vec::new(),
            free_slabs: Vec::new(),
            bump_bits: 0,
            bump_base: 0,
            layout_id: Self::next_layout_id(),
            string_arenas: StringArenas::new().expect("the system reserves the string arenas"),
            collect_at: std::cell::Cell::new(MemoryPolicy::default().pacing().minimum_young),
            max_threshold: MemoryPolicy::default().pacing().minimum_young,
            external_collection_budget: MemoryPolicy::default().pacing().minimum_external_budget,
            ..Self::default()
        }
    }
    #[inline(always)]
    pub(crate) fn prototype_shape_mutations(&self) -> u64 {
        self.properties.prototype_shape_mutations()
    }
    for_each_record_space!(record_families_fns,);
    for_each_record_space!(reset_record_spaces,);
}

#[cfg(test)]
mod offset_order_tests;
#[cfg(test)]
use maintenance::sort_by_unique_offset;
use maintenance::store_narrow_run;
#[cfg(test)]
mod tests;
