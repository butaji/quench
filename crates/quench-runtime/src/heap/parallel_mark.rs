//! A collection's mark on the parallel pool (`Heap::mark_work` with a `ParallelMark`).
//!
//! A round hands the mark stack to workers, which mark legacy slots and every record family
//! through atomic views of the mark words the serial mark sets (`ParallelRecordMarks`) and
//! push the values they reach. Workers only read the heap and set mark bits. What needs the
//! collector's mutable state they record in their batch instead, and the collector applies it
//! once the round joins (`Heap::finish_parallel_batch`, and `Heap::mark_work` for
//! environments):
//!
//! - a marked function's closure environment edge, while the trace reads closures
//!   (`EnvironmentTrace::closure`); the trace then follows it serially, as the serial mark
//!   does, so environments keep only the slots their readers read;
//! - an environment reached whole while the trace reads closures, which the serial visit
//!   marks (`Heap::mark_value`, through `EnvironmentTrace::whole`);
//! - a newly marked weak map, and a newly marked key some weak map value waits for
//!   (`weak::EphemeronWork::newly_marked`);
//! - an object's shape roots, unless the VM supplies a shareable trace.
//!
//! The values these push become the next round's work, until no work and no environment edge
//! is left: the serial mark's ending.

mod rare;
mod round;
mod visit;

use super::records::{ParallelRecordMarks, RecordId};
use super::{
    ArrayObject, AwaitState, Cell, CellKind, CollectionRecord, EnvironmentRecord, EnvironmentTrace,
    FunctionRecord, GcTraceKind, Heap, IteratorRecord, MarkBits, Object, PARALLEL_MARK_MAX_THREADS,
    PARALLEL_MARK_SPLIT_THRESHOLD, PARALLEL_MARK_STACK_SIZE_BYTES, ParallelObjectRootTrace,
    PromiseCell, PushedProtos, SlotArena, SmallParts, SparseElements, SymbolData, WasmGcRecord,
    mark_bits, mark_word_if_new, weak,
};
use crate::value::{HeapReference, Value};
use crate::value_vec::ValueArena;
use crate::vm::wtf16::JsString;
use rayon::{Scope, ThreadPool, ThreadPoolBuilder};
use rustc_hash::FxHashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// What a collection marks in parallel with (`Heap::parallel_mark`).
#[derive(Clone, Copy)]
pub(super) struct ParallelMark<'a> {
    pub(super) pool: &'static ThreadPool,
    /// The VM's shareable shape-root trace, without which workers defer shape roots to the
    /// collector.
    pub(super) object_roots: Option<&'a ParallelObjectRootTrace<'a>>,
    /// The most work the collector marks itself rather than start a round: work a worker
    /// would not split (`PARALLEL_MARK_SPLIT_THRESHOLD`) would keep the round on one thread,
    /// where the collector marks it without dispatch and with nothing left to apply after.
    pub(super) round_minimum: usize,
}

/// The record-space fields of `ParallelMarkView`, one per row of `for_each_record_space!` in
/// that table's order: the view field `$view` holds `$elem`'s records as `$field`'s space
/// shares them. The struct's other fields and `new` are written here.
macro_rules! parallel_mark_view {
    (; $($family:ident = $field:ident : $space:ty [$elem:ty] $view:ident => $handle:path,)*) => {
        /// The heap as workers see it while the mutator is stopped for one parallel round. `Cell`
        /// and records contain `Rc` and other `!Sync` payloads, so workers only borrow them and walk
        /// immutable edges: they may not clone or drop an `Rc`, mutate a cell or record, or retain
        /// any reference past the joined Rayon scope. Their only writes are mark bits, through
        /// atomics: legacy slots' (`marks`) and each record family's (`ParallelRecordMarks`).
        #[derive(Clone, Copy)]
        struct ParallelMarkView<'heap> {
            slots: &'heap SlotArena,
            properties: &'heap ValueArena,
            sparse_arrays: Option<&'heap FxHashMap<Value, SparseElements>>,
            marks: &'heap [AtomicU64],
            $($view: ParallelRecordMarks<'heap, $elem>,)*
            /// The keys weak map values wait for, which change only between rounds.
            ephemerons: &'heap weak::EphemeronWork,
            /// `EnvironmentTrace::reads_closures` for this collection.
            reads_closures: bool,
            /// `EnvironmentTrace::projection_function` for this collection.
            projection_function: Option<u32>,
        }

        impl<'heap> ParallelMarkView<'heap> {
            fn new(
                heap: &'heap mut Heap,
                ephemerons: &'heap weak::EphemeronWork,
                reads_closures: bool,
                projection_function: Option<u32>,
            ) -> Self {
                Self {
                    slots: &heap.slots,
                    properties: &heap.properties,
                    sparse_arrays: heap.sparse_arrays.as_deref(),
                    marks: &heap.marks,
                    $($view: heap.$field.parallel_marks(),)*
                    ephemerons,
                    reads_closures,
                    projection_function,
                }
            }
        }
    };
}

for_each_record_space!(parallel_mark_view,);

// SAFETY: the view is built from the collector's exclusive borrow of the heap and lives only
// within one stop-the-world round. Slots, records, the property arena and sparse arrays are
// not mutated until all Rayon work joins; workers only read them, without touching reference
// counts. The only shared writes are atomic mark bits.
unsafe impl Send for ParallelMarkView<'_> {}
// SAFETY: same stopped-mutator and read-only-payload invariant as above.
unsafe impl Sync for ParallelMarkView<'_> {}

/// What one worker marked and what it left for the collector (see the module documentation).
#[cfg_attr(not(feature = "profile-aggregate"), derive(Default))]
struct ParallelMarkBatch {
    /// Shape roots, as `(owner, shape, prototype)`, without a shareable trace.
    object_roots: Vec<(Value, u32, bool)>,
    /// Function records whose closure environment edges the trace follows.
    closures: Vec<RecordId>,
    /// Environments reached whole, for the collector's serial visit.
    environments: Vec<Value>,
    /// Newly marked weak maps and awaited keys.
    ephemeron_owners: Vec<Value>,
    #[cfg(feature = "profile-aggregate")]
    work_items: u64,
    #[cfg(feature = "profile-aggregate")]
    max_worklist: usize,
    #[cfg(feature = "profile-aggregate")]
    marked_kinds: [u64; CellKind::COUNT],
}

#[cfg(feature = "profile-aggregate")]
impl Default for ParallelMarkBatch {
    fn default() -> Self {
        Self {
            object_roots: Vec::new(),
            closures: Vec::new(),
            environments: Vec::new(),
            ephemeron_owners: Vec::new(),
            work_items: 0,
            max_worklist: 0,
            marked_kinds: [0; CellKind::COUNT],
        }
    }
}

impl ParallelMarkBatch {
    /// Counts a value of `kind` newly marked, as the serial mark counts it.
    #[inline(always)]
    fn count_marked(&mut self, _kind: CellKind) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.marked_kinds[_kind as usize] += 1;
        }
    }
}

/// The process's mark pool, when it has workers: the collector thread marks too, so the
/// pool has one thread fewer than the markers. Unit tests mark with every marker the pool
/// may have on any host, so they cover the parallel path wherever they run.
pub(super) fn parallel_mark_pool() -> Option<&'static ThreadPool> {
    static POOL: OnceLock<Option<ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let available = std::thread::available_parallelism().map_or(1, |count| count.get());
        let total_threads = if cfg!(test) {
            PARALLEL_MARK_MAX_THREADS
        } else {
            available.min(PARALLEL_MARK_MAX_THREADS)
        };
        let worker_threads = total_threads.saturating_sub(1);
        (worker_threads > 0).then(|| {
            ThreadPoolBuilder::new()
                .num_threads(worker_threads)
                .stack_size(PARALLEL_MARK_STACK_SIZE_BYTES)
                .build()
                .expect("parallel GC mark pool construction failed")
        })
    })
    .as_ref()
}

impl<'heap> ParallelMarkView<'heap> {
    fn cell(&self, index: usize) -> Option<&'heap Cell> {
        if index >= self.slots.len() {
            return None;
        }
        // SAFETY: the bound proves the flat slot index is initialized, and no slot is
        // mutated or reclaimed until the round joins.
        unsafe { self.slots.get_unchecked(index).cell.as_ref() }
    }

    fn mark_slot_if_new(&self, index: usize) -> bool {
        // The mark words cover every allocated slot.
        let word = &self.marks[index / u64::BITS as usize];
        mark_word_if_new(word, 1_u64 << (index % u64::BITS as usize))
    }

    /// Pushes the elements a sparse `array` keeps beside its dense part.
    #[inline]
    fn sparse_elements(&self, array: Value, work: &mut Vec<Value>) {
        if let Some(elements) = self.sparse_arrays.and_then(|arrays| arrays.get(&array)) {
            work.extend(elements.values.values().copied());
        }
    }

    /// Leaves newly marked `value` for `EphemeronWork::newly_marked` when some weak map
    /// value waits for it. Pending keys change only between rounds, when the collector scans
    /// the weak maps marked in a round: a key marked in the same round is marked by then and
    /// releases its value at the scan, and any other was pending when its round began.
    fn note_marked_key(&self, value: Value, batch: &mut ParallelMarkBatch) {
        if self.ephemerons.awaits_key(value) {
            batch.ephemeron_owners.push(value);
        }
    }

    /// Whether the array `array` of `value` is not a plain leaf a parallel mark takes inline: one
    /// with extras, values, non-int32 elements or prototype use, which its roots add to, or which
    /// an ephemeron awaits (`mark_leaf_array_if_new`).
    fn array_leaf_excluded(
        &self,
        value: Value,
        array: &ArrayObject,
        roots: &ParallelObjectRootTrace<'_>,
        trace_kind: GcTraceKind,
    ) -> bool {
        array.has_extras()
            || !array.properties().holds_no_values()
            || !array.elements().holds_only_int32()
            || array.was_used_as_prototype()
            || !roots.adds_nothing(trace_kind, array.shape())
            || self.ephemerons.awaits_key(value)
    }

    /// Visits the array `id` (`value`) where an object's property finds it, when its visit
    /// pushes nothing but its prototype: no named properties or extras, int32 elements only,
    /// a shape whose roots are already traced, no sparse part and no weak map waiting on it.
    /// Answers whether that was its whole visit; any other array goes to the work list.
    #[inline(always)]
    fn mark_leaf_array_if_new(
        &self,
        value: Value,
        id: RecordId,
        roots: Option<&ParallelObjectRootTrace<'_>>,
        trace_kind: GcTraceKind,
        last_proto: &mut PushedProtos,
        work: &mut Vec<Value>,
    ) -> bool {
        if cfg!(feature = "profile-aggregate") || self.sparse_arrays.is_some() {
            return false;
        }
        let Some(roots) = roots else { return false };
        // SAFETY: an object holds live arrays, and no record is written while marking.
        let array = unsafe { self.arrays.get(id) };
        if self.array_leaf_excluded(value, array, roots, trace_kind) {
            return false;
        }
        if self.arrays.mark_if_new(id) {
            let proto = array.proto();
            if proto.is_heap() && last_proto.first_push(proto) {
                work.push(proto);
            }
        }
        true
    }
}

impl Heap {
    /// One parallel round: workers mark from `work`, which this takes, and the collector then
    /// applies what they left (`finish_parallel_batch`), pushing the next round's work and the
    /// environments for its own visit (`left_to_collector`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mark_parallel_round(
        &mut self,
        parallel: ParallelMark<'_>,
        work: &mut Vec<Value>,
        left_to_collector: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        ephemerons: &mut weak::EphemeronWork,
        trace_kind: GcTraceKind,
        environments: &mut EnvironmentTrace<'_>,
    ) {
        let initial_work = std::mem::take(work);
        let batches =
            self.run_parallel_round(parallel, initial_work, ephemerons, trace_kind, environments);
        for batch in batches {
            left_to_collector.extend_from_slice(&batch.environments);
            self.finish_parallel_batch(
                batch,
                work,
                object_roots,
                ephemerons,
                trace_kind,
                environments,
            );
        }
    }

    /// Applies what a worker left for the collector (see the module documentation) but the
    /// environments, pushing the values it reaches onto `work`.
    fn finish_parallel_batch(
        &mut self,
        batch: ParallelMarkBatch,
        work: &mut Vec<Value>,
        object_roots: &mut impl FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
        ephemerons: &mut weak::EphemeronWork,
        trace_kind: GcTraceKind,
        environments: &mut EnvironmentTrace<'_>,
    ) {
        #[cfg(feature = "profile-aggregate")]
        {
            self.gc_profile.aggregate.work_items += batch.work_items;
            self.gc_profile.aggregate.max_worklist = self
                .gc_profile
                .aggregate
                .max_worklist
                .max(batch.max_worklist as u64);
            for (kind, count) in batch.marked_kinds.iter().copied().enumerate() {
                self.gc_profile.aggregate.marked += count;
                self.gc_profile.aggregate.marked_kinds[kind] += count;
            }
        }
        for (owner, shape, prototype) in batch.object_roots {
            object_roots(trace_kind, owner, shape, prototype, work);
        }
        for id in batch.closures {
            // SAFETY: a worker marked this occupied function record in the round just joined.
            let function = unsafe { self.function_records.get_live(id) };
            environments.closure(function.env, &function.kind, work);
        }
        for owner in batch.ephemeron_owners {
            let cell = owner.legacy_heap_index().and_then(|_| self.get(owner));
            let mark_bits = mark_bits!(self);
            ephemerons.newly_marked(owner, cell, |target| mark_bits.is_marked(target), work);
        }
    }
}
